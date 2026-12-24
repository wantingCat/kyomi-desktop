//! GitHub-safe native XML RSS & Torznab indexer client, SeaDex (`releases.moe`) "Best Release"
//! badge enricher, smart release scorer, and 20-minute airing RSS auto-downloader.
//!
//! Zero built-in tracker URLs or piracy site names appear anywhere in code, defaults, or tests.

use crate::db::{self, now, RssSubscriptionRow};
use crate::parser;
use crate::qbit::{self, AddDownloadReq};
use crate::service::AppState;
use anyhow::{bail, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawFeedItem {
    pub title: String,
    pub link: Option<String>,
    pub enclosure_url: Option<String>,
    pub magnet_uri: Option<String>,
    pub info_hash: Option<String>,
    pub size: i64,
    pub seeders: i64,
    pub leechers: i64,
    pub pub_date: Option<String>,
    pub indexer_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseCandidate {
    pub title: String,
    pub indexer_name: String,
    pub download_url: String,
    pub magnet_uri: Option<String>,
    pub info_hash: Option<String>,
    pub size: i64,
    pub seeders: i64,
    pub leechers: i64,
    pub pub_date: Option<String>,
    pub group: Option<String>,
    pub resolution: Option<String>,
    pub codec: Option<String>,
    pub is_batch: bool,
    pub is_dual_audio: bool,
    pub is_dub_only: bool,
    pub episode: Option<i64>,
    pub version: u32,
    pub is_seadex_best: bool,
    pub is_seadex_alt: bool,
    pub score: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SeaDexEntry {
    pub best_hashes: HashSet<String>,
    pub alt_hashes: HashSet<String>,
    pub best_groups: HashSet<String>,
}

/// Extract lowercase 40-char hex (or 32-char base32) `btih` infoHash from a `magnet:?` URI.
pub fn extract_btih_from_magnet(uri: &str) -> Option<String> {
    let lower = uri.trim();
    if !lower.to_ascii_lowercase().starts_with("magnet:?") {
        return None;
    }
    let query = &lower[8..];
    for part in query.split('&') {
        if let Some((k, v)) = part.split_once('=') {
            if k.eq_ignore_ascii_case("xt") || k.to_ascii_lowercase().starts_with("xt.") {
                let decoded = percent_encoding::percent_decode_str(v).decode_utf8_lossy();
                if let Some(rest) = decoded.to_ascii_lowercase().strip_prefix("urn:btih:") {
                    let hash = rest.trim();
                    if hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                        return Some(hash.to_string());
                    }
                    if hash.len() == 32 && hash.chars().all(|c| c.is_ascii_alphanumeric()) {
                        return Some(hash.to_string());
                    }
                }
            }
        }
    }
    None
}

fn parse_human_size_bytes(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(exact) = trimmed.parse::<i64>() {
        return Some(exact);
    }
    let mut num_part = String::new();
    let mut unit_part = String::new();
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            if unit_part.is_empty() {
                num_part.push(ch);
            }
        } else if !ch.is_whitespace() {
            unit_part.push(ch);
        }
    }
    let val: f64 = num_part.parse().ok()?;
    let mult: f64 = match unit_part.to_ascii_lowercase().as_str() {
        "b" | "bytes" => 1.0,
        "kb" | "kib" => 1024.0,
        "mb" | "mib" => 1024.0 * 1024.0,
        "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((val * mult) as i64)
}

/// Parse standard RSS 2.0 or Torznab XML feeds in pure Rust (`quick-xml`) with zero JS sandbox.
pub fn parse_rss_or_torznab_xml(xml: &str, indexer_name: &str) -> Result<Vec<RawFeedItem>> {
    let mut reader = Reader::from_str(xml);

    let mut items = Vec::new();
    let mut in_item = false;
    let mut current_tag = String::new();
    let mut tag_buf = String::new();

    let mut title = String::new();
    let mut link: Option<String> = None;
    let mut enclosure_url: Option<String> = None;
    let mut magnet_uri: Option<String> = None;
    let mut info_hash: Option<String> = None;
    let mut size: i64 = 0;
    let mut seeders: i64 = 0;
    let mut leechers: i64 = 0;
    let mut peers: Option<i64> = None;
    let mut pub_date: Option<String> = None;

    let reset_item = |title: &mut String,
                      link: &mut Option<String>,
                      enclosure_url: &mut Option<String>,
                      magnet_uri: &mut Option<String>,
                      info_hash: &mut Option<String>,
                      size: &mut i64,
                      seeders: &mut i64,
                      leechers: &mut i64,
                      peers: &mut Option<i64>,
                      pub_date: &mut Option<String>| {
        title.clear();
        *link = None;
        *enclosure_url = None;
        *magnet_uri = None;
        *info_hash = None;
        *size = 0;
        *seeders = 0;
        *leechers = 0;
        *peers = None;
        *pub_date = None;
    };

    let handle_attr_tag = |e: &quick_xml::events::BytesStart<'_>,
                           enclosure_url: &mut Option<String>,
                           magnet_uri: &mut Option<String>,
                           info_hash: &mut Option<String>,
                           size: &mut i64,
                           seeders: &mut i64,
                           leechers: &mut i64,
                           peers: &mut Option<i64>| {
        let qname = e.name().as_ref().to_ascii_lowercase();
        let local = qname.rsplit(':').next().unwrap_or(&qname);
        if local == "enclosure" {
            for attr in e.attributes().flatten() {
                let k = attr.key.as_ref().to_ascii_lowercase();
                let v = quick_xml::escape::unescape(&attr.value)
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| attr.value.to_string());
                if k == "url" && !v.is_empty() {
                    if v.starts_with("magnet:?") {
                        *magnet_uri = Some(v);
                    } else {
                        *enclosure_url = Some(v);
                    }
                } else if k == "length" {
                    if let Ok(len) = v.parse::<i64>() {
                        if len > 0 {
                            *size = len;
                        }
                    }
                }
            }
        } else if local == "attr" {
            // Torznab / Newznab `<torznab:attr name="seeders" value="42" />`
            let mut attr_name = String::new();
            let mut attr_val = String::new();
            for attr in e.attributes().flatten() {
                let k = attr.key.as_ref().to_ascii_lowercase();
                let v = quick_xml::escape::unescape(&attr.value)
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| attr.value.to_string());
                if k == "name" {
                    attr_name = v.to_ascii_lowercase();
                } else if k == "value" {
                    attr_val = v;
                }
            }
            match attr_name.as_str() {
                "seeders" => {
                    if let Ok(n) = attr_val.parse::<i64>() {
                        *seeders = n;
                    }
                }
                "leechers" => {
                    if let Ok(n) = attr_val.parse::<i64>() {
                        *leechers = n;
                    }
                }
                "peers" => {
                    if let Ok(n) = attr_val.parse::<i64>() {
                        *peers = Some(n);
                    }
                }
                "size" => {
                    if let Some(sz) = parse_human_size_bytes(&attr_val) {
                        if sz > 0 {
                            *size = sz;
                        }
                    }
                }
                "infohash" => {
                    let h = attr_val.trim().to_ascii_lowercase();
                    if !h.is_empty() {
                        *info_hash = Some(h);
                    }
                }
                "magneturl" => {
                    if attr_val.trim().starts_with("magnet:?") {
                        *magnet_uri = Some(attr_val.trim().to_string());
                    }
                }
                _ => {}
            }
        }
    };

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_ascii_lowercase();
                let local = name.rsplit(':').next().unwrap_or(&name);
                if local == "item" {
                    in_item = true;
                    current_tag.clear();
                    tag_buf.clear();
                    reset_item(
                        &mut title,
                        &mut link,
                        &mut enclosure_url,
                        &mut magnet_uri,
                        &mut info_hash,
                        &mut size,
                        &mut seeders,
                        &mut leechers,
                        &mut peers,
                        &mut pub_date,
                    );
                } else if in_item {
                    handle_attr_tag(
                        &e,
                        &mut enclosure_url,
                        &mut magnet_uri,
                        &mut info_hash,
                        &mut size,
                        &mut seeders,
                        &mut leechers,
                        &mut peers,
                    );
                    current_tag = local.to_string();
                    tag_buf.clear();
                }
            }
            Ok(Event::Empty(e)) => {
                if in_item {
                    handle_attr_tag(
                        &e,
                        &mut enclosure_url,
                        &mut magnet_uri,
                        &mut info_hash,
                        &mut size,
                        &mut seeders,
                        &mut leechers,
                        &mut peers,
                    );
                }
            }
            Ok(Event::Text(t)) if in_item && !current_tag.is_empty() => {
                tag_buf.push_str(t.as_ref());
            }
            Ok(Event::GeneralRef(g)) if in_item && !current_tag.is_empty() => {
                let ent = g.as_ref();
                match ent {
                    "amp" => tag_buf.push('&'),
                    "lt" => tag_buf.push('<'),
                    "gt" => tag_buf.push('>'),
                    "quot" => tag_buf.push('"'),
                    "apos" => tag_buf.push('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        if let Ok(cp) = u32::from_str_radix(&ent[2..], 16) {
                            if let Some(ch) = char::from_u32(cp) {
                                tag_buf.push(ch);
                            }
                        }
                    }
                    _ if ent.starts_with('#') => {
                        if let Ok(cp) = ent[1..].parse::<u32>() {
                            if let Some(ch) = char::from_u32(cp) {
                                tag_buf.push(ch);
                            }
                        }
                    }
                    _ => {
                        tag_buf.push('&');
                        tag_buf.push_str(ent);
                        tag_buf.push(';');
                    }
                }
            }
            Ok(Event::CData(c)) if in_item && !current_tag.is_empty() => {
                tag_buf.push_str(c.as_ref());
            }
            Ok(Event::End(e)) => {
                let name = e.name().as_ref().to_ascii_lowercase();
                let local = name.rsplit(':').next().unwrap_or(&name);
                if local == "item" && in_item {
                    in_item = false;
                    if leechers == 0 {
                        if let Some(p) = peers {
                            leechers = (p - seeders).max(0);
                        }
                    }
                    if info_hash.is_none() {
                        if let Some(ref m) = magnet_uri {
                            info_hash = extract_btih_from_magnet(m);
                        }
                    }
                    if magnet_uri.is_none() {
                        if let Some(ref h) = info_hash {
                            if h.len() == 40 && h.chars().all(|c| c.is_ascii_hexdigit()) {
                                let dn = percent_encoding::utf8_percent_encode(
                                    &title,
                                    percent_encoding::NON_ALPHANUMERIC,
                                );
                                magnet_uri = Some(format!("magnet:?xt=urn:btih:{h}&dn={dn}"));
                            }
                        }
                    }
                    if !title.is_empty()
                        && (magnet_uri.is_some() || enclosure_url.is_some() || link.is_some())
                    {
                        items.push(RawFeedItem {
                            title: title.clone(),
                            link: link.clone(),
                            enclosure_url: enclosure_url.clone(),
                            magnet_uri: magnet_uri.clone(),
                            info_hash: info_hash.clone(),
                            size,
                            seeders,
                            leechers,
                            pub_date: pub_date.clone(),
                            indexer_name: indexer_name.to_string(),
                        });
                    }
                } else if in_item && !current_tag.is_empty() {
                    apply_item_text(
                        &current_tag,
                        tag_buf.trim(),
                        &mut title,
                        &mut link,
                        &mut magnet_uri,
                        &mut info_hash,
                        &mut size,
                        &mut seeders,
                        &mut leechers,
                        &mut pub_date,
                    );
                }
                current_tag.clear();
                tag_buf.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => bail!("Invalid RSS/Torznab XML: {e}"),
            _ => {}
        }
    }

    Ok(items)
}

