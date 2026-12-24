//! 1-Click "Send to Kyomi Mobile" (`mobile_sync.rs` — iOS & Android):
//! - Discovers Kyomi Mobile (`wifi_transfer_server.dart`) via Bonjour, UDP broadcast (`:48888`),
//!   cached recent device URLs (`pref.mobile_last_url` / `pref.mobile_recent_devices`), and `/24` LAN fallback (`:8080`).
//! - Streams `.mkv`/`.mp4` episodes in `O(1)` RAM (`reqwest::Body::wrap_stream` + `Content-Length`)
//!   to `POST /api/upload?series=<Title>&filename=<VideoFile>`, reporting live MB/s & `%`.
//! - Smart-skips video files whose exact byte size is already present on Mobile (Protocol v2) while updating changed `.ja` sidecars!
//! - Passes exact AniList metadata on `POST /api/series`, syncs two-way watch progress & saved words (`/api/sync/*`),
//!   and supports 1-click Yomitan dictionary & AniList session handoff.

use crate::db;
use crate::service::AppState;
use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
mod discovery;
use tokio_util::io::ReaderStream;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileRemoteEpisode {
    pub video_name: String,
    pub episode_number: Option<f64>,
    pub video_size_bytes: Option<u64>,
    pub subtitle_name: Option<String>,
    pub subtitle_size_bytes: Option<u64>,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub completed: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileRemoteSeries {
    pub name: String,
    pub anilist_id: Option<i64>,
    pub episodes: Vec<MobileRemoteEpisode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileStatus {
    pub reachable: bool,
    pub base_url: String,
    pub protocol_version: u32,
    pub platform: Option<String>,
    pub device_name: Option<String>,
    pub anilist_connected: bool,
    pub total_formatted: String,
    pub series_count: usize,
    pub dictionary_count: usize,
    pub dictionaries: Vec<String>,
    pub series: Vec<MobileRemoteSeries>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileTransferProgress {
    pub file_name: String,
    pub series_name: String,
    pub file_index: usize,
    pub total_files: usize,
    pub bytes_sent: u64,
    pub total_bytes: u64,
    pub pct: f64,
    pub batch_bytes_sent: u64,
    pub batch_total_bytes: u64,
    pub batch_pct: f64,
    pub mbps: f64,
    pub eta_secs: Option<u64>,
    pub ep_key: Option<String>,
    pub device_name: Option<String>,
    pub kind: String, // "episodes" | "dictionaries"
    pub stage: String, // "preparing" | "uploading" | "completed" | "skipped" | "syncing" | "done" | "cancelled" | "error"
    pub message: Option<String>,
}

/// Cancel an in-flight Kyomi Mobile LAN transfer cleanly between chunks/files.
pub fn cancel_mobile_transfer(st: &AppState) {
    st.mobile_transfer_cancel.store(true, Ordering::SeqCst);
}

#[derive(Debug, Clone)]
struct BatchTransferCtx {
    kind: String,
    device_name: Option<String>,
    ep_key: Option<String>,
    streamed: Arc<AtomicU64>,
    body_complete: Arc<AtomicBool>,
    body_sent: Arc<tokio::sync::Notify>,
    batch_bytes_before: u64,
    batch_total_bytes: u64,
    batch_started: Instant,
}

fn compute_batch_metrics(
    batch_bytes_sent: u64,
    batch_total_bytes: u64,
    elapsed_secs: f64,
) -> (f64, f64, Option<u64>) {
    let safe_elapsed = elapsed_secs.max(0.05);
    let mbps = (batch_bytes_sent as f64) / (1024.0 * 1024.0) / safe_elapsed;
    let batch_pct = if batch_total_bytes > 0 {
        ((batch_bytes_sent as f64 / batch_total_bytes as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        100.0
    };
    let eta_secs = if batch_total_bytes > batch_bytes_sent && batch_bytes_sent > 0 && mbps > 0.01 {
        let remaining_bytes = (batch_total_bytes - batch_bytes_sent) as f64;
        let bytes_per_sec = (batch_bytes_sent as f64) / safe_elapsed;
        if bytes_per_sec > 1.0 {
            Some((remaining_bytes / bytes_per_sec).ceil().max(1.0) as u64)
        } else {
            None
        }
    } else if batch_bytes_sent >= batch_total_bytes && batch_total_bytes > 0 {
        Some(0)
    } else {
        None
    };
    (batch_pct, mbps, eta_secs)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileEpisodeTransferItem {
    pub ep_key: String,
    pub video_path: String,
    pub subtitle_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileSyncStateReport {
    pub protocol_version: u32,
    pub pulled_progress: usize,
    pub pushed_progress: usize,
    pub pulled_words: usize,
    pub pushed_words: usize,
    pub linked_anilist: bool,
    pub anilist_warning: Option<String>,
    pub sync_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileTransferReport {
    pub uploaded_files: usize,
    pub skipped_files: usize,
    pub sync_error: Option<String>,
    pub sync_report: Option<MobileSyncStateReport>,
}

fn lan_probe_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_millis(380))
            // Reachability is bounded by connect_timeout. After connecting,
            // allow a cold library scan and the complete status body to arrive.
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

fn lan_upload_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .tcp_nodelay(true)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

pub fn normalize_mobile_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.contains(':') {
        format!("http://{trimmed}")
    } else {
        format!("http://{trimmed}:8080")
    };
    let parsed = reqwest::Url::parse(&with_scheme).ok()?;
    let host = parsed.host_str()?;
    let port = parsed.port_or_known_default().unwrap_or(8080);
    Some(format!("{}://{}:{}", parsed.scheme(), host, port))
}

fn read_saved_last_url(conn: &Connection) -> Option<String> {
    db::get_setting(conn, "pref.mobile_last_url")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            db::get_setting(conn, "pref.ipad_last_url")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
        })
}

fn read_recent_device_urls(conn: &Connection) -> Vec<String> {
    let mut urls: Vec<String> = db::get_setting(conn, "pref.mobile_recent_devices")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default();
    if let Some(last) = read_saved_last_url(conn) {
        urls.retain(|url| !url.eq_ignore_ascii_case(&last));
        urls.insert(0, last);
    }
    urls
}

fn remember_mobile_device(conn: &Connection, base_url: &str) {
    let Some(norm) = normalize_mobile_url(base_url) else {
        return;
    };
    let _ = db::set_setting(conn, "pref.mobile_last_url", &norm);
    let mut recent = read_recent_device_urls(conn);
    recent.retain(|u| !u.eq_ignore_ascii_case(&norm));
    recent.insert(0, norm);
    recent.truncate(6);
    if let Ok(json_s) = serde_json::to_string(&recent) {
        let _ = db::set_setting(conn, "pref.mobile_recent_devices", &json_s);
    }
}

async fn probe_kyomi_mobile(base_url: &str) -> Option<MobileStatus> {
    let norm = normalize_mobile_url(base_url)?;
    let resp = lan_probe_client()
        .get(format!("{norm}/api/status"))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    if body.get("app").and_then(|a| a.as_str()) != Some("Kyomi") {
        return None;
    }

    let protocol_version = body
        .get("protocolVersion")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as u32;
    let platform = body
        .get("platform")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let device_name = body
        .get("deviceName")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let anilist_connected = body
        .get("anilistConnected")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let total_formatted = body
        .get("totalFormatted")
        .and_then(|v| v.as_str())
        .unwrap_or("0 MB")
        .to_string();

    let mut series_out: Vec<MobileRemoteSeries> = Vec::new();
    if let Some(arr) = body.get("series").and_then(|v| v.as_array()) {
        for s in arr {
            let name = s
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let anilist_id = s.get("anilistId").and_then(|v| v.as_i64());
            let mut eps_out = Vec::new();
            if let Some(eps) = s.get("episodes").and_then(|v| v.as_array()) {
                for ep in eps {
                    let video_name = ep
                        .get("videoName")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if video_name.is_empty() {
                        continue;
                    }
                    eps_out.push(MobileRemoteEpisode {
                        video_name,
                        episode_number: ep.get("episodeNumber").and_then(|v| v.as_f64()),
                        video_size_bytes: ep.get("videoSizeBytes").and_then(|v| v.as_u64()),
                        subtitle_name: ep
                            .get("subtitleName")
                            .and_then(|v| v.as_str())
                            .map(String::from),
                        subtitle_size_bytes: ep.get("subtitleSizeBytes").and_then(|v| v.as_u64()),
                        position_ms: ep.get("positionMs").and_then(|v| v.as_i64()).unwrap_or(0),
                        duration_ms: ep.get("durationMs").and_then(|v| v.as_i64()).unwrap_or(0),
                        completed: ep.get("completed").and_then(|v| v.as_bool()).unwrap_or(false),
                        updated_at: ep.get("updatedAt").and_then(|v| v.as_i64()).unwrap_or(0),
                    });
                }
            }
            series_out.push(MobileRemoteSeries {
                name,
                anilist_id,
                episodes: eps_out,
            });
        }
    }

    let dicts: Vec<String> = body
        .get("dictionaries")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|d| d.get("title").and_then(|t| t.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();

    Some(MobileStatus {
        reachable: true,
        base_url: norm,
        protocol_version,
        platform,
        device_name,
        anilist_connected,
        total_formatted,
        series_count: series_out.len(),
        dictionary_count: dicts.len(),
        dictionaries: dicts,
        series: series_out,
    })
}

fn local_lan_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.168.1.1:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_unspecified() => Some(v4),
        _ => None,
    }
}

const MOBILE_HTTP_PORTS: [u16; 3] = [8080, 8088, 8765];

fn discovery_reply_url(data: &[u8], peer: std::net::IpAddr) -> Option<String> {
    let reply: Value = serde_json::from_slice(data).ok()?;
    if reply.get("app")?.as_str()? != "Kyomi" {
        return None;
    }
    // Use the responding interface, even when the phone advertises its VPN address.
    let port = match reply.get("port") {
        Some(value) => u16::try_from(value.as_u64()?).ok()?,
        None => reply.get("url").and_then(Value::as_str)
            .and_then(|url| reqwest::Url::parse(url).ok())
            .and_then(|url| url.port()).unwrap_or(MOBILE_HTTP_PORTS[0]),
    };
    (port != 0).then(|| format!("http://{peer}:{port}"))
}

#[test]
fn discovery_handles_dynamic_ports_and_legacy_replies() {
    let peer = "192.168.1.8".parse().unwrap();
    for (data, port) in [
        (json!({"app":"Kyomi","port":50321}),50321),
        (json!({"app":"Kyomi","url":"http://10.0.0.1:8088"}),8088),
        (json!({"app":"Kyomi"}),8080),
    ] {
        assert_eq!(discovery_reply_url(data.to_string().as_bytes(),peer).unwrap(),format!("http://{peer}:{port}"));
    }
    assert!(discovery_reply_url(br#"{"app":"Kyomi","port":65536}"#, peer).is_none());
    assert_eq!(MOBILE_HTTP_PORTS, [8080,8088,8765]);
}

/// Fast UDP broadcast discovery (`:48888`) for Protocol v2 Kyomi Mobile (iOS & Android) devices on any subnet/port.
fn udp_discover_urls(my_ip: Option<Ipv4Addr>) -> Vec<String> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(65)));

    let payload = b"KYOMI_DISCOVER";
    let _ = sock.send_to(payload, SocketAddrV4::new(Ipv4Addr::BROADCAST, 48888));
    if let Some(ip) = my_ip {
        let o = ip.octets();
        let subnet_bcast = Ipv4Addr::new(o[0], o[1], o[2], 255);
        let _ = sock.send_to(payload, SocketAddrV4::new(subnet_bcast, 48888));
    }

    let mut urls = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(160);
    let mut buf = [0u8; 1024];
    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, src)) if n > 0 => {
                if let Some(url) = discovery_reply_url(&buf[..n], src.ip()) {
                    if !urls.contains(&url) {
                        urls.push(url);
                    }
                }
            }
            _ => break,
        }
    }
    urls
}

