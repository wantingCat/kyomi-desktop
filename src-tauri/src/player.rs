//! External player integration.
//!
//! Kura launches the user's player in a mode it can talk to, then polls it about
//! once a second to:
//! - remember the playback position (resume + progress bars),
//! - mark the episode watched once it passes the user's threshold (default 85%),
//! - optionally send the next owned episode to the same window when one ends (autoplay).
//!
//! | Player          | Control channel                                         |
//! |-----------------|---------------------------------------------------------|
//! | mpv / Memento   | JSON IPC (`--input-ipc-server`, named pipe / unix socket)|
//! | VLC             | Built-in HTTP interface on 127.0.0.1 with a random password |
//! | MPC-HC / MPC-BE | Web interface (user enables it once; default port 13579) |
//! | System default  | none — opened with the OS handler, not tracked          |

use crate::db;
use crate::franchise;
use crate::service::AppState;
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines, ReadHalf, WriteHalf};

mod detection;
pub use detection::*;
mod installation;
pub use installation::*;
mod mpv_script;
pub use mpv_script::*;
mod preferences;
pub use preferences::*;
mod progress;
pub use progress::*;
mod launch;
pub use launch::*;
#[cfg(test)]
mod tests;

// ---------------------------------------------------------------------------
// Controllers
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
struct Status {
    pos: f64,
    dur: f64,
    /// Path / URI of the file currently loaded, if the player reports it.
    file: Option<String>,
    #[allow(dead_code)] // reported by every controller; not used for decisions yet
    playing: bool,
    ended: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AniSkipTimes {
    pub op_start: Option<f64>,
    pub op_end: Option<f64>,
    pub ed_start: Option<f64>,
    pub ed_end: Option<f64>,
}

/// Fetch OP/ED times from AniSkip. `episode_length` (seconds) should be the actual file's duration:
/// AniSkip timestamps are only valid for a release with the same length — a TV vs. BD cut with a
/// longer prologue shifts the OP, which made Kura flag prologues as openings. Pass `0.0` to skip the check.
pub async fn fetch_aniskip(client: &reqwest::Client, mal_id: i64, ep_num: i64, episode_length: f64) -> Option<AniSkipTimes> {
    let len = if episode_length > 0.0 { episode_length.round() as i64 } else { 0 };
    let url = format!("https://api.aniskip.com/v2/skip-times/{mal_id}/{ep_num}?types=op&types=ed&episodeLength={len}");
    let resp = client
        .get(&url)
        .header("User-Agent", concat!("Kura/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_millis(2500))
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let val: serde_json::Value = resp.json().await.ok()?;
    if !val.get("found").and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }
    parse_aniskip(&val, episode_length)
}

/// Results come sorted best-first, so the first plausible entry of each type wins.
fn parse_aniskip(val: &serde_json::Value, episode_length: f64) -> Option<AniSkipTimes> {
    let results = val.get("results")?.as_array()?;
    let mut skip = AniSkipTimes::default();

    for item in results {
        let skip_type = item.get("skipType").and_then(|s| s.as_str()).unwrap_or("");
        let (Some(start), Some(end)) = (
            item.get("interval").and_then(|i| i.get("startTime")).and_then(|s| s.as_f64()),
            item.get("interval").and_then(|i| i.get("endTime")).and_then(|e| e.as_f64()),
        ) else {
            continue;
        };
        // A real OP/ED song is ~30s-200s; anything else is bad data.
        if !(30.0..=200.0).contains(&(end - start)) {
            continue;
        }
        // Submitted for a different cut of the episode → timestamps would be offset.
        if episode_length > 0.0 {
            if let Some(sub_len) = item.get("episodeLength").and_then(|l| l.as_f64()) {
                if sub_len > 0.0 && (sub_len - episode_length).abs() > 4.0 {
                    continue;
                }
            }
        }
        if skip_type == "op" && skip.op_start.is_none() {
            skip.op_start = Some(start);
            skip.op_end = Some(end);
        } else if skip_type == "ed" && skip.ed_start.is_none() {
            skip.ed_start = Some(start);
            skip.ed_end = Some(end);
        }
    }

    if skip == AniSkipTimes::default() {
        return None;
    }
    Some(skip)
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

struct Mpv {
    lines: Lines<BufReader<ReadHalf<Box<dyn Io>>>>,
    tx: WriteHalf<Box<dyn Io>>,
    next_id: u64,
}

impl Mpv {
    async fn connect(addr: &str) -> std::io::Result<Mpv> {
        #[cfg(windows)]
        let io: Box<dyn Io> = Box::new(tokio::net::windows::named_pipe::ClientOptions::new().open(addr)?);
        #[cfg(unix)]
        let io: Box<dyn Io> = Box::new(tokio::net::UnixStream::connect(addr).await?);
        let (rx, tx) = tokio::io::split(io);
        Ok(Mpv { lines: BufReader::new(rx).lines(), tx, next_id: 1 })
    }

    async fn call(&mut self, args: serde_json::Value) -> Option<serde_json::Value> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = serde_json::json!({ "command": args, "request_id": id });
        self.tx.write_all(format!("{msg}\n").as_bytes()).await.ok()?;
        loop {
            let line = tokio::time::timeout(Duration::from_secs(2), self.lines.next_line()).await.ok()?.ok()??;
            let v: serde_json::Value = serde_json::from_str(&line).ok()?;
            if v.get("request_id").and_then(|x| x.as_u64()) == Some(id) {
                return Some(v);
            }
            // Async events ("event": ...) are interleaved; skip them.
        }
    }

    async fn prop(&mut self, name: &str) -> Option<serde_json::Value> {
        let v = self.call(serde_json::json!(["get_property", name])).await?;
        if v.get("error").and_then(|e| e.as_str()) == Some("success") {
            v.get("data").cloned()
        } else {
            Some(serde_json::Value::Null) // property unavailable (e.g. nothing loaded yet) — still connected
        }
    }

    async fn send_skip_times(&mut self, skip: AniSkipTimes) -> Option<()> {
        let op_s = skip.op_start.map(|v| v.to_string()).unwrap_or_default();
        let op_e = skip.op_end.map(|v| v.to_string()).unwrap_or_default();
        let ed_s = skip.ed_start.map(|v| v.to_string()).unwrap_or_default();
        let ed_e = skip.ed_end.map(|v| v.to_string()).unwrap_or_default();

        self.call(serde_json::json!([
            "script-message",
            "kura-skip-times",
            op_s,
            op_e,
            ed_s,
            ed_e
        ])).await?;
        Some(())
    }
}

struct Vlc {
    http: reqwest::Client,
    base: String,
    password: String,
    seen_playing: bool,
    last_ratio: f64,
}

struct Mpc {
    http: reqwest::Client,
    base: String,
    exe: PathBuf,
    last_ratio: f64,
}

enum Controller {
    Mpv(Mpv),
    Vlc(Vlc),
    Mpc(Mpc),
}

fn file_uri(path: &str) -> String {
    reqwest::Url::from_file_path(path).map(|u| u.to_string()).unwrap_or_else(|_| path.to_string())
}

fn same_file(reported: &str, expected: &str) -> bool {
    let norm = |s: &str| {
        let s = s
            .strip_prefix("file:///")
            .or_else(|| s.strip_prefix("file://"))
            .unwrap_or(s);
        let s = s
            .strip_prefix(r"\\?\")
            .or_else(|| s.strip_prefix("//?/"))
            .unwrap_or(s);
        percent_decode(s).replace('\\', "/").to_lowercase()
    };
    let (a, b) = (norm(reported), norm(expected));
    a == b || a.ends_with(&b) || b.ends_with(&a)
}

/// On Windows, prefix extended-length (`\\?\`) onto local paths approaching or exceeding
/// Win32 `MAX_PATH` (260 UTF-16 code units) so libmpv's `--sub-file`, `sub-add`, and `loadfile`
/// reliably open deeply nested multi-season anime & subtitle paths even when `LongPathsEnabled` is 0.
pub fn win_long_path(path: &str) -> String {
    #[cfg(windows)]
    {
        if path.encode_utf16().count() >= 240
            && !path.starts_with(r"\\?\")
            && !path.starts_with(r"\\")
            && !path.contains("://")
        {
            let b = path.as_bytes();
            if b.len() >= 3
                && b[0].is_ascii_alphabetic()
                && b[1] == b':'
                && (b[2] == b'\\' || b[2] == b'/')
            {
                return format!(r"\\?\{}", path.replace('/', r"\"));
            }
        }
    }
    path.to_string()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn mpc_var(html: &str, id: &str) -> Option<String> {
    let re = regex::Regex::new(&format!(r#"id="{id}">([^<]*)<"#)).ok()?;
    re.captures(html).map(|c| c[1].to_string())
}

impl Controller {
    /// `None` = player unreachable (closed, or control channel not available).
    async fn status(&mut self, threshold: f64) -> Option<Status> {
        match self {
            Controller::Mpv(m) => {
                let pos = m.prop("time-pos").await?;
                let dur = m.prop("duration").await?;
                let eof = m.prop("eof-reached").await?;
                let path = m.prop("path").await?;
                let paused = m.prop("pause").await?;
                Some(Status {
                    pos: pos.as_f64().unwrap_or(0.0),
                    dur: dur.as_f64().unwrap_or(0.0),
                    file: path.as_str().map(String::from),
                    playing: !paused.as_bool().unwrap_or(false),
                    ended: eof.as_bool().unwrap_or(false),
                })
            }
            Controller::Vlc(v) => {
                let res = v
                    .http
                    .get(format!("{}/requests/status.json", v.base))
                    .basic_auth("", Some(&v.password))
                    .timeout(Duration::from_secs(2))
                    .send()
                    .await
                    .ok()?;
                let j: serde_json::Value = res.json().await.ok()?;
                let state = j.get("state").and_then(|s| s.as_str()).unwrap_or("");
                let pos = j.get("time").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let dur = j.get("length").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let file = j
                    .pointer("/information/category/meta/filename")
                    .and_then(|x| x.as_str())
                    .map(String::from);
                if state == "playing" {
                    v.seen_playing = true;
                }
                if dur > 0.0 {
                    v.last_ratio = pos / dur;
                }
                // At the end of a single-item playlist VLC drops to "stopped".
                let ended = v.seen_playing && state == "stopped" && v.last_ratio >= threshold.min(0.90);
                Some(Status { pos, dur, file, playing: state == "playing", ended })
            }
            Controller::Mpc(m) => {
                let html = m
                    .http
                    .get(format!("{}/variables.html", m.base))
                    .timeout(Duration::from_secs(2))
                    .send()
                    .await
                    .ok()?
                    .text()
                    .await
                    .ok()?;
                let ms = |id: &str| mpc_var(&html, id).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0) / 1000.0;
                let (pos, dur) = (ms("position"), ms("duration"));
                let state: i64 = mpc_var(&html, "state").and_then(|s| s.trim().parse().ok()).unwrap_or(-1);
                if dur > 0.0 && state != 0 {
                    m.last_ratio = pos / dur;
                }
                let ended = (dur > 0.0 && pos / dur >= 0.995) || (state == 0 && m.last_ratio >= threshold.min(0.90));
                Some(Status { pos, dur, file: mpc_var(&html, "filepath"), playing: state == 2, ended })
            }
        }
    }

    /// Load another file into the same player window (autoplay).
    async fn load(&mut self, path: &str, start: f64, tracks: &EffectiveTrackPrefs, extra_subs: &[String]) -> bool {
        match self {
            Controller::Mpv(m) => {
                let start_opt = if start > 0.0 { format!("+{start:.0}") } else { "none".into() };
                let _ = m.call(serde_json::json!(["set_property", "start", start_opt])).await;
                if let Some(ref a) = tracks.audio {
                    let list = expand_lang_list(a);
                    if !list.is_empty() {
                        let _ = m.call(serde_json::json!(["set_property", "alang", list.join(",")])).await;
                    }
                }
                match tracks.sub.as_deref().map(|s| s.trim().to_ascii_lowercase()) {
                    Some(s) if s == "off" || s == "none" => {
                        let _ = m.call(serde_json::json!(["set_property", "sid", "no"])).await;
                    }
                    Some(s) if !s.is_empty() && s != "any" && s != "default" => {
                        let mut list = expand_lang_list(&s);
                        if let Some(fb) = tracks.sub_fallback.as_deref() {
                            let fb_clean = fb.trim().to_ascii_lowercase();
                            if fb_clean != "off" && fb_clean != "none" && fb_clean != "any" && fb_clean != s {
                                for lang in expand_lang_list(&fb_clean) {
                                    if !list.contains(&lang) {
                                        list.push(lang);
                                    }
                                }
                            }
                        }
                        if !list.is_empty() {
                            let _ = m.call(serde_json::json!(["set_property", "slang", list.join(",")])).await;
                            let _ = m.call(serde_json::json!(["set_property", "subs-with-matching-audio", "yes"])).await;
                        }
                    }
                    _ => {}
                }
                let _ = m.call(serde_json::json!(["set_property", "sub-auto", "fuzzy"])).await;
                let load_path = win_long_path(path);
                let ok = m.call(serde_json::json!(["loadfile", load_path, "replace"])).await.is_some();
                if ok && !extra_subs.is_empty() {
                    // Wait until libmpv has finished opening `path` and populated `track-list`
                    // before issuing `sub-add`, instead of relying on a fixed sleep that races on large MKVs.
                    for _ in 0..50 {
                        let path_ready = match m.prop("path").await {
                            Some(serde_json::Value::String(ref cur)) => same_file(cur, path),
                            _ => false,
                        };
                        let tracks_ready = m
                            .prop("track-list/count")
                            .await
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0)
                            > 0;
                        if path_ready && tracks_ready {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(80)).await;
                    }
                    for (idx, sub_path) in extra_subs.iter().enumerate() {
                        let flag = if idx == 0 { "select" } else { "auto" };
                        let safe_sub = win_long_path(sub_path);
                        for attempt in 0..5 {
                            let resp = m.call(serde_json::json!(["sub-add", safe_sub, flag])).await;
                            let succeeded = resp
                                .as_ref()
                                .and_then(|v| v.get("error"))
                                .and_then(|e| e.as_str())
                                == Some("success");
                            if succeeded {
                                break;
                            }
                            if attempt < 4 {
                                tokio::time::sleep(Duration::from_millis(150)).await;
                            }
                        }
                    }
                }
                let _ = m.call(serde_json::json!(["set_property", "pause", false])).await;
                ok
            }
            Controller::Vlc(v) => {
                v.seen_playing = false;
                v.last_ratio = 0.0;
                // Clear the finished item first so VLC does not accumulate stale items in the playlist
                let _ = v
                    .http
                    .get(format!("{}/requests/status.json?command=pl_empty", v.base))
                    .basic_auth("", Some(&v.password))
                    .send()
                    .await;
                let Ok(url) = reqwest::Url::parse_with_params(
                    &format!("{}/requests/status.json", v.base),
                    &[("command", "in_play"), ("input", file_uri(path).as_str())],
                ) else {
                    return false;
                };
                let ok = v.http.get(url).basic_auth("", Some(&v.password)).send().await.is_ok();
                // Ensure VLC is unpaused / playing in case in_play only queued it
                let _ = v
                    .http
                    .get(format!("{}/requests/status.json?command=pl_play", v.base))
                    .basic_auth("", Some(&v.password))
                    .send()
                    .await;
                if ok && start > 0.0 {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    let _ = v
                        .http
                        .get(format!("{}/requests/status.json?command=seek&val={}", v.base, start as i64))
                        .basic_auth("", Some(&v.password))
                        .send()
                        .await;
                }
                ok
            }
            Controller::Mpc(m) => {
                m.last_ratio = 0.0;
                // MPC reuses its running window by default ("Use the same player for each media file").
                let safe_arg = sanitize_mpc_media_arg(path);
                let Some(safe_arg) = safe_arg else {
                    return false;
                };
                let mut cmd = std::process::Command::new(&m.exe);
                cmd.arg(&safe_arg);
                if start > 0.0 {
                    cmd.arg("/start").arg(((start * 1000.0) as i64).to_string());
                }
                cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
                cmd.spawn().is_ok()
            }
        }
    }

    async fn notify(&mut self, text: &str) {
        if let Controller::Mpv(m) = self {
            let _ = m.call(serde_json::json!(["show-text", text, 4000])).await;
        }
    }
}

enum Pending {
    Mpv(String),
    Vlc { base: String, password: String },
    Mpc { base: String, exe: PathBuf },
}

fn loopback_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

async fn connect(p: &Pending) -> Option<Controller> {
    match p {
        Pending::Mpv(addr) => Mpv::connect(addr).await.ok().map(Controller::Mpv),
        Pending::Vlc { base, password } => {
            let c = Vlc {
                http: loopback_http_client().clone(),
                base: base.clone(),
                password: password.clone(),
                seen_playing: false,
                last_ratio: 0.0,
            };
            let mut ctl = Controller::Vlc(c);
            ctl.status(0.9).await.map(|_| ctl)
        }
        Pending::Mpc { base, exe } => {
            let c = Mpc {
                http: loopback_http_client().clone(),
                base: base.clone(),
                exe: exe.clone(),
                last_ratio: 0.0,
            };
            let mut ctl = Controller::Mpc(c);
            ctl.status(0.9).await.map(|_| ctl)
        }
    }
}

/// Extract frame-accurate OP/ED intervals from named Matroska chapters (`chapter-list` from mpv).
fn extract_chapter_skip_times(chapters: &serde_json::Value, duration: f64) -> AniSkipTimes {
    let Some(arr) = chapters.as_array() else {
        return AniSkipTimes::default();
    };
    let mut skip = AniSkipTimes::default();
    for (idx, item) in arr.iter().enumerate() {
        let Some(start) = item.get("time").and_then(|v| v.as_f64()) else {
            continue;
        };
        let end = arr
            .get(idx + 1)
            .and_then(|next| next.get("time"))
            .and_then(|v| v.as_f64())
            .unwrap_or(duration);
        let len = end - start;
        if !(35.0..=180.0).contains(&len) {
            continue;
        }
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if title.is_empty() {
            continue;
        }
        let is_op = title == "op"
            || title == "opening"
            || title == "intro"
            || title.starts_with("op ")
            || title.starts_with("op:")
            || title.contains("opening")
            || title == "オープニング";
        let is_ed = title == "ed"
            || title == "ending"
            || title == "outro"
            || title == "credits"
            || title.starts_with("ed ")
            || title.starts_with("ed:")
            || title.contains("ending")
            || title == "エンディング";

        if is_op && skip.op_start.is_none() && start < duration * 0.5 {
            skip.op_start = Some(start);
            skip.op_end = Some(end);
        } else if is_ed && skip.ed_start.is_none() && start > duration * 0.5 {
            skip.ed_start = Some(start);
            skip.ed_end = Some(end);
        }
    }
    skip
}

async fn sync_aniskip_to_player(ctl: &mut Controller, st: &AppState, ep: &Ep) {
    if let Controller::Mpv(ref mut mpv) = ctl {
        // Wait (up to ~6s) until mpv has loaded *this* file and knows its duration.
        let mut duration = 0.0;
        for _ in 0..20 {
            let path_ok = match mpv.prop("path").await {
                Some(serde_json::Value::String(p)) => same_file(&p, &ep.path),
                None => return, // player gone
                _ => false,
            };
            let d = mpv.prop("duration").await.and_then(|v| v.as_f64()).unwrap_or(0.0);
            if path_ok && d > 0.0 {
                duration = d;
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        if duration <= 0.0 {
            return;
        }

        // Priority 1: Named Matroska chapters (instant, offline, frame-accurate)
        let mut skip = mpv
            .prop("chapter-list")
            .await
            .map(|ch| extract_chapter_skip_times(&ch, duration))
            .unwrap_or_default();
        let mut source = if skip.op_start.is_some() || skip.ed_start.is_some() {
            "chapters"
        } else {
            ""
        };

        // Priority 2: Fill any missing OP or ED from duration-verified AniSkip
        if skip.op_start.is_none() || skip.ed_start.is_none() {
            let mal_id: Option<i64> = st
                .db_read()
                .query_row(
                    "SELECT id_mal FROM media WHERE anilist_id = ?1",
                    [ep.anilist_id],
                    |r| r.get(0),
                )
                .ok()
                .flatten();
            let ep_num: Option<i64> = ep.ep_key.parse().ok();

            if let (Some(mid), Some(enum_val)) = (mal_id, ep_num) {
                if let Some(api_skip) = fetch_aniskip(&st.providers.http, mid, enum_val, duration).await {
                    if skip.op_start.is_none() && api_skip.op_start.is_some() {
                        skip.op_start = api_skip.op_start;
                        skip.op_end = api_skip.op_end;
                        source = if source.is_empty() { "aniskip" } else { "chapters+aniskip" };
                    }
                    if skip.ed_start.is_none() && api_skip.ed_start.is_some() {
                        skip.ed_start = api_skip.ed_start;
                        skip.ed_end = api_skip.ed_end;
                        source = if source.is_empty() { "aniskip" } else { "chapters+aniskip" };
                    }
                }
            }
        }

        let op_pair = skip.op_start.zip(skip.op_end);
        let ed_pair = skip.ed_start.zip(skip.ed_end);
        // Push to kyomi-player over --kyomi-rpc (even empty clears previous episode's OP/ED pills!)
        crate::player_bridge::push_skip_times_live(
            st,
            op_pair,
            ed_pair,
            if source.is_empty() { "none" } else { source },
        );
        if skip != AniSkipTimes::default() {
            let _ = mpv.send_skip_times(skip).await;
        }
    }
}

async fn track(
    app: AppHandle,
    st: Arc<AppState>,
    p: Prefs,
    mut ep: Ep,
    mut pending: Pending,
    mut child: std::process::Child,
    session: u64,
    mut retry_spec: Option<LaunchSpec>,
) {
    let alive = |st: &AppState| st.play_session.load(Ordering::SeqCst) == session;

    // 1. Wait for the control channel (up to ~25s for cold starts; auto-retry once if kyomi-player crashes early).
    let mut ctl = None;
    let mut exited_early;
    loop {
        exited_early = false;
        for _ in 0..312 {
            if !alive(&st) {
                return;
            }
            if let Some(c) = connect(&pending).await {
                ctl = Some(c);
                break;
            }
            if let Ok(Some(status)) = child.try_wait() {
                if !matches!(pending, Pending::Mpc { .. }) {
                    crate::klog!(
                        "[kyomi] player exited early before IPC ready ({status}) for {} / {}",
                        ep.anilist_id,
                        ep.ep_key
                    );
                    exited_early = true;
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        if ctl.is_some() {
            break;
        }
        if exited_early && alive(&st) {
            if let Some(spec) = retry_spec.take() {
                crate::klog!(
                    "[kyomi] auto-retrying kyomi-player launch once for {} / {}",
                    ep.anilist_id,
                    ep.ep_key
                );
                tokio::time::sleep(Duration::from_millis(250)).await;
                if !alive(&st) {
                    return;
                }
                if let Ok((new_pending, new_child)) =
                    spawn_player_process(&app, &st, &p, &ep, &spec, session)
                {
                    pending = new_pending;
                    child = new_child;
                    continue;
                }
            }
        }
        break;
    }
    let Some(mut ctl) = ctl else {
        let hint = match p.kind {
            Kind::Mpc => Some("Turn on MPC's web interface (Options → Player → Web Interface → \"Listen on port\") so Kura can track progress.".into()),
            _ if exited_early => Some("Kyomi Player closed unexpectedly while starting. Please try clicking Play again.".into()),
            _ => Some("Couldn't connect to the player to track progress.".into()),
        };
        emit(&app, "untracked", p.kind, &ep, 0.0, 0.0, hint);
        if !matches!(pending, Pending::Mpc { .. }) {
            while alive(&st) && matches!(child.try_wait(), Ok(None)) {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
        return;
    };

    // Dispatch AniSkip frame-perfect skip times to MPV
    if let Pending::Mpv(ref addr) = pending {
        *st.active_mpv_ipc.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((ep.anilist_id, ep.ep_key.clone(), addr.clone()));
    }
    st.set_active_playing_path(Some(&ep.path));
    sync_aniskip_to_player(&mut ctl, &st, &ep).await;

    // 2. Poll.
    let (mut pos, mut dur) = (0.0_f64, 0.0_f64);
    let mut marked = false;
    let mut player_completed_ep: Option<(i64, String, String)> = None;
    let mut misses = 0;
    let mut ticks: u64 = 0;
    let mut loaded_at = std::time::Instant::now();
    let mut last_discord_playing: Option<bool> = None;
    let mut last_discord_sync = std::time::Instant::now();
    let mut last_discord_pos: f64 = 0.0;
    let mut unflushed_immersion_sec: i64 = 0;
    let mut show_title = resolve_media_show_title(&st.db_read(), ep.anilist_id);
    sync_discord_activity(&st, &ep, 0.0, 0.0, true);
    emit(&app, "tracking", p.kind, &ep, 0.0, 0.0, None);
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if !alive(&st) {
            break;
        }
        if matches!(child.try_wait(), Ok(Some(_))) && !matches!(pending, Pending::Mpc { .. }) {
            break;
        }
        ticks += 1;
        let Some(s) = ctl.status(p.threshold).await else {
            misses += 1;
            if misses >= 3 {
                break; // player closed
            }
            continue;
        };
        misses = 0;

        // The user opened something else in the player — stop attributing progress to our episode.
        if let Some(f) = &s.file {
            if !f.is_empty() && !same_file(f, &ep.path) && loaded_at.elapsed() > Duration::from_secs(5) {
                break;
            }
        }
        if s.dur > 0.0 {
            pos = s.pos;
            dur = s.dur;
        }

        let playing = s.playing;
        if playing && !s.ended {
            unflushed_immersion_sec += 1;
            if unflushed_immersion_sec >= 5 {
                let _ = db::record_immersion_time(
                    &st.db(),
                    Some(ep.anilist_id),
                    Some(&ep.ep_key),
                    Some(&show_title),
                    unflushed_immersion_sec,
                );
                unflushed_immersion_sec = 0;
            }
        } else if unflushed_immersion_sec > 0 {
            let _ = db::record_immersion_time(
                &st.db(),
                Some(ep.anilist_id),
                Some(&ep.ep_key),
                Some(&show_title),
                unflushed_immersion_sec,
            );
            unflushed_immersion_sec = 0;
        }
        let playing_changed = last_discord_playing != Some(playing);
        let seeked = (pos - (last_discord_pos + last_discord_sync.elapsed().as_secs_f64())).abs() > 8.0;
        let periodic = last_discord_sync.elapsed() > Duration::from_secs(20);

        if playing_changed || (playing && (seeked || periodic)) {
            sync_discord_activity(&st, &ep, pos, dur, playing);
            last_discord_playing = Some(playing);
            last_discord_sync = std::time::Instant::now();
            last_discord_pos = pos;
        }

        if !marked && reached(pos, dur, p.threshold) {
            marked = true;
            mark_watched(&st.db(), &ep);
            player_completed_ep = Some((ep.anilist_id, ep.ep_key.clone(), ep.path.clone()));
            if let Some(ep_num) = crate::anilist_sync::scrobble_episode_number(&ep.ep_key) {
                crate::anilist_sync::on_episode_watched(&app, &st, ep.anilist_id, Some(ep_num));
            }
            let _ = app.emit("library-changed", ());
        } else if !marked && pos > 15.0 && ticks % 5 == 0 {
            save_progress(&st.db(), &ep, pos, dur);
        }
        if ticks % 3 == 0 {
            emit(&app, "tracking", p.kind, &ep, pos, dur, None);
        }

        let force_next = st.next_episode_requested.swap(false, Ordering::SeqCst);
        if (force_next || s.ended) && loaded_at.elapsed() > Duration::from_secs(1) {
            if !force_next && !marked && dur > 0.0 {
                mark_watched(&st.db(), &ep);
                player_completed_ep = Some((ep.anilist_id, ep.ep_key.clone(), ep.path.clone()));
                if let Some(ep_num) = crate::anilist_sync::scrobble_episode_number(&ep.ep_key) {
                    crate::anilist_sync::on_episode_watched(&app, &st, ep.anilist_id, Some(ep_num));
                }
                let _ = app.emit("library-changed", ());
            }
            if !force_next && !p.autoplay {
                if matches!(ctl, Controller::Mpv(_)) {
                    continue; // mpv will exit on its own
                }
                break;
            }
            let next = next_episode(&st.db(), &ep);
            let Some(next) = next else {
                ctl.notify("That was the last episode in your library").await;
                break;
            };
            let start = if p.resume { resume_point(saved_progress(&st.db(), next.anilist_id, &next.ep_key), p.threshold) } else { 0.0 };
            ctl.notify(&format!("Up next: episode {}", next.ep_key)).await;
            let (next_tracks, next_subs, next_title) = {
                let conn = st.db();
                let tr = effective_track_prefs(&conn, next.anilist_id);
                let mut subs = crate::subtitles::episode_subtitle_paths_for_pref(
                    &conn,
                    next.anilist_id,
                    &next.ep_key,
                    tr.sub.as_deref(),
                );
                if subs.is_empty() {
                    if let Some(sc) = crate::subtitles::discover_existing_ja_sidecar(Path::new(&next.path)) {
                        subs.push(sc.to_string_lossy().to_string());
                    }
                }
                let nt = resolve_media_show_title(&conn, next.anilist_id);
                (tr, subs, nt)
            };
            if !ctl.load(&next.path, start, &next_tracks, &next_subs).await {
                break;
            }
            let finished_prev = player_completed_ep.take();
            ep = next;
            st.set_active_playing_path(Some(&ep.path));
            if let Some((aid, ek, prev_path)) = finished_prev {
                let queued = crate::storage::enqueue_player_watched(&st.db(), aid, &ek, &prev_path)
                    .unwrap_or(false);
                if queued {
                    let app_ad = app.clone();
                    let st_ad = st.clone();
                    let next_path_excl = ep.path.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(700)).await;
                        crate::storage::process_auto_delete_queue(
                            &app_ad,
                            &st_ad,
                            Some(&next_path_excl),
                        )
                        .await;
                    });
                }
            }
            show_title = next_title;
            if let Pending::Mpv(ref addr) = pending {
                *st.active_mpv_ipc.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((ep.anilist_id, ep.ep_key.clone(), addr.clone()));
            }
            sync_aniskip_to_player(&mut ctl, &st, &ep).await;
            (pos, dur, marked) = (0.0, 0.0, false);
            loaded_at = std::time::Instant::now();
            sync_discord_activity(&st, &ep, 0.0, 0.0, true);
            last_discord_playing = Some(true);
            last_discord_sync = std::time::Instant::now();
            last_discord_pos = 0.0;
            let _ = app.emit("library-changed", ());
        }
    }

    // 3. Final save.
    if unflushed_immersion_sec > 0 {
        let _ = db::record_immersion_time(
            &st.db(),
            Some(ep.anilist_id),
            Some(&ep.ep_key),
            Some(&show_title),
            unflushed_immersion_sec,
        );
    }
    if !marked && pos > 15.0 && dur > 0.0 {
        if reached(pos, dur, p.threshold) {
            mark_watched(&st.db(), &ep);
            player_completed_ep = Some((ep.anilist_id, ep.ep_key.clone(), ep.path.clone()));
            if let Some(ep_num) = crate::anilist_sync::scrobble_episode_number(&ep.ep_key) {
                crate::anilist_sync::on_episode_watched(&app, &st, ep.anilist_id, Some(ep_num));
            }
        } else {
            save_progress(&st.db(), &ep, pos, dur);
        }
    }
    let _ = child.try_wait();
    if alive(&st) {
        *st.active_mpv_ipc.lock().unwrap_or_else(|e| e.into_inner()) = None;
        st.set_active_playing_path(None);
        st.discord.clear();
    }
    if let Some((aid, ek, finished_path)) = player_completed_ep.take() {
        let queued = crate::storage::enqueue_player_watched(&st.db(), aid, &ek, &finished_path)
            .unwrap_or(false);
        if queued {
            let app_ad = app.clone();
            let st_ad = st.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(900)).await;
                crate::storage::process_auto_delete_queue(&app_ad, &st_ad, None).await;
            });
        }
    }
    emit(&app, "stopped", p.kind, &ep, pos, dur, None);
    let recap_enabled = db::get_setting(&st.db_read(), "pref.anki_recap_after_session")
        .ok()
        .flatten()
        .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    if recap_enabled {
        let unreviewed = crate::anki::count_unreviewed_session_cards(&st.db_read(), session as i64);
        if unreviewed > 0 {
            let _ = app.emit(
                "anki-session-recap",
                serde_json::json!({
                    "sessionId": session as i64,
                    "anilistId": ep.anilist_id,
                    "epKey": ep.ep_key,
                    "count": unreviewed,
                }),
            );
        }
    }
    let _ = app.emit("library-changed", ());
}

/// Hot-load a newly fetched or retimed subtitle file into a running kyomi-player / mpv window over JSON IPC.
pub async fn try_hotload_subtitle_in_mpv(st: &AppState, anilist_id: i64, ep_key: &str, sub_path: &str) -> bool {
    let (addr, should_select) = {
        let conn = st.db();
        let prefs = effective_track_prefs(&conn, anilist_id);
        let sub_lang = crate::subtitles::detect_sub_language(sub_path).unwrap_or_else(|| "ja".to_string());
        let sel = match prefs.sub.as_deref() {
            Some(p) => lang_matches_code(&sub_lang, Some(sub_path), p),
            None => true,
        };
        let g = st.active_mpv_ipc.lock().unwrap_or_else(|e| e.into_inner());
        let a = match g.as_ref() {
            Some((id, k, a)) if *id == anilist_id && k == ep_key => Some(a.clone()),
            _ => None,
        };
        (a, sel)
    };
    let Some(addr) = addr else { return false };
    let Ok(mut mpv) = Mpv::connect(&addr).await else { return false };
    let flag = if should_select { "select" } else { "auto" };
    let res = mpv
        .call(serde_json::json!(["sub-add", win_long_path(sub_path), flag]))
        .await;
    if should_select {
        let fname = std::path::Path::new(sub_path)
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| sub_path.to_string());
        let _ = mpv
            .call(serde_json::json!(["show-text", format!("Kyomi · Loaded subtitle: {fname}"), 3500]))
            .await;
    }
    res.is_some()
}

pub fn has_next_episode_for(conn: &Connection, anilist_id: i64, ep_key: &str) -> bool {
    let ep = Ep {
        anilist_id,
        ep_key: ep_key.to_string(),
        path: String::new(),
    };
    next_episode(conn, &ep).is_some()
}