#[allow(clippy::too_many_arguments)]
fn apply_item_text(
    tag: &str,
    val: &str,
    title: &mut String,
    link: &mut Option<String>,
    magnet_uri: &mut Option<String>,
    info_hash: &mut Option<String>,
    size: &mut i64,
    seeders: &mut i64,
    leechers: &mut i64,
    pub_date: &mut Option<String>,
) {
    if val.is_empty() {
        return;
    }
    match tag {
        "title" if title.is_empty() => *title = val.to_string(),
        "link" => {
            if val.starts_with("magnet:?") {
                *magnet_uri = Some(val.to_string());
            } else if val.starts_with("http://") || val.starts_with("https://") {
                *link = Some(val.to_string());
            }
        }
        "guid" => {
            if val.starts_with("magnet:?") && magnet_uri.is_none() {
                *magnet_uri = Some(val.to_string());
            } else if (val.starts_with("http://") || val.starts_with("https://")) && link.is_none() {
                *link = Some(val.to_string());
            }
        }
        "seeders" => {
            if let Ok(n) = val.parse::<i64>() {
                *seeders = n;
            }
        }
        "leechers" => {
            if let Ok(n) = val.parse::<i64>() {
                *leechers = n;
            }
        }
        "infohash" => {
            *info_hash = Some(val.to_ascii_lowercase());
        }
        "size" => {
            if let Some(sz) = parse_human_size_bytes(val) {
                if sz > 0 {
                    *size = sz;
                }
            }
        }
        "pubdate" => {
            *pub_date = Some(val.to_string());
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReleaseMeta {
    pub group: Option<String>,
    pub resolution: Option<String>,
    pub codec: Option<String>,
    pub is_batch: bool,
    pub is_dual_audio: bool,
    pub is_dub_only: bool,
    pub episode: Option<i64>,
    pub version: u32,
}

pub fn parse_release_metadata(title: &str) -> ReleaseMeta {
    let lower = title.to_ascii_lowercase();
    let parsed = parser::parse_filename(title);

    let group = title
        .trim_start()
        .strip_prefix('[')
        .and_then(|s| s.split_once(']'))
        .map(|(g, _)| g.trim().to_string())
        .filter(|g| !g.is_empty())
        .or_else(|| {
            // Trailing `-Group` convention in scene/P2P releases
            title
                .rsplit_once('-')
                .map(|(_, tail)| tail.split_whitespace().next().unwrap_or("").trim_end_matches(".mkv").to_string())
                .filter(|g| g.len() >= 2 && g.len() <= 20 && g.chars().all(|c| c.is_ascii_alphanumeric()))
        });

    let resolution = if lower.contains("2160p") || lower.contains("4k") {
        Some("2160p".to_string())
    } else if lower.contains("1080p") || lower.contains("1920x1080") {
        Some("1080p".to_string())
    } else if lower.contains("720p") || lower.contains("1280x720") {
        Some("720p".to_string())
    } else if lower.contains("480p") || lower.contains("540p") {
        Some("480p".to_string())
    } else {
        None
    };

    let codec = if lower.contains("av1") {
        Some("AV1".to_string())
    } else if lower.contains("hevc") || lower.contains("x265") || lower.contains("h265") || lower.contains("h.265") {
        Some("HEVC".to_string())
    } else if lower.contains("avc") || lower.contains("x264") || lower.contains("h264") || lower.contains("h.264") {
        Some("AVC".to_string())
    } else {
        None
    };

    let is_dual_audio = lower.contains("dual audio")
        || lower.contains("dual-audio")
        || lower.contains("multi-audio")
        || (lower.contains("jpn") && lower.contains("eng") && lower.contains("audio"));

    let is_dub_only = !is_dual_audio
        && (lower.contains("eng dub")
            || lower.contains("english dub")
            || lower.contains("[dub]")
            || lower.contains("(dub)")
            || lower.contains("dubbed"));

    static RE_BATCH: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)(\bbatch\b|\bcomplete\b|\bs\d{1,2}\b(?:\s*complete)?|\d{1,3}\s*[-~]\s*\d{1,3}|\bseason\s*\d+\b)").unwrap()
    });
    static RE_SINGLE_SXXEXX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\bs\d{1,2}e\d{1,3}\b").unwrap()
    });
    static RE_VER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)(?:\b|_|\d)v([2-5])\b").unwrap()
    });

    let has_sxxexx = RE_SINGLE_SXXEXX.is_match(title);
    let is_batch = !has_sxxexx && (RE_BATCH.is_match(title) && parsed.episode.is_none() || lower.contains("batch") || lower.contains("complete"));

    let version = RE_VER
        .captures(title)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(1);

    ReleaseMeta {
        group,
        resolution,
        codec,
        is_batch,
        is_dual_audio,
        is_dub_only,
        episode: if is_batch || parsed.episode_fraction { None } else { parsed.episode.map(|e| e as i64) },
        version,
    }
}