pub async fn check_mobile_status(st: &AppState, override_url: Option<String>) -> Option<MobileStatus> {
    let target = override_url
        .filter(|s| !s.trim().is_empty())
        .or_else(|| read_saved_last_url(&st.db_read()));
    let url = target?;
    let status = probe_kyomi_mobile(&url).await?;
    remember_discovery(st, std::slice::from_ref(&status));
    Some(status)
}

async fn discover_devices(
    st: &AppState,
    manual_hint: Option<String>,
    updates: Option<discovery::Updates<'_>>,
) -> Vec<MobileStatus> {
    let ip = local_lan_ipv4();
    let bonjour = tokio::task::spawn_blocking(discovery::bonjour_urls);
    let udp = tokio::task::spawn_blocking(move || udp_discover_urls(ip));
    let recent = read_recent_device_urls(&st.db_read());
    let found = discovery::resolve(
        manual_hint.into_iter().chain(recent).collect(),
        async { udp.await.unwrap_or_default() },
        async { bonjour.await.unwrap_or_default() },
        updates,
        &MOBILE_HTTP_PORTS,
        |port, tried| ip.map(|ip| discovery::fallback_urls(ip, port, tried)).unwrap_or_default(),
    ).await;
    remember_discovery(st, &found);
    found
}

// Discovery and passive status checks can finish after the user has selected
// or started using a different device. Update the candidate cache without
// overwriting `pref.mobile_last_url`.
fn remember_discovery(st: &AppState, found: &[MobileStatus]) {
    if found.is_empty() {
        return;
    }
    {
        let db = st.db();
        let mut urls = Vec::new();
        let mut seen = HashSet::new();
        for url in read_saved_last_url(&db)
            .into_iter()
            .chain(found.iter().map(|device| device.base_url.clone()))
            .chain(read_recent_device_urls(&db))
        {
            if seen.insert(url.to_ascii_lowercase()) {
                urls.push(url);
                if urls.len() == 6 {
                    break;
                }
            }
        }
        if let Ok(json) = serde_json::to_string(&urls) {
            let _ = db::set_setting(&db, "pref.mobile_recent_devices", &json);
        }
    }
    crate::backup::mark_dirty();
}

pub async fn discover_mobile_devices(
    st: &AppState,
    manual_hint: Option<String>,
    updates: discovery::Updates<'_>,
) -> Result<Vec<MobileStatus>> {
    Ok(discover_devices(st, manual_hint, Some(updates)).await)
}

pub async fn discover_mobile(st: &AppState, manual_hint: Option<String>) -> Result<Option<MobileStatus>> {
    Ok(discover_devices(st, manual_hint, None).await.into_iter().next())
}

fn build_series_metadata_payload(conn: &Connection, anilist_id: i64, clean_series: &str) -> Value {
    if anilist_id <= 0 {
        return json!({ "name": clean_series });
    }

    let media_opt = conn
        .query_row(
            "SELECT title_romaji, title_english, title_native, description, format, status, season, season_year,
                    average_score, episodes, studios, genres, cover_color
             FROM media WHERE anilist_id = ?1",
            [anilist_id],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, Option<String>>(12)?,
                ))
            },
        )
        .ok();

    let Some((
        title_romaji,
        title_english,
        title_native,
        description,
        format,
        status,
        season,
        season_year,
        average_score,
        total_episodes,
        studios_raw,
        genres_raw,
        cover_color,
    )) = media_opt
    else {
        return json!({ "name": clean_series, "anilistId": anilist_id });
    };

    let studio: Option<String> = studios_raw
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .and_then(|v| v.into_iter().next());
    let genres: Vec<String> = genres_raw
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default();

    let mut ep_map = Map::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT number, title_en, title_ja, title_romaji, air_date, runtime
         FROM episodes WHERE anilist_id = ?1 AND is_special = 0 ORDER BY number",
    ) {
        if let Ok(rows) = stmt.query_map([anilist_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<i64>>(5)?,
            ))
        }) {
            for (num, ten, tja, trom, air, rt) in rows.flatten() {
                if num > 0 {
                    ep_map.insert(
                        num.to_string(),
                        json!({
                            "episodeNumber": num,
                            "titleEn": ten,
                            "titleJa": tja,
                            "titleRomaji": trom,
                            "airDate": air,
                            "runtimeMinutes": rt,
                        }),
                    );
                }
            }
        }
    }

    json!({
        "name": clean_series,
        "anilistId": anilist_id,
        "metadata": {
            "anilistId": anilist_id,
            "titleRomaji": title_romaji,
            "titleEnglish": title_english,
            "titleNative": title_native,
            "synopsis": description,
            "format": format,
            "status": status,
            "season": season,
            "seasonYear": season_year,
            "averageScore": average_score,
            "totalEpisodes": total_episodes,
            "studio": studio,
            "genres": genres,
            "coverColorHex": cover_color,
            "episodes": ep_map,
        }
    })
}

// Keep the transfer protocol independent of the desktop window lifecycle.
pub trait TransferEvents: Clone + Send + Sync + 'static {
    fn progress(&self, event: MobileTransferProgress);
    fn library_changed(&self);
    fn watched(&self, state: &Arc<AppState>, id: i64, episode: i64);
}

impl TransferEvents for AppHandle {
    fn progress(&self, event: MobileTransferProgress) {
        let _ = self.emit("mobile-transfer-progress", event);
    }

    fn library_changed(&self) {
        let _ = self.emit("library-changed", ());
    }

    fn watched(&self, state: &Arc<AppState>, id: i64, episode: i64) {
        crate::anilist_sync::on_episode_watched(self, state, id, Some(episode));
    }
}

#[cfg(test)]
mod integration;

struct UploadReceipt {
    bytes: u64,
    unchanged: bool,
}

impl UploadReceipt {
    fn from_response(bytes: u64, response: Option<Value>) -> Self {
        // Legacy devices confirm success without a comparison result.
        let unchanged = response.as_ref().and_then(|body| body["unchanged"].as_bool()).unwrap_or(false);
        Self { bytes, unchanged }
    }
}

// Mobile's `/api/upload-dictionary` has always replied with
// `{ "ok": true, "dictionary": <title>, "terms": <count> }` (`terms` may be 0
// for kanji, frequency, or pitch-accent dictionaries). Reject unrelated 2xx payloads.
fn confirm_dictionary_receipt(body: &Value) -> Result<()> {
    let ok = body.get("ok").and_then(Value::as_bool) == Some(true);
    let has_title = body
        .get("dictionary")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    let has_terms = body.get("terms").and_then(Value::as_u64).is_some();
    if ok && has_title && has_terms {
        return Ok(());
    }
    bail!("Mobile did not return a valid dictionary import receipt. Check the device before retrying.")
}

#[test]
fn dictionary_receipt_requires_mobile_import_fields() {
    confirm_dictionary_receipt(&json!({"ok": true, "dictionary": "JMdict", "terms": 205000}))
        .unwrap();
    confirm_dictionary_receipt(&json!({"ok": true, "dictionary": "KANJIDIC", "terms": 0}))
        .unwrap();
    for invalid in [
        json!({"app": "Kyomi", "protocolVersion": 2}),
        json!({"ok": true}),
        json!({"ok": false, "dictionary": "JMdict", "terms": 10}),
        json!({"ok": true, "dictionary": "   ", "terms": 10}),
        json!({"ok": true, "dictionary": "JMdict", "terms": -1}),
        json!({"ok": true, "dictionary": "JMdict", "terms": "10"}),
    ] {
        assert!(
            confirm_dictionary_receipt(&invalid).is_err(),
            "expected rejection for {invalid}"
        );
    }
}

#[test]
fn only_a_confirmed_identical_upload_is_counted_as_skipped() {
    for body in [None, Some(json!({"ok":true})), Some(json!({"unchanged":false}))] {
        assert!(!UploadReceipt::from_response(5, body).unchanged);
    }
    let identical = UploadReceipt::from_response(5, Some(json!({"unchanged":true})));
    assert!(identical.unchanged);
    assert_eq!(identical.bytes, 5);
}

async fn stream_file_to_endpoint(
    app: &impl TransferEvents,
    endpoint_url: &str,
    file_path: &Path,
    display_file_name: &str,
    series_name: &str,
    file_index: usize,
    total_files: usize,
    cancel: Arc<AtomicBool>,
    batch: &BatchTransferCtx,
) -> Result<UploadReceipt> {
    if cancel.load(Ordering::SeqCst) {
        bail!("Transfer cancelled");
    }

    let meta = tokio::fs::metadata(file_path)
        .await
        .with_context(|| format!("Cannot read {}", file_path.display()))?;
    let total_bytes = meta.len();
    let file = tokio::fs::File::open(file_path)
        .await
        .with_context(|| format!("Cannot open {}", file_path.display()))?;

    // Emit initial 0% event for this file immediately so the UI shows it before TCP buffers fill.
    {
        let (batch_pct, mbps, eta_secs) = compute_batch_metrics(
            batch.batch_bytes_before,
            batch.batch_total_bytes,
            batch.batch_started.elapsed().as_secs_f64(),
        );
        app.progress(MobileTransferProgress {
            file_name: display_file_name.to_string(),
            series_name: series_name.to_string(),
            file_index,
            total_files,
            bytes_sent: 0,
            total_bytes,
            pct: 0.0,
            batch_bytes_sent: batch.batch_bytes_before,
            batch_total_bytes: batch.batch_total_bytes,
            batch_pct: batch_pct.min(99.9),
            mbps,
            eta_secs,
            ep_key: batch.ep_key.clone(),
            device_name: batch.device_name.clone(),
            kind: batch.kind.clone(),
            stage: "uploading".into(),
            message: None,
        });
    }

    let started = Instant::now();
    let app_prog = app.clone();
    let fname_prog = display_file_name.to_string();
    let sname_prog = series_name.to_string();
    let batch_prog = batch.clone();
    let cancel_prog = cancel.clone();
    let mut sent: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_millis(200);

    let reader_stream = ReaderStream::with_capacity(file, 128 * 1024).map(move |chunk_res| {
        if cancel_prog.load(Ordering::SeqCst) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "Transfer cancelled",
            ));
        }
        if let Ok(ref bytes) = chunk_res {
            sent = sent.saturating_add(bytes.len() as u64);
            batch_prog.streamed.store(sent, Ordering::Relaxed);
            if sent == total_bytes && !batch_prog.body_complete.swap(true, Ordering::AcqRel) {
                batch_prog.body_sent.notify_one();
            }
            if last_emit.elapsed() >= Duration::from_millis(100) || sent >= total_bytes {
                last_emit = Instant::now();
                let batch_sent = batch_prog.batch_bytes_before.saturating_add(sent);
                let (batch_pct, batch_mbps, eta_secs) = compute_batch_metrics(
                    batch_sent,
                    batch_prog.batch_total_bytes,
                    batch_prog.batch_started.elapsed().as_secs_f64(),
                );
                let file_elapsed = started.elapsed().as_secs_f64().max(0.05);
                let file_mbps = (sent as f64) / (1024.0 * 1024.0) / file_elapsed;
                let mbps = if batch_mbps > 0.05 { batch_mbps } else { file_mbps };
                let pct = if total_bytes > 0 {
                    ((sent as f64 / total_bytes as f64) * 100.0).clamp(0.0, 99.9)
                } else {
                    100.0
                };
                app_prog.progress(MobileTransferProgress {
                    file_name: fname_prog.clone(),
                    series_name: sname_prog.clone(),
                    file_index,
                    total_files,
                    bytes_sent: sent,
                    total_bytes,
                    pct,
                    batch_bytes_sent: batch_sent,
                    batch_total_bytes: batch_prog.batch_total_bytes,
                    batch_pct: batch_pct.min(99.9),
                    mbps,
                    eta_secs,
                    ep_key: batch_prog.ep_key.clone(),
                    device_name: batch_prog.device_name.clone(),
                    kind: batch_prog.kind.clone(),
                    stage: "uploading".into(),
                    message: None,
                });
            }
        }
        chunk_res
    });

    if total_bytes == 0 && !batch.body_complete.swap(true, Ordering::AcqRel) {
        batch.body_sent.notify_one();
    }

    let resp = lan_upload_client()
        .post(endpoint_url)
        .header(reqwest::header::CONTENT_LENGTH, total_bytes)
        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
        .body(reqwest::Body::wrap_stream(reader_stream))
        .send()
        .await
        .map_err(|e| {
            if batch.kind == "dictionaries" && batch.body_complete.load(Ordering::Acquire) {
                anyhow!("Mobile did not confirm importing {display_file_name}. Check the device before retrying.")
            } else if cancel.load(Ordering::SeqCst) {
                anyhow!("Transfer cancelled")
            } else {
                anyhow!("Transfer failed for {display_file_name}: {}", e.without_url())
            }
        })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err_txt = resp.text().await.unwrap_or_default();
        bail!("Mobile device returned HTTP {status} for {display_file_name}: {err_txt}");
    }

    let reply = if batch.kind == "dictionaries" {
        let body = resp.json::<Value>().await.map_err(|_| {
            anyhow!("Mobile did not return a valid dictionary import receipt for {display_file_name}. Check the device before retrying.")
        })?;
        confirm_dictionary_receipt(&body).map_err(|_| {
            anyhow!("Mobile did not return a valid dictionary import receipt for {display_file_name}. Check the device before retrying.")
        })?;
        Some(body)
    } else if endpoint_url.ends_with("&skipIdentical=true") {
        resp.json::<Value>().await.ok()
    } else {
        None
    };
    let receipt = UploadReceipt::from_response(total_bytes, reply);
    let batch_sent_after = batch.batch_bytes_before.saturating_add(total_bytes);
    let (batch_pct, mbps, eta_secs) = compute_batch_metrics(
        batch_sent_after,
        batch.batch_total_bytes,
        batch.batch_started.elapsed().as_secs_f64(),
    );
    app.progress(MobileTransferProgress {
        file_name: display_file_name.to_string(),
        series_name: series_name.to_string(),
        file_index,
        total_files,
        bytes_sent: total_bytes,
        total_bytes,
        pct: 100.0,
        batch_bytes_sent: batch_sent_after,
        batch_total_bytes: batch.batch_total_bytes,
        batch_pct,
        mbps,
        eta_secs,
        ep_key: batch.ep_key.clone(),
        device_name: batch.device_name.clone(),
        kind: batch.kind.clone(),
        stage: if receipt.unchanged { "skipped" } else { "completed" }.into(),
        message: Some(if receipt.unchanged { "Already on device" } else { "Transferred" }.into()),
    });

    Ok(receipt)
}