fn is_direct_torrent_http_url(u: &str) -> bool {
    let lower = u.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    let path_part = lower.split('?').next().unwrap_or(&lower);
    path_part.ends_with(".torrent")
        || path_part.contains("/download/")
        || path_part.contains("/dl/")
        || lower.contains("action=download")
        || lower.contains("t=get")
}

pub fn score_release(
    item: RawFeedItem,
    target_episode: Option<i64>,
    preferred_res: &str,
    exclude_dub: bool,
    seadex: Option<&SeaDexEntry>,
) -> Option<ReleaseCandidate> {
    let meta = parse_release_metadata(&item.title);
    if exclude_dub && meta.is_dub_only {
        return None;
    }

    let direct_torrent = item
        .enclosure_url
        .clone()
        .or_else(|| item.link.clone().filter(|u| is_direct_torrent_http_url(u)));
    let magnet_has_trackers = item
        .magnet_uri
        .as_deref()
        .map(|m| m.to_ascii_lowercase().contains("&tr="))
        .unwrap_or(false);

    // Prefer a direct `.torrent` / Torznab download endpoint (which carries full trackers & instant metadata)
    // whenever `magnet_uri` was synthesized from a bare `<infoHash>` without `&tr=` announce URLs.
    let download_url = if magnet_has_trackers {
        item.magnet_uri
            .clone()
            .or(direct_torrent)
            .or_else(|| item.link.clone())?
    } else {
        direct_torrent
            .or_else(|| item.magnet_uri.clone())
            .or_else(|| item.link.clone())?
    };

    let mut is_seadex_best = false;
    let mut is_seadex_alt = false;
    if let Some(sd) = seadex {
        if let Some(ref h) = item.info_hash {
            let hl = h.to_ascii_lowercase();
            if sd.best_hashes.contains(&hl) {
                is_seadex_best = true;
            } else if sd.alt_hashes.contains(&hl) {
                is_seadex_alt = true;
            }
        }
        if !is_seadex_best && !is_seadex_alt {
            if let Some(ref g) = meta.group {
                if sd.best_groups.contains(&g.to_ascii_lowercase()) && meta.is_batch {
                    is_seadex_alt = true;
                }
            }
        }
    }

    let mut score: i64 = 0;
    if is_seadex_best {
        score += 500;
    } else if is_seadex_alt {
        score += 220;
    }

    match target_episode {
        Some(ep) => {
            if meta.episode == Some(ep) {
                score += 250;
            } else if meta.is_batch {
                score += 80;
            } else if meta.episode.is_some() {
                score -= 300;
            }
        }
        None => {
            if meta.is_batch {
                score += 200;
            }
        }
    }

    if let Some(ref res) = meta.resolution {
        if res.eq_ignore_ascii_case(preferred_res) {
            score += 120;
        } else if res == "1080p" {
            score += 90;
        } else if res == "2160p" {
            score += 60;
        } else if res == "720p" {
            score += 35;
        }
    }

    if meta.is_dual_audio {
        score += 45;
    }
    if meta.is_dub_only {
        score -= 250;
    }
    if meta.codec.as_deref() == Some("HEVC") {
        score += 25;
    }
    if meta.version > 1 {
        score += 15;
    }

    // Seeders log bonus (capped so fake seeders never drown exact metadata matches)
    let seed_bonus = (item.seeders.clamp(0, 500) as f64).sqrt() as i64 * 6;
    score += seed_bonus;
    if item.seeders == 0 {
        score -= 120;
    }

    Some(ReleaseCandidate {
        title: item.title,
        indexer_name: item.indexer_name,
        download_url,
        magnet_uri: item.magnet_uri,
        info_hash: item.info_hash,
        size: item.size,
        seeders: item.seeders,
        leechers: item.leechers,
        pub_date: item.pub_date,
        group: meta.group,
        resolution: meta.resolution,
        codec: meta.codec,
        is_batch: meta.is_batch,
        is_dual_audio: meta.is_dual_audio,
        is_dub_only: meta.is_dub_only,
        episode: meta.episode,
        version: meta.version,
        is_seadex_best,
        is_seadex_alt,
        score,
    })
}