/// Stream selected episodes + paired `.ja.srt`/`.ja.ass` sidecar subtitles directly to Kyomi Mobile (iOS & Android)!
/// Automatically skips identical multi-hundred-MB video files already present on Protocol v2 devices while pushing updated `.ja` subtitles.
pub async fn transfer_episodes(
    app: &impl TransferEvents,
    st: &Arc<AppState>,
    base_url: &str,
    anilist_id: Option<i64>,
    series_title: &str,
    items: Vec<MobileEpisodeTransferItem>,
    skip_existing: bool,
) -> Result<MobileTransferReport> {
    st.mobile_transfer_cancel.store(false, Ordering::SeqCst);

    let norm_base = normalize_mobile_url(base_url)
        .ok_or_else(|| anyhow!("Invalid Kyomi Mobile address"))?;
    let clean_series = crate::qbit::sanitize_save_folder_name(series_title);
    let aid = anilist_id.unwrap_or(0);

    // Emit immediate "preparing" event so the UI renders a progress bar on click with 0ms delay.
    app.progress(MobileTransferProgress {
        file_name: "Connecting to device…".into(),
        series_name: clean_series.clone(),
        file_index: 0,
        total_files: items.len(),
        bytes_sent: 0,
        total_bytes: 0,
        pct: 0.0,
        batch_bytes_sent: 0,
        batch_total_bytes: 0,
        batch_pct: 0.0,
        mbps: 0.0,
        eta_secs: None,
        ep_key: None,
        device_name: None,
        kind: "episodes".into(),
        stage: "preparing".into(),
        message: Some("Checking device & preparing episodes…".into()),
    });

    let pre_status = probe_kyomi_mobile(&norm_base).await;
    let device_name = pre_status
        .as_ref()
        .and_then(|s| s.device_name.clone().or_else(|| s.platform.clone()));

    // 1. Ensure series folder (+ optional Protocol v2 AniList metadata) exists on Mobile (`POST /api/series`)
    let create_payload = {
        let conn = st.db_read();
        build_series_metadata_payload(&conn, aid, &clean_series)
    };
    let create_resp = lan_upload_client()
        .post(format!("{norm_base}/api/series"))
        .json(&create_payload)
        .send()
        .await
        .map_err(|e| anyhow!("Could not reach Kyomi Mobile at {norm_base}: {}", e.without_url()))?;
    if !create_resp.status().is_success() {
        bail!(
            "Kyomi Mobile rejected series folder creation (HTTP {})",
            create_resp.status()
        );
    }

    remember_mobile_device(&st.db(), &norm_base);
    crate::backup::mark_dirty();

    // Map remote files already present in `clean_series` on Mobile for smart byte-size deduplication
    let mut remote_videos: HashMap<String, Option<u64>> = HashMap::new();
    if let Some(ref mst) = pre_status {
        if let Some(rem_series) = mst
            .series
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(&clean_series) || (aid > 0 && s.anilist_id == Some(aid)))
        {
            for rep in &rem_series.episodes {
                remote_videos.insert(rep.video_name.to_ascii_lowercase(), rep.video_size_bytes);
            }
        }
    }

    // Queue entries: (local_path, target_name, ep_key, byte_size)
    let mut upload_queue: Vec<(PathBuf, String, String, u64)> = Vec::new();
    let mut skipped_files = 0usize;

    for ep in &items {
        let vpath = PathBuf::from(&ep.video_path);
        if !vpath.is_file() {
            bail!("Episode {} is missing or unreadable. Check your library and try again.", ep.ep_key);
        }
        let vname = vpath
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("Episode_{}.mkv", ep.ep_key));
        let vstem = vpath
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("Episode_{}", ep.ep_key));

        let local_vsize = std::fs::metadata(&vpath).map(|m| m.len()).ok();
        let skip_vid = skip_existing
            && local_vsize.is_some()
            && remote_videos.get(&vname.to_ascii_lowercase()).copied().flatten() == local_vsize;

        if skip_vid {
            skipped_files += 1;
            app.progress(MobileTransferProgress {
                file_name: vname,
                series_name: clean_series.clone(),
                file_index: 0,
                total_files: items.len(),
                bytes_sent: 0,
                total_bytes: local_vsize.unwrap_or(0),
                pct: 100.0,
                batch_bytes_sent: 0,
                batch_total_bytes: 0,
                batch_pct: 0.0,
                mbps: 0.0,
                eta_secs: None,
                ep_key: Some(ep.ep_key.clone()),
                device_name: device_name.clone(),
                kind: "episodes".into(),
                stage: "skipped".into(),
                message: Some("Already on device ✓".into()),
            });
        } else {
            upload_queue.push((vpath.clone(), vname, ep.ep_key.clone(), local_vsize.unwrap_or(0)));
        }

        // Resolve sidecar subtitle: explicit -> linked in DB -> sibling `.ja.srt`/`.ja.ass` on disk
        let resolved_sub = ep
            .subtitle_path
            .as_ref()
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| crate::subtitles::discover_existing_ja_sidecar(&vpath));

        if let Some(sub_pb) = resolved_sub {
            let ext = sub_pb
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("srt")
                .to_ascii_lowercase();
            let sub_fname_low = sub_pb
                .file_name()
                .map(|f| f.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let cc_part = if sub_fname_low.contains(".cc.") { ".cc" } else { "" };
            let paired_sub_name = format!("{vstem}.ja{cc_part}.{ext}");

            let local_ssize = std::fs::metadata(&sub_pb).map(|m| m.len()).ok();
            // Edits to timestamps often keep exactly the same byte length.
            // Send the bytes and let Mobile compare against its active file.
            upload_queue.push((sub_pb, paired_sub_name, ep.ep_key.clone(), local_ssize.unwrap_or(0)));
        }
    }

    let total_files = upload_queue.len();
    let batch_total_bytes: u64 = upload_queue.iter().map(|(_, _, _, sz)| *sz).sum();
    let batch_started = Instant::now();
    let mut batch_bytes_done: u64 = 0;
    let mut uploaded_files = 0usize;
    let enc_series =
        percent_encoding::utf8_percent_encode(&clean_series, percent_encoding::NON_ALPHANUMERIC);

    for (idx, (local_path, target_name, ep_key, _est_size)) in upload_queue.into_iter().enumerate() {
        let enc_name =
            percent_encoding::utf8_percent_encode(&target_name, percent_encoding::NON_ALPHANUMERIC);
        let mut endpoint = format!("{norm_base}/api/upload?series={enc_series}&filename={enc_name}");
        // Status only lists the active subtitle, which can be a retime.
        // Let the receiver compare the original, even if it is not active.
        if skip_existing && crate::subtitles::is_subtitle_file(Path::new(&target_name)) {
            endpoint.push_str("&skipIdentical=true");
        }
        let batch_ctx = BatchTransferCtx {
            kind: "episodes".into(),
            device_name: device_name.clone(),
            ep_key: Some(ep_key.clone()),
            streamed: Arc::default(),
            body_complete: Arc::default(),
            body_sent: Arc::default(),
            batch_bytes_before: batch_bytes_done,
            batch_total_bytes,
            batch_started,
        };
        match stream_file_to_endpoint(
            app,
            &endpoint,
            &local_path,
            &target_name,
            &clean_series,
            idx + 1,
            total_files,
            st.mobile_transfer_cancel.clone(),
            &batch_ctx,
        )
        .await
        {
            Ok(receipt) => {
                batch_bytes_done = batch_bytes_done.saturating_add(receipt.bytes);
                if receipt.unchanged {
                    skipped_files += 1;
                } else {
                    uploaded_files += 1;
                }
            }
            Err(e) => {
                let is_cancelled = st.mobile_transfer_cancel.load(Ordering::SeqCst);
                app.progress(MobileTransferProgress {
                    file_name: target_name,
                    series_name: clean_series.clone(),
                    file_index: idx + 1,
                    total_files,
                    bytes_sent: 0,
                    total_bytes: 0,
                    pct: 0.0,
                    batch_bytes_sent: batch_bytes_done,
                    batch_total_bytes,
                    batch_pct: if batch_total_bytes > 0 {
                        (batch_bytes_done as f64 / batch_total_bytes as f64) * 100.0
                    } else {
                        0.0
                    },
                    mbps: 0.0,
                    eta_secs: None,
                    ep_key: Some(ep_key),
                    device_name: device_name.clone(),
                    kind: "episodes".into(),
                    stage: if is_cancelled { "cancelled" } else { "error" }.into(),
                    message: Some(e.to_string()),
                });
                return Err(e);
            }
        }
    }

    // Best-effort Protocol v2 watch-progress & saved-words sync right after transfer
    let (sync_report, sync_error) = if pre_status.as_ref().map_or(true, |s| s.protocol_version >= 2) {
        app.progress(MobileTransferProgress {
            file_name: "Syncing watch progress & vocabulary…".into(),
            series_name: clean_series.clone(),
            file_index: total_files,
            total_files,
            bytes_sent: batch_bytes_done,
            total_bytes: batch_total_bytes,
            pct: 100.0,
            batch_bytes_sent: batch_bytes_done,
            batch_total_bytes,
            batch_pct: 100.0,
            mbps: 0.0,
            eta_secs: Some(0),
            ep_key: None,
            device_name: device_name.clone(),
            kind: "episodes".into(),
            stage: "syncing".into(),
            message: Some("Syncing watch progress & saved words…".into()),
        });
        match sync_mobile_state(app, st, &norm_base).await {
            Ok(report) => {
                let error = report.sync_error.clone();
                (Some(report), error)
            },
            Err(error) => (None, Some(error.to_string())),
        }
    } else {
        (None, None)
    };

    app.progress(MobileTransferProgress {
        file_name: String::new(),
        series_name: clean_series,
        file_index: total_files,
        total_files,
        bytes_sent: batch_bytes_done,
        total_bytes: batch_total_bytes,
        pct: 100.0,
        batch_bytes_sent: batch_bytes_done,
        batch_total_bytes,
        batch_pct: 100.0,
        mbps: 0.0,
        eta_secs: Some(0),
        ep_key: None,
        device_name,
        kind: "episodes".into(),
        stage: "done".into(),
        message: Some(format!("Transferred {uploaded_files} file(s)")),
    });

    Ok(MobileTransferReport {
        uploaded_files,
        skipped_files,
        sync_error,
        sync_report,
    })
}

#[derive(Default)]
struct DictionaryBatch {
    sent: usize,
    failures: Vec<String>,
}

impl DictionaryBatch {
    fn record(&mut self, name: &str, result: Result<()>) {
        match result {
            Ok(()) => self.sent += 1,
            Err(err) => self.failures.push(format!("{name}: {err}")),
        }
    }

    fn finish(self) -> Result<usize> {
        if !self.failures.is_empty() {
            bail!("Synced {} dictionaries. {} failed. {}", self.sent, self.failures.len(),
                self.failures.join("; "));
        }
        Ok(self.sent)
    }
}

#[test]
fn a_rejected_dictionary_does_not_block_the_next_archive() {
    let mut batch = DictionaryBatch::default();
    batch.record("old.zip", Err(anyhow!("HTTP 400")));
    batch.record("new.zip", Ok(()));
    let summary = batch.finish().unwrap_err().to_string();
    assert!(summary.contains("Synced 1") && summary.contains("old.zip"));
}

// Bounded confirmation timeouts after a dictionary archive finishes streaming:
// large archives (e.g. Jitendex) can take minutes to index into SQLite on
// mobile, while cancelled uploads wait up to 60s (ADR 004) for the current receipt.
const DICTIONARY_CONFIRM_TIMEOUT: Duration = Duration::from_secs(300);
const DICTIONARY_CANCEL_CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);

/// 1-click "Send Yomitan Dictionaries to Mobile" (`POST /api/upload-dictionary?filename=<dict.zip>`).
pub async fn transfer_dictionaries(
    app: &impl TransferEvents,
    st: &AppState,
    base_url: &str,
) -> Result<usize> {
    transfer_dictionaries_with_timeouts(
        app,
        st,
        base_url,
        DICTIONARY_CONFIRM_TIMEOUT,
        DICTIONARY_CANCEL_CONFIRM_TIMEOUT,
    )
    .await
}

async fn transfer_dictionaries_with_timeouts(
    app: &impl TransferEvents,
    st: &AppState,
    base_url: &str,
    confirm_timeout: Duration,
    cancel_confirm_timeout: Duration,
) -> Result<usize> {
    st.mobile_transfer_cancel.store(false, Ordering::SeqCst);

    let norm_base = normalize_mobile_url(base_url)
        .ok_or_else(|| anyhow!("Invalid Kyomi Mobile address"))?;
    let zips = crate::dictionary::list_shared_dict_zips(&st.data_dir);
    if zips.is_empty() {
        bail!("No shared Yomitan .zip dictionaries found yet. Import a Yomitan .zip or click '1-Click Download JMdict + KANJIDIC' in Settings → Subtitles & Dictionaries first.");
    }

    let total = zips.len();
    let batch_total_bytes: u64 = zips
        .iter()
        .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .sum();
    let pre_status = probe_kyomi_mobile(&norm_base).await;
    let device_name = pre_status
        .as_ref()
        .and_then(|s| s.device_name.clone().or_else(|| s.platform.clone()));

    app.progress(MobileTransferProgress {
        file_name: "Preparing dictionaries…".into(),
        series_name: "Yomitan Dictionaries".into(),
        file_index: 0,
        total_files: total,
        bytes_sent: 0,
        total_bytes: 0,
        pct: 0.0,
        batch_bytes_sent: 0,
        batch_total_bytes,
        batch_pct: 0.0,
        mbps: 0.0,
        eta_secs: None,
        ep_key: None,
        device_name: device_name.clone(),
        kind: "dictionaries".into(),
        stage: "preparing".into(),
        message: Some("Preparing Yomitan dictionaries…".into()),
    });

    let batch_started = Instant::now();
    let mut batch_bytes_done: u64 = 0;
    let mut batch = DictionaryBatch::default();
    let mut attempted = 0;
    let mut cancelled = false;
    for (idx, zip_path) in zips.into_iter().enumerate() {
        if st.mobile_transfer_cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        attempted = idx + 1;
        let fname = zip_path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| "dictionary.zip".to_string());
        let enc_name =
            percent_encoding::utf8_percent_encode(&fname, percent_encoding::NON_ALPHANUMERIC);
        let endpoint = format!("{norm_base}/api/upload-dictionary?filename={enc_name}");
        let batch_ctx = BatchTransferCtx {
            kind: "dictionaries".into(),
            device_name: device_name.clone(),
            ep_key: None,
            streamed: Arc::default(),
            body_complete: Arc::default(),
            body_sent: Arc::default(),
            batch_bytes_before: batch_bytes_done,
            batch_total_bytes,
            batch_started,
        };
        let transfer = stream_file_to_endpoint(
            app,
            &endpoint,
            &zip_path,
            &fname,
            "Yomitan Dictionaries",
            idx + 1,
            total,
            st.mobile_transfer_cancel.clone(),
            &batch_ctx,
        );
        // Once the complete request has left the reader, Mobile may already
        // be committing the dictionary. Bound the confirmation wait whether
        // cancelled or stalled, and keep its receipt before stopping the queue.
        tokio::pin!(transfer);
        let result = tokio::select! {
            result = &mut transfer => result,
            _ = async {
                batch_ctx.body_sent.notified().await;
                tokio::time::sleep(confirm_timeout).await;
            } => {
                Err(anyhow!(
                    "Mobile did not confirm importing {fname} before the timeout. Check the device before retrying."
                ))
            }
            _ = async {
                while !st.mobile_transfer_cancel.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            } => {
                if !batch_ctx.body_complete.load(Ordering::Acquire) {
                    Err(anyhow!("Dictionary transfer cancelled"))
                } else {
                    tokio::time::timeout(cancel_confirm_timeout, &mut transfer)
                        .await.unwrap_or_else(|_| Err(anyhow!(
                            "Mobile did not confirm importing {fname} before the timeout. Check the device before retrying."
                        )))
                }
            }
        };
        // A rejected import can still have consumed some or all of the HTTP body.
        batch_bytes_done = batch_bytes_done.saturating_add(batch_ctx.streamed.load(Ordering::Relaxed));
        let stopping = st.mobile_transfer_cancel.load(Ordering::SeqCst);
        if stopping && result.is_err() && !batch_ctx.body_complete.load(Ordering::Acquire) {
            cancelled = true;
            break;
        }
        batch.record(&fname, result.map(|_| ()));
        if stopping && attempted < total {
            cancelled = true;
            break;
        }
    }

    let outcome = if cancelled {
        Err(anyhow!("Dictionary transfer cancelled. {} confirmed, {} failed. {}",
            batch.sent, batch.failures.len(), batch.failures.join("; ")))
    } else {
        batch.finish()
    };
    let pct = if cancelled {
        compute_batch_metrics(batch_bytes_done, batch_total_bytes, 0.0).0.min(99.9)
    } else {
        100.0
    };
    remember_mobile_device(&st.db(), &norm_base);
    crate::backup::mark_dirty();
    app.progress(MobileTransferProgress {
        file_name: String::new(),
        series_name: "Yomitan Dictionaries".into(),
        file_index: attempted,
        total_files: total,
        bytes_sent: batch_bytes_done,
        total_bytes: batch_total_bytes,
        pct,
        batch_bytes_sent: batch_bytes_done,
        batch_total_bytes,
        batch_pct: pct,
        mbps: 0.0,
        eta_secs: (!cancelled).then_some(0),
        ep_key: None,
        device_name,
        kind: "dictionaries".into(),
        stage: if cancelled { "cancelled" } else if outcome.is_ok() { "done" } else { "error" }.into(),
        message: Some(match &outcome {
            Ok(sent) => format!("Synced {sent} dictionary archive(s)"),
            Err(error) => error.to_string(),
        }),
    });
    outcome
}

fn export_words(conn: &Connection) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT w.expression, w.reading, w.glossary_json, COALESCE(c.created_at, w.last_seen_at),
                COALESCE(c.sentence, ''), COALESCE(c.position_sec, 0.0)
         FROM immersion_words w LEFT JOIN immersion_contexts c ON c.word_id = w.id
         ORDER BY w.last_seen_at DESC, w.id, c.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, f64>(5)?,
        ))
    })?;
    for row in rows {
        let (expr, reading, gloss_json, seen_sec, sent, position) = row?;
        let gloss_summary = serde_json::from_str::<Vec<String>>(&gloss_json)
            .ok()
            .map(|v| v.join("; "))
            .unwrap_or_default();
        out.push(json!({
            "expression": expr,
            "reading": reading,
            "glossarySummary": gloss_summary,
            "sentence": sent,
            "timestampMs": (position * 1000.0).round() as i64,
            "createdAt": seen_sec * 1000,
        }));
    }
    Ok(out)
}