/// Optional SeaDex (`releases.moe`) lookup cached 24h in SQLite.
pub async fn fetch_seadex_entry(st: &AppState, anilist_id: i64) -> Option<SeaDexEntry> {
    if anilist_id <= 0 {
        return None;
    }
    let enabled = {
        let conn = st.db_read();
        db::get_setting(&conn, "pref.seadex_badges")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true)
    };
    if !enabled {
        return None;
    }

    let cached: Option<SeaDexEntry> = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT payload, fetched_at FROM seadex_cache WHERE anilist_id = ?1",
            [anilist_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .ok()
        .flatten()
        .filter(|(_, ts)| now() - *ts < 86_400)
        .and_then(|(p, _)| serde_json::from_str(&p).ok())
    };
    if let Some(c) = cached {
        return Some(c);
    }

    let url = format!(
        "https://releases.moe/api/collections/entries/records?filter=(alID={anilist_id})&expand=trs"
    );
    let resp = st
        .providers
        .http
        .get(&url)
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let mut out = SeaDexEntry::default();

    if let Some(items) = json.get("items").and_then(|i| i.as_array()) {
        for item in items {
            if let Some(trs) = item.pointer("/expand/trs").and_then(|t| t.as_array()) {
                for tr in trs {
                    let is_best = tr.get("isBest").and_then(|b| b.as_bool()).unwrap_or(false);
                    let hash = tr
                        .get("infoHash")
                        .and_then(|h| h.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    let group = tr
                        .get("releaseGroup")
                        .and_then(|g| g.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    if !hash.is_empty() && hash != "<redacted>" {
                        if is_best {
                            out.best_hashes.insert(hash);
                        } else {
                            out.alt_hashes.insert(hash);
                        }
                    }
                    if is_best && !group.is_empty() {
                        out.best_groups.insert(group);
                    }
                }
            }
        }
    }

    if let Ok(payload) = serde_json::to_string(&out) {
        let _ = st.db().execute(
            "INSERT OR REPLACE INTO seadex_cache (anilist_id, payload, fetched_at) VALUES (?1, ?2, ?3)",
            params![anilist_id, payload, now()],
        );
    }
    Some(out)
}

pub fn build_indexer_query_url(
    kind: &str,
    search_url: &str,
    api_key: Option<&str>,
    query: &str,
) -> String {
    let encoded_q = percent_encoding::utf8_percent_encode(query, percent_encoding::NON_ALPHANUMERIC).to_string();
    let mut url = if search_url.contains("{query}") {
        search_url.replace("{query}", &encoded_q)
    } else if search_url.contains("{q}") {
        search_url.replace("{q}", &encoded_q)
    } else if kind.eq_ignore_ascii_case("torznab") {
        let base = search_url.trim_end_matches('/');
        let sep = if base.contains('?') { '&' } else { '?' };
        if base.contains("t=") {
            format!("{base}{sep}q={encoded_q}")
        } else {
            format!("{base}{sep}t=search&cat=5070&q={encoded_q}")
        }
    } else {
        let sep = if search_url.contains('?') { '&' } else { '?' };
        format!("{search_url}{sep}q={encoded_q}")
    };

    if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
        if !url.to_ascii_lowercase().contains("apikey=") {
            let encoded_k = percent_encoding::utf8_percent_encode(key, percent_encoding::NON_ALPHANUMERIC);
            let sep = if url.contains('?') { '&' } else { '?' };
            url.push_str(&format!("{sep}apikey={encoded_k}"));
        }
    }
    url
}