fn merge_mobile_progress(
    db: &mut Connection,
    items: &[Value],
    threshold: f64,
) -> Result<(usize, HashMap<i64, i64>)> {
    // Legacy phones may report a regular number for an OVA in a TV folder.
    static SPECIAL: OnceLock<regex::Regex> = OnceLock::new();
    let special = SPECIAL.get_or_init(|| regex::Regex::new(concat!(
        r"(?i)(?:^|[\s._\-\[(])(?:(?:ova|oad|sp|special)[\s._-]*\d{1,3}(?:v\d+)?(?:$|[\s._\-\[\]()])|s00?e\d)",
        r"|\[(?:ova|oad|special)\]|\((?:ova|oad|special|sp)\)|.+\[sp\]"
    )).unwrap());
    let mut newly_completed: HashMap<i64, i64> = HashMap::new();
    let mut changes = 0;
    let conn = db.transaction()?;
    for it in items {
        if it.get("isSpecial").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(aid) = it
            .get("anilistId")
            .and_then(|v| v.as_i64())
            .filter(|&id| id > 0)
        else {
            continue;
        };
        if it.get("videoName").and_then(Value::as_str).is_some_and(|name| special.is_match(name)) {
            let standalone: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM media WHERE anilist_id = ?1 AND format IN ('OVA','SPECIAL'))",
                [aid], |r| r.get(0),
            )?;
            if !standalone {
                continue;
            }
        }
        let Some(ep_num) = it
            .get("episodeNumber")
            .and_then(|v| v.as_f64())
            .filter(|&e| e > 0.0 && e < 100_000.0)
        else {
            continue;
        };
        let pos_ms = it.get("positionMs").and_then(|v| v.as_i64()).unwrap_or(0);
        let dur_ms = it.get("durationMs").and_then(|v| v.as_i64()).unwrap_or(0);
        let explicit_completed = it.get("completed").and_then(Value::as_bool).unwrap_or(false);
        let completed = explicit_completed
            || (dur_ms > 0 && (pos_ms as f64 / dur_ms as f64) >= threshold);
        // Protocol v2 sends milliseconds. Legacy Desktop DB seconds are
        // converted at the SQL boundary, never by rounding incoming values.
        let updated_ms = it.get("updatedAt").and_then(Value::as_i64).unwrap_or(0);
        if updated_ms <= 0 || pos_ms < 0 || dur_ms < 0 {
            continue;
        }

        let ep_key = ep_num.to_string();
        let local_upd: i64 = conn
            .query_row(
                "SELECT MAX(t) FROM (
                    SELECT COALESCE(updated_at_ms, updated_at * 1000) t FROM watch_progress
                    WHERE anilist_id = ?1 AND ep_key = ?2
                    UNION ALL SELECT COALESCE(watched_at_ms, watched_at * 1000) FROM watch_state
                    WHERE anilist_id = ?1 AND ep_key = ?2 UNION ALL SELECT 0)",
                params![aid, ep_key],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);

        if completed {
            if updated_ms >= local_upd {
                let changed = conn.execute(
                    "INSERT INTO watch_state (anilist_id, ep_key, watched_at, watched_at_ms)
                     VALUES (?1, ?2, ?3 / 1000, ?3)
                     ON CONFLICT(anilist_id, ep_key) DO UPDATE SET
                        watched_at = excluded.watched_at,
                        watched_at_ms = excluded.watched_at_ms
                     WHERE excluded.watched_at_ms > COALESCE(watch_state.watched_at_ms, watch_state.watched_at * 1000)",
                    params![aid, ep_key, updated_ms],
                )?;
                let cleared = conn.execute(
                    "DELETE FROM watch_progress WHERE anilist_id = ?1 AND ep_key = ?2",
                    params![aid, ep_key],
                )?;
                if changed > 0 || cleared > 0 {
                    if ep_num.fract() == 0.0 {
                        let ep_int = ep_num as i64;
                        newly_completed
                            .entry(aid)
                            .and_modify(|cur| *cur = (*cur).max(ep_int))
                            .or_insert(ep_int);
                    }
                    changes += 1;
                }
            }
        } else if updated_ms > local_upd && pos_ms > 0 {
            let pos_s = (pos_ms as f64) / 1000.0;
            let dur_s = (dur_ms as f64) / 1000.0;
            conn.execute(
                "INSERT INTO watch_progress (anilist_id, ep_key, position, duration, updated_at, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5 / 1000, ?5)
                 ON CONFLICT(anilist_id, ep_key) DO UPDATE SET
                    position = excluded.position,
                    duration = excluded.duration,
                    updated_at = excluded.updated_at, updated_at_ms = excluded.updated_at_ms",
                params![aid, ep_key, pos_s, dur_s, updated_ms],
            )?;
            changes += 1;
        }
    }
    conn.commit()?;
    Ok((changes, newly_completed))
}

async fn sync_request(request: reqwest::RequestBuilder, action: &str) -> Result<Value> {
    sync_request_with_timeout(request, action, Duration::from_secs(6)).await
}

// Mobile can spend 8 seconds connecting and another 10 validating the account.
const ANILIST_HANDOFF_TIMEOUT: Duration = Duration::from_secs(25);

async fn sync_request_with_timeout(request: reqwest::RequestBuilder, action: &str, timeout: Duration) -> Result<Value> {
    let response = request
        .timeout(timeout)
        .send()
        .await
        .with_context(|| {
            format!("Could not {action}. Check the mobile connection and retry sync.")
        })?;
    if !response.status().is_success() {
        bail!(
            "Could not {action} (HTTP {}). Retry sync.",
            response.status()
        );
    }
    response
        .json()
        .await
        .with_context(|| format!("Invalid mobile response while trying to {action}."))
}

fn record_handoff(report: &mut MobileSyncStateReport, result: Result<Value>) {
    match confirm_anilist_handoff(result) {
        Ok(()) => report.linked_anilist = true,
        Err(error) => report.anilist_warning = Some(error.to_string()),
    }
}

fn confirm_anilist_handoff(response: Result<Value>) -> Result<()> {
    // The mobile error body may include account data. Never echo it into sync errors.
    if response?.get("ok").and_then(Value::as_bool) != Some(true) {
        bail!("Mobile did not confirm linking AniList. Retry sync.");
    }
    Ok(())
}

fn sync_count(body: &Value, key: &str) -> Result<usize> {
    body.get(key)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .ok_or_else(|| anyhow!("Mobile did not confirm the sync result ({key})."))
}

/// Two-way Protocol v2 sync with Kyomi Mobile (iOS & Android):
/// 1. Pulls newer episode watch progress from Mobile into Desktop (`watch_progress` + `watch_state` + AniList scrobble queue!)
/// 2. Pushes Desktop watch progress to Mobile (`/api/sync/progress`)
/// 3. Syncs bookmarked immersion vocabulary both ways (`/api/sync/words`)
/// 4. Optionally hands over Desktop's AniList session token if Mobile isn't connected yet (`/api/sync/anilist-auth`)
pub async fn sync_mobile_state(
    app: &impl TransferEvents,
    st: &Arc<AppState>,
    base_url: &str,
) -> Result<MobileSyncStateReport> {
    let norm_base =
        normalize_mobile_url(base_url).ok_or_else(|| anyhow!("Invalid Kyomi Mobile address"))?;
    let status = probe_kyomi_mobile(&norm_base)
        .await
        .ok_or_else(|| anyhow!("Could not reach Kyomi Mobile at {norm_base}"))?;

    remember_mobile_device(&st.db(), &norm_base);
    crate::backup::mark_dirty();

    let mut report = MobileSyncStateReport {
        protocol_version: status.protocol_version,
        ..Default::default()
    };

    if status.protocol_version < 2 {
        return Ok(report);
    }

    let client = lan_upload_client();
    let playback = crate::player::prefs(&st.db());
    let mut step_errors: Vec<String> = Vec::new();

    // 1. Pull watch progress from Mobile (`GET /api/sync/progress`)
    match sync_request(
        client.get(format!("{norm_base}/api/sync/progress")),
        "read watch progress",
    )
    .await
    {
        Ok(body) => match body
            .get("items")
            .unwrap_or(&body)
            .as_array()
            .context("Invalid watch progress from Kyomi Mobile.")
            .and_then(|items| {
                merge_mobile_progress(&mut st.db(), items, playback.threshold).context(
                    "Could not save watch progress. No changes from this batch were applied.",
                )
            }) {
            Ok((changes, newly_completed)) => {
                report.pulled_progress = changes;
                if changes > 0 {
                    crate::backup::mark_dirty();
                    app.library_changed();
                    for (aid, max_ep) in newly_completed {
                        app.watched(st, aid, max_ep);
                    }
                }
            }
            Err(e) => step_errors.push(e.to_string()),
        },
        Err(e) => step_errors.push(e.to_string()),
    }

    // 2. Push Desktop watch progress for series present on Mobile (`POST /api/sync/progress`)
    let remote_aids: HashSet<i64> = status
        .series
        .iter()
        .filter_map(|s| s.anilist_id.filter(|&id| id > 0))
        .collect();
    let push_build: Result<Vec<Value>> = (|| {
        let mut push_items = Vec::new();
        let conn = st.db_read();
        for &aid in &remote_aids {
            let series_name: String = conn
                .query_row(
                    "SELECT COALESCE(title_english, title_romaji, title_native, '') FROM media WHERE anilist_id = ?1",
                    [aid],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or_default();
            let clean_s = crate::qbit::sanitize_save_folder_name(&series_name);

            let mut stmt = conn.prepare(
                "SELECT COALESCE(wp.ep_key, ws.ep_key) AS ek,
                        COALESCE(wp.position, 0.0),
                        COALESCE(wp.duration, 0.0),
                        MAX(COALESCE(wp.updated_at_ms, wp.updated_at * 1000, 0), COALESCE(ws.watched_at_ms, ws.watched_at * 1000)),
                        wp.ep_key IS NULL OR COALESCE(ws.watched_at_ms, ws.watched_at * 1000)
                            >= COALESCE(wp.updated_at_ms, wp.updated_at * 1000)
                 FROM watch_state ws
                 LEFT JOIN watch_progress wp ON wp.anilist_id = ws.anilist_id AND wp.ep_key = ws.ep_key
                 WHERE ws.anilist_id = ?1
                 UNION
                 SELECT wp.ep_key, wp.position, wp.duration,
                        MAX(COALESCE(wp.updated_at_ms, wp.updated_at * 1000), COALESCE(ws.watched_at_ms, ws.watched_at * 1000, 0)),
                        COALESCE(ws.watched_at_ms, ws.watched_at * 1000, 0)
                            >= COALESCE(wp.updated_at_ms, wp.updated_at * 1000)
                 FROM watch_progress wp
                 LEFT JOIN watch_state ws ON ws.anilist_id = wp.anilist_id AND ws.ep_key = wp.ep_key
                 WHERE wp.anilist_id = ?1",
            )?;
            let rows = stmt.query_map([aid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            })?;
            for row in rows {
                let (ek, pos_s, dur_s, upd_ms, is_done) = row?;
                let Ok(ep_num) = ek.trim().parse::<f64>() else {
                    continue;
                };
                if !(ep_num > 0.0 && ep_num < 100_000.0) {
                    continue;
                }
                let (p_ms, d_ms) = if is_done && dur_s <= 0.0 {
                    (1440_000i64, 1440_000i64)
                } else if is_done {
                    let d = (dur_s * 1000.0).round() as i64;
                    (d, d)
                } else {
                    (
                        (pos_s * 1000.0).round() as i64,
                        (dur_s * 1000.0).round() as i64,
                    )
                };
                push_items.push(json!({
                    "seriesName": clean_s,
                    "anilistId": aid,
                    "episodeNumber": if ep_num.fract() == 0.0 { json!(ep_num as i64) } else { json!(ep_num) },
                    "completed": is_done,
                    "positionMs": p_ms,
                    "durationMs": d_ms,
                    "updatedAt": upd_ms,
                }));
            }
        }
        Ok(push_items)
    })();

    match push_build {
        Ok(push_items) => {
            // Send preferences even if Mobile has no episodes yet.
            match sync_request(
                client
                    .post(format!("{norm_base}/api/sync/progress"))
                    .json(&json!({
                        "items": push_items,
                        "playback": {
                            "thresholdPercent": (playback.threshold * 100.0).round() as u32,
                            "resume": playback.resume
                        }
                    })),
                "send watch progress",
            )
            .await
            .and_then(|response| sync_count(&response, "updated"))
            {
                Ok(n) => report.pushed_progress = n,
                Err(e) => step_errors.push(e.to_string()),
            }
        }
        Err(e) => step_errors.push(e.to_string()),
    }

    // 3. Two-way Saved Words sync (`/api/sync/words`)
    match sync_request(
        client.get(format!("{norm_base}/api/sync/words?since=0")),
        "read saved words",
    )
    .await
    {
        Ok(body) => match body
            .get("words")
            .and_then(Value::as_array)
            .context("Invalid saved words from Kyomi Mobile.")
            .and_then(|words| -> Result<usize> {
                let mut pulled = 0usize;
                let mut db_guard = st.db();
                let conn = db_guard.transaction()?;
                for w in words {
                    let expr = w
                        .get("expression")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let reading = w
                        .get("reading")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let gloss = w
                        .get("glossarySummary")
                        .or_else(|| w.get("glossary_summary"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let sentence = w
                        .get("sentence")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if expr.is_empty() {
                        continue;
                    }
                    let ts_sec = w
                        .get("createdAt")
                        .or_else(|| w.get("created_at"))
                        .and_then(|v| v.as_i64())
                        .map(|ms| if ms > 20_000_000_000 { ms / 1000 } else { ms })
                        .unwrap_or_else(db::now);
                    let gloss_json =
                        serde_json::to_string(&vec![gloss]).unwrap_or_else(|_| "[]".into());
                    let ins = conn.execute(
                        "INSERT OR IGNORE INTO immersion_words (expression, reading, glossary_json, first_seen_at, last_seen_at)
                         VALUES (?1, ?2, ?3, ?4, ?4)",
                        params![expr, reading, gloss_json, ts_sec],
                    )?;
                    if ins > 0 {
                        pulled += 1;
                    }
                    if !sentence.is_empty() {
                        let wid = conn.query_row(
                            "SELECT id FROM immersion_words WHERE expression = ?1 AND reading = ?2",
                            params![expr, reading],
                            |r| r.get::<_, i64>(0),
                        )?;
                        let position = w
                            .get("timestampMs")
                            .and_then(Value::as_u64)
                            .map(|ms| ms as f64 / 1000.0);
                        let inserted = conn.execute(
                            "INSERT INTO immersion_contexts (word_id, sentence, matched_surface, created_at, position_sec)
                             VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(word_id, sentence) DO NOTHING",
                            params![wid, sentence, expr, ts_sec, position],
                        )?;
                        if inserted > 0 && ins == 0 {
                            pulled += 1;
                        }
                    }
                }
                conn.commit()?;
                Ok(pulled)
            }) {
            Ok(pulled) => {
                report.pulled_words = pulled;
                if pulled > 0 {
                    crate::backup::mark_dirty();
                }
            }
            Err(e) => step_errors.push(e.to_string()),
        },
        Err(e) => step_errors.push(e.to_string()),
    }

    let exported_words = export_words(&st.db_read());
    match exported_words {
        Ok(desktop_words) => {
            for batch in desktop_words.chunks(200) {
                match sync_request(
                    client
                        .post(format!("{norm_base}/api/sync/words"))
                        .json(&json!({ "words": batch })),
                    "send saved words",
                )
                .await
                .and_then(|response| sync_count(&response, "inserted"))
                {
                    Ok(n) => report.pushed_words += n,
                    Err(e) => {
                        step_errors.push(e.to_string());
                        break;
                    }
                }
            }
        }
        Err(e) => step_errors.push(e.to_string()),
    }

    // 4. Optional 1-click AniList token handoff if Desktop is logged in and Mobile isn't yet
    if !status.anilist_connected {
        let desktop_token = db::get_setting(&st.db_read(), "anilist.token");
        match desktop_token {
            Ok(Some(tok)) if !tok.trim().is_empty() => {
                let response = sync_request_with_timeout(
                    client
                        .post(format!("{norm_base}/api/sync/anilist-auth"))
                        .json(&json!({ "token": tok })),
                    "link AniList on mobile",
                    ANILIST_HANDOFF_TIMEOUT,
                )
                .await;
                record_handoff(&mut report, response);
            }
            Ok(_) => {}
            Err(_) => report.anilist_warning = Some("Could not read the desktop AniList session.".into()),
        }
    }

    if !step_errors.is_empty() {
        // Transport failures before connecting still return Err. Once steps
        // have run, retain successful counts and any separate link warning.
        report.sync_error = Some(step_errors.join(" "));
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_anilist_preserves_progress_and_word_counts() {
        assert!(ANILIST_HANDOFF_TIMEOUT > Duration::from_secs(18));
        let mut report = MobileSyncStateReport { pulled_progress: 2, pushed_words: 4, ..Default::default() };
        record_handoff(&mut report, Err(anyhow!("AniList offline")));
        let wire = serde_json::to_value(&report).unwrap();
        assert_eq!(wire["anilistWarning"], "AniList offline");
        assert_eq!(wire["pulledProgress"], 2);
        assert_eq!(wire["pushedWords"], 4);
        assert!(!report.linked_anilist);
    }

    #[test]
    fn anilist_handoff_requires_confirmation_and_reports_transport_errors() {
        confirm_anilist_handoff(Ok(json!({"ok": true}))).unwrap();
        for body in [json!({}), json!({"ok": false, "error": "private"})] {
            let message = confirm_anilist_handoff(Ok(body)).unwrap_err().to_string();
            assert!(message.contains("AniList"));
            assert!(!message.contains("private"));
        }
        let error = confirm_anilist_handoff(Err(anyhow!("HTTP 400"))).unwrap_err();
        assert_eq!(error.to_string(), "HTTP 400");
    }

    #[test]
    fn legacy_special_progress_never_completes_the_regular_episode() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&db).unwrap();
        for name in ["Show OVA 01.mkv", "Show SP01.mkv", "Show [OVA] - 01.mkv", "Show S00E01.mkv",
            "Show_S00E01.mkv", "Show_OVA_01_1080p.mkv", "Show [SP] - 01.mkv"] {
            let row = json!({"anilistId":7,"episodeNumber":1,"completed":true,"updatedAt":100,"videoName":name});
            assert_eq!(merge_mobile_progress(&mut db, &[row], 0.85).unwrap().0, 0);
        }
        let row = json!({"anilistId":7,"episodeNumber":1,"completed":true,"updatedAt":100,"videoName":"Special A - 01.mkv"});
        assert_eq!(merge_mobile_progress(&mut db, &[row], 0.85).unwrap().1.get(&7), Some(&1));
    }

    #[test]
    fn standalone_ova_and_regular_titles_with_special_words_are_syncable() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&db).unwrap();
        for (id, format, name) in [
            (1, "OVA", "Show OVA 01.mkv"),
            (2, "SPECIAL", "Show_SP_01.mkv"),
            (3, "TV", "Show - 01 (1 Hour Special).mkv"),
            (4, "TV", "Show - 01 [1080p SP].mkv"),
            (5, "TV", "[SP] Show - 01.mkv"),
        ] {
            db.execute("INSERT INTO media(anilist_id,format,fetched_at) VALUES(?,?,0)", params![id,format]).unwrap();
            let row = json!({"anilistId":id,"episodeNumber":1,"completed":true,"updatedAt":100,"videoName":name});
            assert_eq!(merge_mobile_progress(&mut db, &[row], 0.85).unwrap().0, 1, "{name}");
        }
    }

    #[test]
    fn fractional_completion_is_local_and_idempotent() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&db).unwrap();
        let rows = [json!({"anilistId": 7, "episodeNumber": 12.5,
            "positionMs": 8500, "durationMs": 10000, "updatedAt": 100501})];
        let (changes, completed) = merge_mobile_progress(&mut db, &rows, 0.85).unwrap();
        assert_eq!(changes, 1);
        assert!(completed.is_empty());
        assert_eq!(merge_mobile_progress(&mut db, &rows, 0.85).unwrap().0, 0);
        let copy = crate::backup::snapshot(&db).unwrap();
        assert_eq!(copy.watched[0].ep_key, "12.5");
        assert_eq!(copy.watched[0].watched_at_ms, Some(100501));
        assert!(copy.progress.is_empty());
    }

    #[test]
    fn failed_progress_batch_rolls_back_and_stale_completion_is_ignored() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE watch_progress (
            anilist_id INTEGER, ep_key TEXT, position REAL CHECK(position < 100),
            duration REAL, updated_at INTEGER, updated_at_ms INTEGER, PRIMARY KEY(anilist_id, ep_key));
            CREATE TABLE watch_state (anilist_id INTEGER, ep_key TEXT, watched_at INTEGER, watched_at_ms INTEGER,
                PRIMARY KEY(anilist_id, ep_key));",
        )
        .unwrap();
        let good = json!({"anilistId": 1, "episodeNumber": 1, "positionMs": 5000, "updatedAt": 20});
        let bad =
            json!({"anilistId": 1, "episodeNumber": 2, "positionMs": 101000, "updatedAt": 21});
        assert!(merge_mobile_progress(&mut db, &[good.clone(), bad], 0.85).is_err());
        let stale = json!({"anilistId": 1, "episodeNumber": 1, "completed": true, "updatedAt": 10});
        let (changes, completed) = merge_mobile_progress(&mut db, &[good, stale], 0.85).unwrap();
        assert_eq!(changes, 1);
        assert!(completed.is_empty());
        let update = |ms, pos| json!({"anilistId": 1, "episodeNumber": 12.5,
            "positionMs": pos, "durationMs": 10000, "updatedAt": ms});
        let (changes, completions) = merge_mobile_progress(&mut db, &[
            update(1700000000001_i64, 4000), update(1700000000005, 8600),
            update(1700000000002, 2000),
        ], 0.85).unwrap();
        assert_eq!(changes, 2);
        assert!(completions.is_empty());
        let key: String = db.query_row("SELECT ep_key FROM watch_state", [], |r| r.get(0)).unwrap();
        assert_eq!(key, "12.5");
        let prog_cnt: i64 = db.query_row("SELECT COUNT(*) FROM watch_progress WHERE ep_key = '12.5'", [], |r| r.get(0)).unwrap();
        assert_eq!(prog_cnt, 0);
    }

    #[test]
    fn mobile_rewatch_and_explicit_completed_update_watch_state_and_scrobble() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&db).unwrap();
        // Previously watched on Desktop at t=1000ms with an in-progress rewatch row at t=1500ms
        db.execute(
            "INSERT INTO watch_state (anilist_id, ep_key, watched_at, watched_at_ms) VALUES (42, '5', 1, 1000)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO watch_progress (anilist_id, ep_key, position, duration, updated_at, updated_at_ms) VALUES (42, '5', 40.0, 100.0, 1, 1500)",
            [],
        )
        .unwrap();

        let rows = [
            // Finished rewatch on Mobile at t=2000ms
            json!({"anilistId": 42, "episodeNumber": 5, "positionMs": 9000, "durationMs": 10000, "completed": true, "updatedAt": 2000}),
            // Explicit mark-watched with position=0 and dur>0
            json!({"anilistId": 99, "episodeNumber": 3, "positionMs": 0, "durationMs": 1440000, "completed": true, "updatedAt": 3000}),
        ];
        let (changes, completed) = merge_mobile_progress(&mut db, &rows, 0.85).unwrap();
        assert_eq!(changes, 2);
        assert_eq!(completed.get(&42), Some(&5));
        assert_eq!(completed.get(&99), Some(&3));

        let watched_ms: i64 = db
            .query_row(
                "SELECT watched_at_ms FROM watch_state WHERE anilist_id = 42 AND ep_key = '5'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(watched_ms, 2000);
        let leftover_prog: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM watch_progress WHERE anilist_id = 42 AND ep_key = '5'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leftover_prog, 0);
        let explicit_watched: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM watch_state WHERE anilist_id = 99 AND ep_key = '3')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(explicit_watched);
    }

    #[test]
    fn vocabulary_export_includes_older_words_and_every_context() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE immersion_words(id INTEGER PRIMARY KEY, expression TEXT,
            reading TEXT, glossary_json TEXT, last_seen_at INTEGER);
            CREATE TABLE immersion_contexts(id INTEGER PRIMARY KEY, word_id INTEGER, sentence TEXT,
            position_sec REAL, created_at INTEGER);
            WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<401)
            INSERT INTO immersion_words SELECT i, 'word'||i, '', '[]', i FROM n;
            INSERT INTO immersion_contexts VALUES(1, 1, 'first', 1.25, 1), (2, 1, 'second', 2.5, 2);").unwrap();
        let words = export_words(&conn).unwrap();
        assert_eq!(words.len(), 402);
        assert_eq!(words[400]["sentence"], "first");
        assert_eq!(words[401]["timestampMs"], 2500);
    }

    #[test]
    fn sync_requires_an_explicit_count() {
        assert_eq!(sync_count(&json!({"updated": 0}), "updated").unwrap(), 0);
        assert!(sync_count(&json!({"ok": true}), "updated").is_err());
        assert!(sync_count(&json!({"inserted": -1}), "inserted").is_err());
    }

    #[test]
    fn normalizes_mobile_lan_urls() {
        assert_eq!(
            normalize_mobile_url("192.168.1.44").as_deref(),
            Some("http://192.168.1.44:8080")
        );
        assert_eq!(
            normalize_mobile_url("192.168.1.44:8088/").as_deref(),
            Some("http://192.168.1.44:8088")
        );
        assert_eq!(
            normalize_mobile_url("http://10.0.0.12:8080/").as_deref(),
            Some("http://10.0.0.12:8080")
        );
    }

    #[test]
    fn computes_batch_transfer_metrics_and_eta() {
        let total = 200 * 1024 * 1024; // 200 MB
        let sent = 50 * 1024 * 1024; // 50 MB in 2.0s => 25 MB/s, 6s left
        let (pct, mbps, eta) = compute_batch_metrics(sent, total, 2.0);
        assert!((pct - 25.0).abs() < 0.01);
        assert!((mbps - 25.0).abs() < 0.01);
        assert_eq!(eta, Some(6));

        let (done_pct, _, done_eta) = compute_batch_metrics(total, total, 8.0);
        assert_eq!(done_pct, 100.0);
        assert_eq!(done_eta, Some(0));
    }
}