struct ActiveIndexer {
    name: String,
    kind: String,
    search_url: String,
    rss_latest_url: Option<String>,
    api_key: Option<String>,
}

fn load_enabled_indexers(conn: &Connection) -> Vec<ActiveIndexer> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT name, kind, search_url, rss_latest_url, api_key FROM indexers WHERE enabled = 1 ORDER BY id",
    ) else {
        return Vec::new();
    };
    stmt.query_map([], |r| {
        Ok(ActiveIndexer {
            name: r.get(0)?,
            kind: r.get(1)?,
            search_url: r.get(2)?,
            rss_latest_url: r.get(3)?,
            api_key: r.get(4)?,
        })
    })
    .ok()
    .map(|rows| rows.flatten().collect())
    .unwrap_or_default()
}

pub async fn search_releases(
    st: &AppState,
    anilist_id: i64,
    episode: Option<i64>,
    custom_query: Option<String>,
) -> Result<Vec<ReleaseCandidate>> {
    let (indexers, queries, pref_res, exclude_dub) = {
        let conn = st.db_read();
        let idx = load_enabled_indexers(&conn);
        let pref_res = db::get_setting(&conn, "pref.download_quality")
            .ok()
            .flatten()
            .unwrap_or_else(|| "1080p".into());
        let excl_dub = db::get_setting(&conn, "pref.download_exclude_dub")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);

        let mut qs = Vec::new();
        if let Some(q) = custom_query.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            qs.push(q);
        } else {
            let titles: Option<(Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT title_romaji, title_english FROM media WHERE anilist_id = ?1",
                    [anilist_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .ok()
                .flatten();
            if let Some((romaji, english)) = titles {
                if let Some(r) = romaji.filter(|s| !s.trim().is_empty()) {
                    if let Some(ep) = episode {
                        qs.push(format!("{r} {ep:02}"));
                    }
                    qs.push(r);
                } else if let Some(e) = english.filter(|s| !s.trim().is_empty()) {
                    if let Some(ep) = episode {
                        qs.push(format!("{e} {ep:02}"));
                    }
                    qs.push(e);
                }
            }
        }
        (idx, qs, pref_res, excl_dub)
    };

    if indexers.is_empty() {
        return Ok(Vec::new());
    }
    if queries.is_empty() {
        return Ok(Vec::new());
    }

    let seadex = fetch_seadex_entry(st, anilist_id).await;

    let mut raw_all: Vec<RawFeedItem> = Vec::new();
    for q in queries.iter().take(2) {
        let mut tasks = Vec::new();
        for idx in &indexers {
            let url = build_indexer_query_url(&idx.kind, &idx.search_url, idx.api_key.as_deref(), q);
            let client = st.providers.http.clone();
            let idx_name = idx.name.clone();
            tasks.push(tokio::spawn(async move {
                let resp = client.get(&url).timeout(Duration::from_secs(10)).send().await.ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let xml = resp.text().await.ok()?;
                parse_rss_or_torznab_xml(&xml, &idx_name).ok()
            }));
        }
        for t in tasks {
            if let Ok(Some(items)) = t.await {
                raw_all.extend(items);
            }
        }
        // If episodic query already returned exact episode matches, don't duplicate with broader query
        if let Some(ep) = episode {
            if raw_all.iter().any(|r| parse_release_metadata(&r.title).episode == Some(ep)) {
                break;
            }
        }
    }

    let mut seen = HashSet::new();
    let mut scored = Vec::new();
    for item in raw_all {
        let dedup_key = item
            .info_hash
            .clone()
            .unwrap_or_else(|| item.title.to_ascii_lowercase());
        if !seen.insert(dedup_key) {
            continue;
        }
        if let Some(cand) = score_release(item, episode, &pref_res, exclude_dub, seadex.as_ref()) {
            scored.push(cand);
        }
    }

    scored.sort_by(|a, b| b.score.cmp(&a.score).then(b.seeders.cmp(&a.seeders)));
    Ok(scored)
}

/// Filter RSS items against an airing show subscription:
/// - Matches `query_term` tokens
/// - Matches `release_group` (case-insensitive) when specified
/// - Matches `resolution` when specified
/// - Excludes dub-only when `exclude_dub` is true
/// - Keeps only episodes strictly `> last_episode_queued` (selecting highest version/score per episode)
pub fn filter_airing_subscription_candidates(
    items: Vec<RawFeedItem>,
    sub: &RssSubscriptionRow,
) -> Vec<(i64, ReleaseCandidate)> {
    let query_tokens: Vec<String> = sub
        .query_term
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2)
        .map(String::from)
        .collect();

    let mut best_by_ep: HashMap<i64, ReleaseCandidate> = HashMap::new();
    for item in items {
        let title_low = item.title.to_ascii_lowercase();
        if !query_tokens.is_empty() && !query_tokens.iter().all(|tok| title_low.contains(tok)) {
            continue;
        }

        let Some(cand) = score_release(item, None, &sub.resolution, sub.exclude_dub, None) else {
            continue;
        };
        if cand.is_batch {
            continue;
        }
        let Some(ep_num) = cand.episode else {
            continue;
        };
        if ep_num <= sub.last_episode_queued {
            continue;
        }

        if let Some(ref want_group) = sub.release_group.as_ref().filter(|g| !g.trim().is_empty()) {
            let matches_grp = cand
                .group
                .as_ref()
                .map(|g| g.eq_ignore_ascii_case(want_group.trim()))
                .unwrap_or(false);
            if !matches_grp {
                continue;
            }
        }
        if !sub.resolution.trim().is_empty() && sub.resolution != "any" {
            if cand.resolution.as_deref() != Some(sub.resolution.as_str()) {
                continue;
            }
        }

        match best_by_ep.get(&ep_num) {
            Some(prev) if prev.version > cand.version || (prev.version == cand.version && prev.score >= cand.score) => {}
            _ => {
                best_by_ep.insert(ep_num, cand);
            }
        }
    }

    let mut sorted: Vec<(i64, ReleaseCandidate)> = best_by_ep.into_iter().collect();
    sorted.sort_by_key(|(ep, _)| *ep);
    sorted
}

pub async fn poll_subscriptions_once(app: &AppHandle, st: &Arc<AppState>) -> Result<usize> {
    let (enabled_poll, subs, indexers) = {
        let conn = st.db_read();
        let poll_on = db::get_setting(&conn, "pref.rss_auto_poll")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let idx = load_enabled_indexers(&conn);
        let mut stmt = conn.prepare(
            "SELECT anilist_id, library_id, target_folder, query_term, release_group, resolution, exclude_dub, last_episode_queued, enabled, updated_at
             FROM rss_subscriptions WHERE enabled = 1",
        )?;
        let subs: Vec<RssSubscriptionRow> = stmt
            .query_map([], |r| {
                Ok(RssSubscriptionRow {
                    anilist_id: r.get(0)?,
                    library_id: r.get(1)?,
                    target_folder: r.get(2)?,
                    query_term: r.get(3)?,
                    release_group: r.get(4)?,
                    resolution: r.get::<_, Option<String>>(5)?.unwrap_or_else(|| "1080p".into()),
                    exclude_dub: r.get::<_, i64>(6)? != 0,
                    last_episode_queued: r.get(7)?,
                    enabled: r.get::<_, i64>(8)? != 0,
                    updated_at: r.get(9)?,
                })
            })?
            .flatten()
            .collect();
        (poll_on, subs, idx)
    };

    if !enabled_poll || subs.is_empty() || indexers.is_empty() {
        return Ok(0);
    }

    let mut queued_total = 0usize;
    for sub in subs {
        let mut feed_items = Vec::new();
        for idx in &indexers {
            let url = if let Some(latest) = idx.rss_latest_url.as_deref().filter(|s| !s.trim().is_empty()) {
                latest.to_string()
            } else {
                build_indexer_query_url(&idx.kind, &idx.search_url, idx.api_key.as_deref(), &sub.query_term)
            };
            if let Ok(resp) = st.providers.http.get(&url).timeout(Duration::from_secs(10)).send().await {
                if resp.status().is_success() {
                    if let Ok(xml) = resp.text().await {
                        if let Ok(parsed) = parse_rss_or_torznab_xml(&xml, &idx.name) {
                            feed_items.extend(parsed);
                        }
                    }
                }
            }
        }

        let matches = filter_airing_subscription_candidates(feed_items, &sub);
        let mut highest_ep = sub.last_episode_queued;
        for (ep_num, cand) in matches {
            let req = AddDownloadReq {
                anilist_id: sub.anilist_id,
                ep_key: Some(ep_num.to_string()),
                title: cand.title.clone(),
                magnet_or_url: cand.download_url.clone(),
                fallback_magnet: cand.magnet_uri.clone(),
                info_hash: cand.info_hash.clone(),
                library_id: Some(sub.library_id),
                custom_save_folder: if sub.target_folder.trim().is_empty() {
                    None
                } else {
                    Some(sub.target_folder.clone())
                },
                batch_mode: None,
                ep_start: None,
                ep_end: None,
                selected_episodes: None,
            };
            if qbit::add_download(st, req).await.is_ok() {
                queued_total += 1;
                highest_ep = highest_ep.max(ep_num);
                let _ = app.emit(
                    "airing-notification",
                    serde_json::json!({
                        "anilistId": sub.anilist_id,
                        "title": sub.query_term,
                        "episode": ep_num,
                        "kind": "episode",
                        "message": format!("Auto-queued airing episode: {} · Ep {}", sub.query_term, ep_num)
                    }),
                );
            }
        }

        if highest_ep > sub.last_episode_queued {
            let conn = st.db();
            let _ = conn.execute(
                "UPDATE rss_subscriptions SET last_episode_queued = ?2, updated_at = ?3 WHERE anilist_id = ?1",
                params![sub.anilist_id, highest_ep, now()],
            );
        }
    }

    Ok(queued_total)
}

pub fn start_rss_poller(app: AppHandle, st: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        // Initial gentle delay on startup, then every 20 minutes
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut interval = tokio::time::interval(Duration::from_secs(20 * 60));
        loop {
            interval.tick().await;
            let _ = poll_subscriptions_once(&app, &st).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss_and_torznab_xml_and_scores_seadex_best() {
        let sample_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed" xmlns:custom="https://example.invalid/xmlns">
          <channel>
            <item>
              <title>[GroupA] Sousou no Frieren - 05 (1080p HEVC Dual Audio).mkv</title>
              <enclosure url="http://127.0.0.1:9696/dl/1.torrent" length="1450000000" type="application/x-bittorrent" />
              <torznab:attr name="seeders" value="180" />
              <torznab:attr name="peers" value="195" />
              <torznab:attr name="infohash" value="ABCDEF0123456789ABCDEF0123456789ABCDEF01" />
              <pubDate>Fri, 04 Dec 2026 12:00:00 +0000</pubDate>
            </item>
            <item>
              <title>[DubTeam] Sousou no Frieren - 05 (1080p English Dub).mkv</title>
              <link>magnet:?xt=urn:btih:1111111111111111111111111111111111111111&amp;dn=Dub</link>
              <custom:seeders>90</custom:seeders>
              <custom:size>1.2 GiB</custom:size>
            </item>
          </channel>
        </rss>"#;

        let items = parse_rss_or_torznab_xml(sample_xml, "Test Torznab").unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].seeders, 180);
        assert_eq!(items[0].leechers, 15);
        assert_eq!(
            items[0].info_hash.as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef01")
        );
        assert_eq!(items[0].size, 1_450_000_000);

        let mut sd = SeaDexEntry::default();
        sd.best_hashes
            .insert("abcdef0123456789abcdef0123456789abcdef01".to_string());

        // Dub-only item is excluded when exclude_dub = true
        assert!(score_release(items[1].clone(), Some(5), "1080p", true, Some(&sd)).is_none());

        // SeaDex Best item gets gold badge & high score
        let best = score_release(items[0].clone(), Some(5), "1080p", true, Some(&sd)).unwrap();
        assert!(best.is_seadex_best);
        assert!(best.is_dual_audio);
        assert_eq!(best.episode, Some(5));
        assert_eq!(best.resolution.as_deref(), Some("1080p"));
        assert!(best.score > 800);
    }

    #[test]
    fn airing_subscription_filter_advances_episodes_only() {
        let xml = r#"<rss version="2.0"><channel>
          <item>
            <title>[TrustedSubs] Kusuriya no Hitorigoto - 12 (1080p) [AA].mkv</title>
            <link>magnet:?xt=urn:btih:2222222222222222222222222222222222222222</link>
          </item>
          <item>
            <title>[TrustedSubs] Kusuriya no Hitorigoto - 13 (1080p) [BB].mkv</title>
            <link>magnet:?xt=urn:btih:3333333333333333333333333333333333333333</link>
          </item>
          <item>
            <title>[TrustedSubs] Kusuriya no Hitorigoto - 13v2 (1080p) [CC].mkv</title>
            <link>magnet:?xt=urn:btih:4444444444444444444444444444444444444444</link>
          </item>
          <item>
            <title>[OtherGroup] Kusuriya no Hitorigoto - 14 (1080p) [DD].mkv</title>
            <link>magnet:?xt=urn:btih:5555555555555555555555555555555555555555</link>
          </item>
        </channel></rss>"#;

        let items = parse_rss_or_torznab_xml(xml, "Feed").unwrap();
        let sub = RssSubscriptionRow {
            anilist_id: 1,
            library_id: 1,
            target_folder: r"D:\Anime\Kusuriya".into(),
            query_term: "Kusuriya no Hitorigoto".into(),
            release_group: Some("TrustedSubs".into()),
            resolution: "1080p".into(),
            exclude_dub: true,
            last_episode_queued: 12,
            enabled: true,
            updated_at: 0,
        };

        let matched = filter_airing_subscription_candidates(items, &sub);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].0, 13);
        assert_eq!(matched[0].1.version, 2, "v2 proper should win over v1");
    }
}
