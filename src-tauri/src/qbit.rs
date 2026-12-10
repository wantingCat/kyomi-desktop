//! qBittorrent companion manager (`qbit.rs`):
//! - Detects local `qbittorrent.exe` and launches it minimized/headless without stealing focus
//! - 1-click localhost WebUI configuration (`qBittorrent.ini` non-destructive patcher)
//! - Adds magnets / `.torrent` URLs directly into `<LibraryRoot>/<Sanitized Show Title>/` tagged `kyomi`
//! - Polls `/api/v2/torrents/info?tag=kyomi` every 2s ONLY while downloads are incomplete
//! - Respects qBittorrent's own seeding ratio/time settings (never pauses or deletes completed torrents!)

use crate::db::{self, now};
use crate::service::AppState;
use anyhow::{anyhow, bail, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QbitStatus {
    pub installed: bool,
    pub exe_path: Option<String>,
    pub reachable: bool,
    pub version: Option<String>,
    pub webui_url: String,
    pub auth_required: bool,
    pub ini_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QbitEpisodeProgress {
    pub anilist_id: i64,
    pub season: i64,
    pub episode: i64,
    pub progress: f64,
    pub size: i64,
    pub priority: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QbitDownloadLive {
    pub info_hash: String,
    pub anilist_id: i64,
    pub related_anilist_ids: Vec<i64>,
    pub ep_key: Option<String>,
    pub name: String,
    pub state: String,
    pub progress: f64,
    pub dlspeed: i64,
    pub upspeed: i64,
    pub eta: i64,
    pub size: i64,
    pub num_seeds: i64,
    pub num_leechs: i64,
    pub save_path: String,
    pub completed: bool,
    pub is_batch: bool,
    pub batch_mode: String,
    pub ep_start: Option<i64>,
    pub ep_end: Option<i64>,
    pub total_episodes_in_torrent: usize,
    pub selected_episodes_count: usize,
    pub completed_episodes_count: usize,
    pub paused_episodes: Vec<i64>,
    pub active_episodes: Vec<i64>,
    pub next_priority_episode: Option<i64>,
    pub next_priority_season: Option<i64>,
    pub episode_progress: Vec<QbitEpisodeProgress>,
}

#[derive(Debug, Deserialize)]
struct RawQbitTorrentInfo {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    progress: f64,
    #[serde(default)]
    dlspeed: i64,
    #[serde(default)]
    upspeed: i64,
    #[serde(default)]
    eta: i64,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    num_seeds: i64,
    #[serde(default)]
    num_leechs: i64,
    #[serde(default)]
    save_path: String,
    #[serde(default)]
    f_l_piece_prio: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawQbitTorrentFile {
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub progress: f64,
    #[serde(default)]
    pub priority: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorrentFileRole {
    Episode { season: i64, episode: i64 },
    Movie { number: i64 },
    Extra,
}

#[derive(Debug, Clone)]
pub struct ClassifiedTorrentFile {
    pub index: usize,
    pub rel_name: String,
    pub role: TorrentFileRole,
    pub is_video: bool,
    pub size: i64,
    pub progress: f64,
    pub priority: i32,
}

static QBIT_SID_COOKIE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn qbit_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Sanitize an anime series title into a safe, portable Windows/POSIX directory name.
pub fn sanitize_save_folder_name(raw_title: &str) -> String {
    let mut cleaned = String::with_capacity(raw_title.len());
    for ch in raw_title.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let collapsed = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();

    let base = if collapsed.is_empty() {
        "Anime".to_string()
    } else {
        collapsed
    };

    let upper = base.to_ascii_uppercase();
    let stem_upper = upper.split('.').next().unwrap_or(&upper);
    let is_win_reserved = matches!(
        stem_upper,
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if is_win_reserved {
        format!("{base}_")
    } else {
        base
    }
}

pub fn build_series_save_path(library_root: &Path, series_title: &str) -> PathBuf {
    library_root.join(sanitize_save_folder_name(series_title))
}

/// Locate `qbittorrent.exe` (or `qbittorrent` on Unix) via custom pref, standard Program Files, registry, or PATH.
pub fn detect_qbit_exe(conn: Option<&Connection>) -> Option<PathBuf> {
    if let Some(c) = conn {
        if let Ok(Some(custom)) = db::get_setting(c, "pref.qbit_exe_path") {
            let p = PathBuf::from(custom.trim());
            if p.is_file() {
                return Some(p);
            }
        }
    }

    #[cfg(windows)]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\qBittorrent\qbittorrent.exe"),
            PathBuf::from(r"C:\Program Files (x86)\qBittorrent\qbittorrent.exe"),
        ];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(&local).join(r"Programs\qBittorrent\qbittorrent.exe"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(PathBuf::from(&profile).join(r"scoop\apps\qbittorrent\current\qbittorrent.exe"));
        }
        for c in candidates {
            if c.is_file() {
                return Some(c);
            }
        }

        // Check Windows Registry App Paths
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        use winreg::RegKey;
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(k) = RegKey::predef(hive)
                .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\qbittorrent.exe", KEY_READ)
            {
                if let Ok(val) = k.get_value::<String, _>("") {
                    let clean = val.trim().trim_matches('"');
                    let pb = PathBuf::from(clean);
                    if pb.is_file() {
                        return Some(pb);
                    }
                }
            }
        }
    }

    let bin = if cfg!(windows) { "qbittorrent.exe" } else { "qbittorrent" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(bin);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    #[cfg(windows)]
    {
        // Check common secondary drives (`D:\`, `E:\`) just in case qBittorrent was installed off C:
        for drive in ["D:", "E:"] {
            for sub in [r"Program Files\qBittorrent\qbittorrent.exe", r"qBittorrent\qbittorrent.exe", r"Apps\qBittorrent\qbittorrent.exe"] {
                let p = PathBuf::from(format!(r"{drive}\{sub}"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    None
}

pub fn resolve_qbit_ini_path_for_exe(exe_opt: Option<&Path>) -> Option<PathBuf> {
    // Portable / Scoop installs store config in `<qbit_dir>/profile/qBittorrent/config/qBittorrent.ini`
    if let Some(exe) = exe_opt {
        if let Some(dir) = exe.parent() {
            let portable_profile = dir.join("profile");
            let portable_ini = portable_profile
                .join("qBittorrent")
                .join("config")
                .join(if cfg!(all(unix, not(target_os = "macos"))) {
                    "qBittorrent.conf"
                } else {
                    "qBittorrent.ini"
                });
            if portable_ini.is_file() || portable_profile.is_dir() {
                return Some(portable_ini);
            }
        }
    }

    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(|p| PathBuf::from(p).join("qBittorrent").join("qBittorrent.ini"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".config").join("qBittorrent").join("qBittorrent.ini"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|c| c.join("qBittorrent").join("qBittorrent.conf"))
    }
}

pub fn resolve_qbit_ini_path() -> Option<PathBuf> {
    resolve_qbit_ini_path_for_exe(None)
}

/// Read `WebUI\Port` from an existing `qBittorrent.ini` if present.
pub fn read_existing_webui_port(existing: &str) -> Option<u16> {
    let mut in_prefs = false;
    for line in existing.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_prefs = t.eq_ignore_ascii_case("[Preferences]");
            continue;
        }
        if in_prefs {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(r"WebUI\Port") {
                    if let Ok(p) = v.trim().parse::<u16>() {
                        if p > 0 {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }
    None
}

fn is_local_port_free(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(90)).is_ok() {
        return false;
    }
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
        && std::net::TcpListener::bind(("0.0.0.0", port)).is_ok()
}

// ---------------------------------------------------------------------------
// Pure-Rust FIPS 180-4 SHA-512 + PBKDF2-HMAC-SHA512 for qBittorrent v4.6+/v5.x
// `WebUI\Password_PBKDF2="@ByteArray(<salt_b64>:<derived_64b_b64>)"`
// ---------------------------------------------------------------------------

fn sha512_digest(data: &[u8]) -> [u8; 64] {
    const H_INIT: [u64; 8] = [
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    ];
    const K: [u64; 80] = [
        0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
        0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
        0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
        0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
        0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
        0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
        0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
        0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
        0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
        0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
        0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
        0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
        0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
        0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
    ];

    let mut h = H_INIT;
    let bit_len = (data.len() as u128) * 8;
    let mut padded = Vec::with_capacity(((data.len() + 17 + 127) / 128) * 128);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 128) != 112 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u64; 80];
    for chunk in padded.chunks_exact(128) {
        for i in 0..16 {
            let off = i * 8;
            w[i] = u64::from_be_bytes([
                chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3],
                chunk[off + 4], chunk[off + 5], chunk[off + 6], chunk[off + 7],
            ]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 64];
    for (i, word) in h.iter().enumerate() {
        out[i * 8..(i + 1) * 8].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha512(key: &[u8], msg: &[u8]) -> [u8; 64] {
    let mut k_block = [0u8; 128];
    if key.len() > 128 {
        let hashed = sha512_digest(key);
        k_block[..64].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 128];
    let mut opad = [0x5cu8; 128];
    for i in 0..128 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Vec::with_capacity(128 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let inner_hash = sha512_digest(&inner);

    let mut outer = [0u8; 192];
    outer[..128].copy_from_slice(&opad);
    outer[128..].copy_from_slice(&inner_hash);
    sha512_digest(&outer)
}

fn b64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Format a qBittorrent v4.2+/v5.x `WebUI\Password_PBKDF2` value (`PBKDF2-HMAC-SHA512`, 100,000 rounds, 16B salt, 64B key).
pub fn format_qbit_password_pbkdf2(password: &str, salt_16: &[u8; 16]) -> String {
    let mut salt_and_idx = [0u8; 20];
    salt_and_idx[..16].copy_from_slice(salt_16);
    salt_and_idx[16..].copy_from_slice(&1u32.to_be_bytes());

    let pw_bytes = password.as_bytes();
    let mut u = hmac_sha512(pw_bytes, &salt_and_idx);
    let mut derived = u;
    for _ in 1..100_000 {
        u = hmac_sha512(pw_bytes, &u);
        for j in 0..64 {
            derived[j] ^= u[j];
        }
    }
    format!("\"@ByteArray({}:{})\"", b64_encode(salt_16), b64_encode(&derived))
}

fn ini_has_nonempty_pbkdf2(existing: &str) -> bool {
    let mut in_prefs = false;
    for line in existing.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_prefs = t.eq_ignore_ascii_case("[Preferences]");
            continue;
        }
        if in_prefs {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(r"WebUI\Password_PBKDF2") {
                    let val = v.trim().trim_matches('"');
                    if val.starts_with("@ByteArray(") && val.contains(':') && val.len() > 30 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn pick_usable_webui_port(requested: u16, existing_ini: &str) -> u16 {
    if let Some(existing_port) = read_existing_webui_port(existing_ini) {
        if is_local_port_free(existing_port) {
            return existing_port;
        }
    }
    if is_local_port_free(requested) {
        return requested;
    }
    for candidate in [18080u16, 8088, 8090, 28080] {
        if is_local_port_free(candidate) {
            return candidate;
        }
    }
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(requested)
}

/// Non-destructively patch `[Preferences]` (and `[LegalNotice]`) in `qBittorrent.ini` so WebUI listens
/// on `127.0.0.1:<port>` with `LocalHostAuth=false`. If `new_pbkdf2` is provided (when no password hash
/// existed yet, required by qBittorrent v4.6.1+/v5.x!), injects `WebUI\Username=admin` + `WebUI\Password_PBKDF2`.
pub fn patch_qbit_ini_content(existing: &str, port: u16) -> String {
    patch_qbit_ini_content_with_auth(existing, port, None)
}

pub fn patch_qbit_ini_content_with_auth(
    existing: &str,
    port: u16,
    new_pbkdf2: Option<&str>,
) -> String {
    let mut desired: Vec<(&str, String)> = vec![
        (r"WebUI\Enabled", "true".to_string()),
        (r"WebUI\Address", "127.0.0.1".to_string()),
        (r"WebUI\Port", port.to_string()),
        (r"WebUI\LocalHostAuth", "false".to_string()),
        (r"WebUI\AuthSubnetWhitelistEnabled", "true".to_string()),
        (r"WebUI\AuthSubnetWhitelist", "127.0.0.1/32".to_string()),
        (r"WebUI\HostHeaderValidation", "false".to_string()),
        (r"WebUI\CSRFProtection", "false".to_string()),
        (r"WebUI\HTTPS\Enabled", "false".to_string()),
    ];
    if let Some(pbkdf2_val) = new_pbkdf2 {
        desired.push((r"WebUI\Username", "admin".to_string()));
        desired.push((r"WebUI\Password_PBKDF2", pbkdf2_val.to_string()));
    }

    let line_ending = if existing.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out_lines: Vec<String> = Vec::new();
    let mut in_preferences = false;
    let mut saw_preferences = false;
    let mut in_legal = false;
    let mut saw_legal = false;
    let mut saw_legal_accepted = false;
    let mut written_keys: std::collections::HashSet<String> = std::collections::HashSet::new();

    for raw_line in existing.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_preferences {
                for (k, v) in &desired {
                    if !written_keys.contains(&k.to_ascii_lowercase()) {
                        out_lines.push(format!("{k}={v}"));
                        written_keys.insert(k.to_ascii_lowercase());
                    }
                }
            }
            if in_legal && !saw_legal_accepted {
                out_lines.push("Accepted=true".to_string());
                saw_legal_accepted = true;
            }
            in_preferences = trimmed.eq_ignore_ascii_case("[Preferences]");
            in_legal = trimmed.eq_ignore_ascii_case("[LegalNotice]");
            if in_preferences {
                saw_preferences = true;
            }
            if in_legal {
                saw_legal = true;
            }
            out_lines.push(raw_line.to_string());
            continue;
        }

        if in_legal {
            if let Some((k_part, _)) = trimmed.split_once('=') {
                if k_part.trim().eq_ignore_ascii_case("Accepted") {
                    out_lines.push("Accepted=true".to_string());
                    saw_legal_accepted = true;
                    continue;
                }
            }
        }

        if in_preferences {
            if let Some((k_part, _)) = trimmed.split_once('=') {
                let key_clean = k_part.trim();
                if let Some((canonical_k, val)) = desired
                    .iter()
                    .find(|(dk, _)| dk.eq_ignore_ascii_case(key_clean))
                {
                    out_lines.push(format!("{canonical_k}={val}"));
                    written_keys.insert(canonical_k.to_ascii_lowercase());
                    continue;
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    if in_legal && !saw_legal_accepted {
        out_lines.push("Accepted=true".to_string());
    }
    if !saw_legal {
        let mut legal_header = vec!["[LegalNotice]".to_string(), "Accepted=true".to_string()];
        if !out_lines.is_empty() {
            legal_header.push(String::new());
        }
        legal_header.extend(out_lines);
        out_lines = legal_header;
    }

    if !saw_preferences {
        if !out_lines.is_empty() && !out_lines.last().unwrap().is_empty() {
            out_lines.push(String::new());
        }
        out_lines.push("[Preferences]".to_string());
        for (k, v) in &desired {
            out_lines.push(format!("{k}={v}"));
        }
    } else if in_preferences {
        for (k, v) in &desired {
            if !written_keys.contains(&k.to_ascii_lowercase()) {
                out_lines.push(format!("{k}={v}"));
            }
        }
    }

    let mut joined = out_lines.join(line_ending);
    joined.push_str(line_ending);
    joined
}

fn qbit_base_url(conn: &Connection) -> String {
    if let Ok(Some(saved)) = db::get_setting(conn, "pref.qbit_url") {
        let clean = saved.trim().trim_end_matches('/').to_string();
        if !clean.is_empty() && clean != "http://127.0.0.1:8080" {
            return clean;
        }
    }
    // If qBittorrent.ini already specifies a custom WebUI\Port (e.g. 8090), respect it automatically
    let exe_opt = detect_qbit_exe(Some(conn));
    if let Some(ini_path) = resolve_qbit_ini_path_for_exe(exe_opt.as_deref()) {
        if let Ok(text) = std::fs::read_to_string(&ini_path) {
            if let Some(port) = read_existing_webui_port(&text) {
                return format!("http://127.0.0.1:{port}");
            }
        }
    }
    "http://127.0.0.1:8080".to_string()
}

fn qbit_credentials(conn: &Connection) -> (String, String, bool) {
    let u = db::get_setting(conn, "pref.qbit_username")
        .ok()
        .flatten()
        .unwrap_or_default();
    let p = db::get_setting(conn, "pref.qbit_password")
        .ok()
        .flatten()
        .unwrap_or_default();
    let auto_launch = db::get_setting(conn, "pref.qbit_auto_launch")
        .ok()
        .flatten()
        .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    (u, p, auto_launch)
}

/// Check whether `qbittorrent` is currently running.
pub fn is_qbit_process_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("tasklist.exe")
            .args(["/NH", "/FI", "IMAGENAME eq qbittorrent.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
            return s.contains("qbittorrent.exe");
        }
        false
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("pgrep")
            .args(["-x", "qbittorrent"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

/// Stop an already-running qBittorrent instance cleanly before patching `qBittorrent.ini`
/// so qBittorrent does not overwrite our `.ini` changes when exiting.
async fn stop_running_qbit_for_reconfig() {
    if !is_qbit_process_running() {
        return;
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // 1. Try graceful WM_CLOSE first so qBittorrent saves fastresume state cleanly
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/IM", "qbittorrent.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if !is_qbit_process_running() {
                return;
            }
        }

        // 2. If CloseToTray intercepted WM_CLOSE, terminate so `.ini` reload takes effect
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/F", "/IM", "qbittorrent.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if !is_qbit_process_running() {
                break;
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("pkill")
            .args(["-TERM", "-x", "qbittorrent"])
            .output();
        for _ in 0..12 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if !is_qbit_process_running() {
                break;
            }
        }
    }
}

/// Spawn `qbittorrent.exe` with optional CLI arguments using Win32 `SW_SHOWMINNOACTIVE`
/// (zero `cmd.exe` wrapper, so paths like `C:\Program Files\qBittorrent\qbittorrent.exe` never break on spaces).
fn spawn_qbit_process(exe: &Path, args: &[String]) -> Result<()> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        #[repr(C)]
        struct StartupInfoW {
            cb: u32,
            lp_reserved: *mut u16,
            lp_desktop: *mut u16,
            lp_title: *mut u16,
            dw_x: u32,
            dw_y: u32,
            dw_x_size: u32,
            dw_y_size: u32,
            dw_x_count_chars: u32,
            dw_y_count_chars: u32,
            dw_fill_attribute: u32,
            dw_flags: u32,
            w_show_window: u16,
            cb_reserved2: u16,
            lp_reserved2: *mut u8,
            h_std_input: isize,
            h_std_output: isize,
            h_std_error: isize,
        }

        #[repr(C)]
        struct ProcessInformation {
            h_process: isize,
            h_thread: isize,
            dw_process_id: u32,
            dw_thread_id: u32,
        }

        extern "system" {
            fn CreateProcessW(
                lpApplicationName: *const u16,
                lpCommandLine: *mut u16,
                lpProcessAttributes: *const std::ffi::c_void,
                lpThreadAttributes: *const std::ffi::c_void,
                bInheritHandles: i32,
                dwCreationFlags: u32,
                lpEnvironment: *const std::ffi::c_void,
                lpCurrentDirectory: *const u16,
                lpStartupInfo: *const StartupInfoW,
                lpProcessInformation: *mut ProcessInformation,
            ) -> i32;
            fn CloseHandle(hObject: isize) -> i32;
        }

        fn quote_win32_arg(arg: &str) -> String {
            if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
                return arg.to_string();
            }
            let mut out = String::from("\"");
            let mut backslashes = 0usize;
            for ch in arg.chars() {
                if ch == '\\' {
                    backslashes += 1;
                } else if ch == '"' {
                    for _ in 0..(backslashes * 2 + 1) {
                        out.push('\\');
                    }
                    out.push('"');
                    backslashes = 0;
                } else {
                    for _ in 0..backslashes {
                        out.push('\\');
                    }
                    backslashes = 0;
                    out.push(ch);
                }
            }
            for _ in 0..(backslashes * 2) {
                out.push('\\');
            }
            out.push('"');
            out
        }

        let exe_str = exe.to_string_lossy();
        let mut cmd_line = quote_win32_arg(&exe_str);
        for a in args {
            cmd_line.push(' ');
            cmd_line.push_str(&quote_win32_arg(a));
        }

        let app_wide: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut cmd_wide: Vec<u16> = OsStr::new(&cmd_line)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        const STARTF_USESHOWWINDOW: u32 = 0x0000_0001;
        const SW_SHOWMINNOACTIVE: u16 = 7;

        let si = StartupInfoW {
            cb: std::mem::size_of::<StartupInfoW>() as u32,
            lp_reserved: std::ptr::null_mut(),
            lp_desktop: std::ptr::null_mut(),
            lp_title: std::ptr::null_mut(),
            dw_x: 0,
            dw_y: 0,
            dw_x_size: 0,
            dw_y_size: 0,
            dw_x_count_chars: 0,
            dw_y_count_chars: 0,
            dw_fill_attribute: 0,
            dw_flags: STARTF_USESHOWWINDOW,
            w_show_window: SW_SHOWMINNOACTIVE,
            cb_reserved2: 0,
            lp_reserved2: std::ptr::null_mut(),
            h_std_input: 0,
            h_std_output: 0,
            h_std_error: 0,
        };
        let mut pi = ProcessInformation {
            h_process: 0,
            h_thread: 0,
            dw_process_id: 0,
            dw_thread_id: 0,
        };

        let ok = unsafe {
            CreateProcessW(
                app_wide.as_ptr(),
                cmd_wide.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                std::ptr::null(),
                std::ptr::null(),
                &si,
                &mut pi,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            bail!("Failed to launch {}: {err}", exe.display());
        }
        unsafe {
            if pi.h_thread != 0 {
                CloseHandle(pi.h_thread);
            }
            if pi.h_process != 0 {
                CloseHandle(pi.h_process);
            }
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(exe)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .with_context(|| format!("Failed to launch {}", exe.display()))?;
        Ok(())
    }
}

/// Launch `qbittorrent.exe` minimized/background without stealing window focus.
pub fn launch_qbit_minimized(exe: &Path) -> Result<()> {
    spawn_qbit_process(exe, &[])
}

async fn login_if_needed(base_url: &str, username: &str, password: &str) -> Result<Option<String>> {
    if username.trim().is_empty() && password.is_empty() {
        return Ok(None);
    }
    let resp = qbit_http()
        .post(format!("{base_url}/api/v2/auth/login"))
        .header("Referer", base_url)
        .header("Origin", base_url)
        .form(&[("username", username), ("password", password)])
        .send()
        .await?;
    if !resp.status().is_success() {
        bail!("qBittorrent login failed with HTTP {}", resp.status());
    }
    for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(sid_part) = s.split(';').next() {
                let trimmed = sid_part.trim();
                // Support both classic `SID=` and qBittorrent v5.2+ `QBT_SID_<port>=` session cookies!
                if trimmed.starts_with("SID=") || trimmed.starts_with("QBT_SID") {
                    let cookie = trimmed.to_string();
                    let mtx = QBIT_SID_COOKIE.get_or_init(|| Mutex::new(None));
                    *mtx.lock().unwrap_or_else(|e| e.into_inner()) = Some(cookie.clone());
                    return Ok(Some(cookie));
                }
            }
        }
    }
    Ok(None)
}

fn attach_qbit_headers(
    req: reqwest::RequestBuilder,
    base_url: &str,
) -> reqwest::RequestBuilder {
    let mut r = req.header("Referer", base_url).header("Origin", base_url);
    if let Some(mtx) = QBIT_SID_COOKIE.get() {
        if let Some(ref sid) = *mtx.lock().unwrap_or_else(|e| e.into_inner()) {
            r = r.header(reqwest::header::COOKIE, sid);
        }
    }
    r
}

pub async fn get_status(st: &AppState) -> QbitStatus {
    let (base_url, username, password, exe_opt) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, _) = qbit_credentials(&conn);
        let exe = detect_qbit_exe(Some(&conn));
        (base, u, p, exe)
    };
    let ini_path = resolve_qbit_ini_path_for_exe(exe_opt.as_deref())
        .map(|p| p.to_string_lossy().to_string());

    let ver_url = format!("{base_url}/api/v2/app/version");
    let mut resp_res = attach_qbit_headers(qbit_http().get(&ver_url), &base_url)
        .timeout(Duration::from_millis(1200))
        .send()
        .await;

    if let Ok(ref resp) = resp_res {
        if resp.status() == reqwest::StatusCode::FORBIDDEN && (!username.is_empty() || !password.is_empty()) {
            if login_if_needed(&base_url, &username, &password).await.is_ok() {
                resp_res = attach_qbit_headers(qbit_http().get(&ver_url), &base_url)
                    .timeout(Duration::from_millis(1200))
                    .send()
                    .await;
            }
        }
    }

    let (reachable, auth_required, version) = match resp_res {
        Ok(resp) if resp.status().is_success() => {
            let v = resp.text().await.ok().map(|s| s.trim().to_string());
            (true, false, v)
        }
        Ok(resp) if resp.status() == reqwest::StatusCode::FORBIDDEN || resp.status() == reqwest::StatusCode::UNAUTHORIZED => {
            (true, true, None)
        }
        _ => (false, false, None),
    };

    QbitStatus {
        installed: exe_opt.is_some(),
        exe_path: exe_opt.map(|p| p.to_string_lossy().to_string()),
        reachable,
        version,
        webui_url: base_url,
        auth_required,
        ini_path,
    }
}

/// 1-click zero-setup configuration: stops any running qBittorrent instance cleanly so `.ini` isn't overwritten,
/// patches `qBittorrent.ini` (`127.0.0.1:<port>`, `LocalHostAuth=false`), and relaunches qBittorrent minimized.
pub async fn configure_qbit_webui_localhost(st: &AppState, port: u16) -> Result<QbitStatus> {
    let cur = get_status(st).await;
    if cur.reachable && !cur.auth_required {
        return Ok(cur);
    }

    let exe_opt = detect_qbit_exe(Some(&st.db_read()));
    let ini_path = resolve_qbit_ini_path_for_exe(exe_opt.as_deref())
        .ok_or_else(|| anyhow!("Could not determine qBittorrent configuration directory"))?;

    // Stop any running qBittorrent process FIRST so it flushes state and cannot overwrite our `.ini` edit!
    stop_running_qbit_for_reconfig().await;

    // Remove any orphaned qBittorrent `lockfile` left behind by an unclean exit
    if let Some(cfg_dir) = ini_path.parent() {
        let _ = std::fs::remove_file(cfg_dir.join("lockfile"));
    }

    let existing = if ini_path.is_file() {
        std::fs::read_to_string(&ini_path).unwrap_or_default()
    } else {
        String::new()
    };
    let chosen_port = pick_usable_webui_port(port, &existing);

    // qBittorrent v4.6.1+ / v5.x requires a valid `WebUI\Password_PBKDF2` hash in `[Preferences]` to initialize WebUI cleanly!
    // Only generate one if the user hasn't set a WebUI password yet — never overwrite an existing user password!
    let generated_creds: Option<(String, String)> = if !ini_has_nonempty_pbkdf2(&existing) {
        let raw_pw = format!("kyomi-{}", db::random_hex_token(8));
        let salt_hex = db::random_hex_token(16);
        let mut salt = [0u8; 16];
        for (i, b) in salt.iter_mut().enumerate() {
            *b = u8::from_str_radix(&salt_hex[i * 2..i * 2 + 2], 16).unwrap_or(0x42);
        }
        let pbkdf2_str = format_qbit_password_pbkdf2(&raw_pw, &salt);
        Some((raw_pw, pbkdf2_str))
    } else {
        None
    };

    let patched = patch_qbit_ini_content_with_auth(
        &existing,
        chosen_port,
        generated_creds.as_ref().map(|(_, hash)| hash.as_str()),
    );
    if let Some(parent) = ini_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&ini_path, patched.as_bytes())
        .with_context(|| format!("Failed writing {}", ini_path.display()))?;

    // On Windows, if `%LOCALAPPDATA%\qBittorrent\qBittorrent.ini` also exists alongside `%APPDATA%`, keep it in sync too
    #[cfg(windows)]
    if let Some(local_appdata) = std::env::var_os("LOCALAPPDATA") {
        let alt_dir = PathBuf::from(local_appdata).join("qBittorrent");
        let _ = std::fs::remove_file(alt_dir.join("lockfile"));
        for fname in ["qBittorrent.ini", "qBittorrent.conf"] {
            let alt_ini = alt_dir.join(fname);
            if alt_ini != ini_path && alt_ini.is_file() {
                let alt_existing = std::fs::read_to_string(&alt_ini).unwrap_or_default();
                let alt_patched = patch_qbit_ini_content_with_auth(
                    &alt_existing,
                    chosen_port,
                    if !ini_has_nonempty_pbkdf2(&alt_existing) {
                        generated_creds.as_ref().map(|(_, h)| h.as_str())
                    } else {
                        None
                    },
                );
                let _ = std::fs::write(&alt_ini, alt_patched.as_bytes());
            }
        }
    }

    let target_url = format!("http://127.0.0.1:{chosen_port}");
    {
        let conn = st.db();
        db::set_setting(&conn, "pref.qbit_url", &target_url)?;
        if let Some((ref raw_pw, _)) = generated_creds {
            db::set_setting(&conn, "pref.qbit_username", "admin")?;
            db::set_setting(&conn, "pref.qbit_password", raw_pw)?;
        }
    }
    crate::backup::mark_dirty();

    if let Some(exe) = exe_opt {
        launch_qbit_minimized(&exe)?;
        let mut saw_auth_required: Option<QbitStatus> = None;
        for _ in 0..35 {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let st_now = get_status(st).await;
            if st_now.reachable && !st_now.auth_required {
                return Ok(st_now);
            }
            if st_now.reachable && st_now.auth_required {
                saw_auth_required = Some(st_now);
            }
        }
        if let Some(auth_st) = saw_auth_required {
            bail!(
                "qBittorrent WebUI is running at {}, but requires your existing qBittorrent WebUI username & password. Enter them below and click Save, or open 'Set Up Manually'.",
                auth_st.webui_url
            );
        }
        bail!(
            "Patched {} and launched qBittorrent, but WebUI at {} did not respond within 14s. Click 'Set Up Manually' below for the 30-second manual WebUI steps.",
            ini_path.display(),
            target_url
        );
    }

    bail!("qBittorrent is not installed (or could not be found). Install qBittorrent or click 'Locate qbittorrent.exe' below.")
}

pub async fn ensure_qbit_running(st: &AppState) -> Result<String> {
    let status = get_status(st).await;
    if status.reachable && !status.auth_required {
        return Ok(status.webui_url);
    }

    let (base_url, username, password, auto_launch, exe_opt) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, al) = qbit_credentials(&conn);
        let exe = detect_qbit_exe(Some(&conn));
        (base, u, p, al, exe)
    };

    if status.reachable && status.auth_required {
        login_if_needed(&base_url, &username, &password).await?;
        return Ok(base_url);
    }

    if !auto_launch {
        bail!("qBittorrent WebUI is not reachable at {base_url}. Launch qBittorrent or enable Auto-Launch in Settings → Downloader.");
    }

    let exe = exe_opt.ok_or_else(|| {
        anyhow!("qBittorrent is not installed or could not be found. Install qBittorrent or set its path in Settings → Downloader.")
    })?;

    if is_qbit_process_running() {
        // qBittorrent is already open in the tray, so re-spawning without args won't enable WebUI.
        // Only wait briefly in case it is mid-startup with WebUI enabled; otherwise fail fast to CLI handoff!
        let webui_enabled_in_ini = resolve_qbit_ini_path_for_exe(Some(&exe))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.lines().any(|l| l.trim().eq_ignore_ascii_case(r"WebUI\Enabled=true")))
            .unwrap_or(false);
        if webui_enabled_in_ini {
            for _ in 0..6 {
                tokio::time::sleep(Duration::from_millis(350)).await;
                let cur = get_status(st).await;
                if cur.reachable {
                    if cur.auth_required {
                        login_if_needed(&cur.webui_url, &username, &password).await?;
                    }
                    return Ok(cur.webui_url);
                }
            }
        }
        bail!(
            "qBittorrent is running with WebUI disabled at {base_url}. Click '1-Click Auto-Configure' in Settings → Downloader."
        );
    }

    // qBittorrent isn't running yet: if WebUI isn't enabled or lacks a PBKDF2 hash in qBittorrent.ini, auto-enable localhost WebUI before launching!
    if let Some(ini_path) = resolve_qbit_ini_path_for_exe(Some(&exe)) {
        if let Some(cfg_dir) = ini_path.parent() {
            let _ = std::fs::remove_file(cfg_dir.join("lockfile"));
        }
        let existing = std::fs::read_to_string(&ini_path).unwrap_or_default();
        let already_enabled = existing
            .lines()
            .any(|l| l.trim().eq_ignore_ascii_case(r"WebUI\Enabled=true"));
        let has_pbkdf2 = ini_has_nonempty_pbkdf2(&existing);
        if !already_enabled || !has_pbkdf2 {
            let req_port = reqwest::Url::parse(&base_url)
                .ok()
                .and_then(|u| u.port())
                .unwrap_or(8080);
            let chosen = pick_usable_webui_port(req_port, &existing);
            let gen_creds = if !has_pbkdf2 {
                let raw_pw = format!("kyomi-{}", db::random_hex_token(8));
                let salt_hex = db::random_hex_token(16);
                let mut salt = [0u8; 16];
                for (i, b) in salt.iter_mut().enumerate() {
                    *b = u8::from_str_radix(&salt_hex[i * 2..i * 2 + 2], 16).unwrap_or(0x42);
                }
                let hash = format_qbit_password_pbkdf2(&raw_pw, &salt);
                Some((raw_pw, hash))
            } else {
                None
            };
            let patched = patch_qbit_ini_content_with_auth(
                &existing,
                chosen,
                gen_creds.as_ref().map(|(_, h)| h.as_str()),
            );
            if let Some(parent) = ini_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&ini_path, patched.as_bytes());
            let updated_url = format!("http://127.0.0.1:{chosen}");
            let conn = st.db();
            let _ = db::set_setting(&conn, "pref.qbit_url", &updated_url);
            if let Some((ref pw, _)) = gen_creds {
                let _ = db::set_setting(&conn, "pref.qbit_username", "admin");
                let _ = db::set_setting(&conn, "pref.qbit_password", pw);
            }
        }
    }

    launch_qbit_minimized(&exe)?;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let cur = get_status(st).await;
        if cur.reachable {
            if cur.auth_required {
                login_if_needed(&cur.webui_url, &username, &password).await?;
            }
            return Ok(cur.webui_url);
        }
    }

    bail!("Launched qBittorrent, but WebUI at {base_url} did not respond in time. Click '1-Click Auto-Configure' in Settings → Downloader.")
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDownloadReq {
    pub anilist_id: i64,
    pub ep_key: Option<String>,
    pub title: String,
    pub magnet_or_url: String,
    #[serde(default)]
    pub fallback_magnet: Option<String>,
    pub info_hash: Option<String>,
    pub library_id: Option<i64>,
    pub custom_save_folder: Option<String>,
    /// `"all"` (default) or `"range"` for partial episode selection on batch torrents.
    #[serde(default)]
    pub batch_mode: Option<String>,
    /// Anchor starting episode (or range start when `batch_mode == "range"`).
    #[serde(default)]
    pub ep_start: Option<i64>,
    /// Inclusive range end when `batch_mode == "range"`.
    #[serde(default)]
    pub ep_end: Option<i64>,
    /// Optional explicit list of episode numbers to download.
    #[serde(default)]
    pub selected_episodes: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpandBatchReq {
    pub anilist_id: i64,
    #[serde(default)]
    pub info_hash: Option<String>,
    /// `"next_n"` | `"all_remaining"` | `"episodes"`
    pub mode: String,
    #[serde(default)]
    pub count: Option<usize>,
    #[serde(default)]
    pub episodes: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpandBatchReport {
    pub info_hash: String,
    pub unpaused_episodes: Vec<i64>,
    pub prioritized_episode: Option<i64>,
    pub batch_mode: String,
}

enum ResolvedTorrentInput {
    TorrentBytes(Vec<u8>),
    MagnetOrUrl(String),
}

/// Resolve an indexer download URL into either raw `.torrent` file bytes or a `magnet:?` URI.
/// Handles Torznab `301/302 Location: magnet:?...` redirects without failing on non-HTTP redirect schemes!
async fn resolve_torrent_input(primary: &str, fallback_magnet: Option<&str>) -> ResolvedTorrentInput {
    let trimmed = primary.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return ResolvedTorrentInput::MagnetOrUrl(trimmed.to_string());
    }

    let no_redir_client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Kyomi/1.0")
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut current_url = trimmed.to_string();
    for _ in 0..6 {
        let Ok(resp) = no_redir_client.get(&current_url).send().await else {
            break;
        };
        let status = resp.status();
        if status.is_redirection() {
            if let Some(loc) = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()) {
                let loc_trimmed = loc.trim();
                if loc_trimmed.to_ascii_lowercase().starts_with("magnet:?") {
                    return ResolvedTorrentInput::MagnetOrUrl(loc_trimmed.to_string());
                }
                if let Ok(joined) = reqwest::Url::parse(&current_url).and_then(|u| u.join(loc_trimmed)) {
                    current_url = joined.to_string();
                    continue;
                }
            }
            break;
        }
        if status.is_success() {
            if let Ok(bytes) = resp.bytes().await {
                // Valid bencoded `.torrent` files always start with `d` (dictionary)
                if bytes.first() == Some(&b'd') {
                    return ResolvedTorrentInput::TorrentBytes(bytes.to_vec());
                }
                if let Ok(as_text) = std::str::from_utf8(&bytes) {
                    let t = as_text.trim();
                    if t.to_ascii_lowercase().starts_with("magnet:?") {
                        return ResolvedTorrentInput::MagnetOrUrl(t.to_string());
                    }
                }
            }
        }
        break;
    }

    if let Some(m) = fallback_magnet.map(str::trim).filter(|m| !m.is_empty()) {
        return ResolvedTorrentInput::MagnetOrUrl(m.to_string());
    }
    ResolvedTorrentInput::MagnetOrUrl(trimmed.to_string())
}

/// Build an RFC 7578 `multipart/form-data` payload uploading raw `.torrent` bytes to `/api/v2/torrents/add`.
/// Intentionally omits `category` because qBittorrent rejects `/torrents/add` with `"Fails."` when a category isn't pre-created!
pub fn build_qbit_add_multipart(torrent_bytes: &[u8], save_path: &str) -> (String, Vec<u8>) {
    let boundary = format!("----KyomiQbitForm{}", db::random_hex_token(8));
    let mut body = Vec::with_capacity(torrent_bytes.len() + 512);

    let mut write_field = |name: &str, val: &str| {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n").as_bytes(),
        );
    };

    write_field("savepath", save_path);
    write_field("tags", "kyomi");
    write_field("autoTMM", "false");
    write_field("firstLastPiecePrio", "true");

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"torrents\"; filename=\"release.torrent\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: application/x-bittorrent\r\n\r\n");
    body.extend_from_slice(torrent_bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn queue_via_qbit_cli(
    st: &AppState,
    resolved: &ResolvedTorrentInput,
    save_path_str: &str,
) -> Result<()> {
    let exe = detect_qbit_exe(Some(&st.db_read())).ok_or_else(|| {
        anyhow!("qBittorrent executable not found. Install qBittorrent or locate qbittorrent.exe in Settings → Downloader.")
    })?;

    let target_arg = match resolved {
        ResolvedTorrentInput::TorrentBytes(bytes) => {
            let tmp_dir = st.data_dir.join("tmp_torrents");
            std::fs::create_dir_all(&tmp_dir)?;
            let tmp_file = tmp_dir.join(format!("kyomi-{}.torrent", db::random_hex_token(8)));
            std::fs::write(&tmp_file, bytes)?;
            tmp_file.to_string_lossy().to_string()
        }
        ResolvedTorrentInput::MagnetOrUrl(u) => u.clone(),
    };

    let cli_args = vec![
        "--skip-dialog=true".to_string(),
        format!("--save-path={save_path_str}"),
        target_arg,
    ];
    spawn_qbit_process(&exe, &cli_args)
}

/// Queue a magnet or `.torrent` URL in qBittorrent directly into `<LibraryRoot>/<Sanitized Show Title>/`
/// with `tags=kyomi` and `autoTMM=false`, falling back to direct `qbittorrent.exe` CLI handoff if WebUI is unavailable!
pub async fn add_download(st: &AppState, req: AddDownloadReq) -> Result<String> {
    let raw_trimmed = req.magnet_or_url.trim();
    if raw_trimmed.is_empty() {
        bail!("Empty magnet or torrent URL");
    }

    // Resolve target save path: explicit folder -> existing show folder -> `<LibraryRoot>/<Sanitized Show Title>`
    let save_dir: PathBuf = {
        let conn = st.db_read();
        if let Some(ref custom) = req.custom_save_folder.as_ref().filter(|s| !s.trim().is_empty()) {
            PathBuf::from(custom.trim())
        } else {
            let existing_show_dir: Option<String> = conn
                .query_row(
                    "SELECT g.folder_path FROM match_groups g WHERE g.anilist_id = ?1 AND g.folder_path IS NOT NULL LIMIT 1",
                    [req.anilist_id],
                    |r| r.get(0),
                )
                .ok();
            if let Some(dir) = existing_show_dir {
                PathBuf::from(dir)
            } else {
                let lib_root: String = if let Some(lid) = req.library_id {
                    conn.query_row(
                        "SELECT path FROM library_folders WHERE library_id = ?1 ORDER BY id LIMIT 1",
                        [lid],
                        |r| r.get(0),
                    )
                    .map_err(|_| anyhow!("Selected library has no folders configured."))?
                } else {
                    conn.query_row(
                        "SELECT path FROM library_folders ORDER BY id LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(|_| anyhow!("Add an Anime Library folder first in Settings → Library."))?
                };
                let show_title: String = conn
                    .query_row(
                        "SELECT COALESCE(title_english, title_romaji, title_native) FROM media WHERE anilist_id = ?1",
                        [req.anilist_id],
                        |r| r.get(0),
                    )
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| req.title.clone());
                build_series_save_path(Path::new(&lib_root), &show_title)
            }
        }
    };

    std::fs::create_dir_all(&save_dir)
        .with_context(|| format!("Failed creating target folder {}", save_dir.display()))?;
    let save_path_str = save_dir.to_string_lossy().to_string();

    let resolved = resolve_torrent_input(raw_trimmed, req.fallback_magnet.as_deref()).await;

    let mut handed_off = false;
    let mut webui_err: Option<String> = None;

    match ensure_qbit_running(st).await {
        Ok(base_url) => {
            // Best-effort ensure `kyomi` tag exists on older qBittorrent WebAPI versions
            let _ = attach_qbit_headers(
                qbit_http().post(format!("{base_url}/api/v2/torrents/createTags")),
                &base_url,
            )
            .form(&[("tags", "kyomi")])
            .send()
            .await;

            let add_url = format!("{base_url}/api/v2/torrents/add");
            let send_res = match &resolved {
                ResolvedTorrentInput::TorrentBytes(bytes) => {
                    let (content_type, body) = build_qbit_add_multipart(bytes, &save_path_str);
                    attach_qbit_headers(qbit_http().post(&add_url), &base_url)
                        .header(reqwest::header::CONTENT_TYPE, content_type)
                        .body(body)
                        .send()
                        .await
                }
                ResolvedTorrentInput::MagnetOrUrl(u) => {
                    let form_params = [
                        ("urls", u.as_str()),
                        ("savepath", save_path_str.as_str()),
                        ("tags", "kyomi"),
                        ("autoTMM", "false"),
                        ("firstLastPiecePrio", "true"),
                    ];
                    attach_qbit_headers(qbit_http().post(&add_url), &base_url)
                        .form(&form_params)
                        .send()
                        .await
                }
            };

            match send_res {
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    // Note: qBittorrent returns HTTP 200 with body `"Fails."` when rejecting an add request
                    if status.is_success() && !body.trim().eq_ignore_ascii_case("fails.") {
                        handed_off = true;
                    } else {
                        webui_err = Some(format!("WebUI returned {status} ({})", body.trim()));
                    }
                }
                Err(e) => {
                    webui_err = Some(format!("WebUI request error: {}", e.without_url()));
                }
            }
        }
        Err(e) => {
            webui_err = Some(e.to_string());
        }
    }

    if !handed_off {
        crate::klog!(
            "[kyomi-qbit] WebUI handoff unavailable ({:?}), falling back to native qbittorrent CLI",
            webui_err
        );
        queue_via_qbit_cli(st, &resolved, &save_path_str).with_context(|| {
            format!(
                "Could not hand torrent to qBittorrent via WebUI ({}) or CLI",
                webui_err.unwrap_or_else(|| "unreachable".into())
            )
        })?;
    }

    let hash_key = req
        .info_hash
        .clone()
        .or_else(|| match &resolved {
            ResolvedTorrentInput::MagnetOrUrl(u) => crate::indexers::extract_btih_from_magnet(u),
            ResolvedTorrentInput::TorrentBytes(_) => None,
        })
        .or_else(|| req.fallback_magnet.as_deref().and_then(crate::indexers::extract_btih_from_magnet))
        .unwrap_or_else(|| format!("pending-{}", db::random_hex_token(8)))
        .to_ascii_lowercase();

    let (batch_mode, anchor_ep, ep_end, selected_eps_json) = {
        let conn = st.db_read();
        let default_anchor = next_unwatched_episode_for_media(&conn, req.anilist_id);
        let raw_mode = req
            .batch_mode
            .as_deref()
            .unwrap_or("all")
            .trim()
            .to_ascii_lowercase();
        if raw_mode == "range" {
            let mut set: BTreeSet<i64> = BTreeSet::new();
            if let Some(ref explicit) = req.selected_episodes {
                for &e in explicit {
                    if e >= 1 {
                        set.insert(e);
                    }
                }
            }
            if set.is_empty() {
                let s = req.ep_start.unwrap_or(default_anchor).max(1);
                let e = req.ep_end.unwrap_or(s).max(s);
                for ep in s..=e {
                    set.insert(ep);
                }
            }
            let first_sel = set.iter().next().copied().unwrap_or(default_anchor);
            let last_sel = set.iter().next_back().copied().unwrap_or(first_sel);
            let json_str = serde_json::to_string(&set.into_iter().collect::<Vec<_>>()).ok();
            ("range".to_string(), Some(first_sel), Some(last_sel), json_str)
        } else {
            let anchor = req.ep_start.unwrap_or(default_anchor).max(1);
            ("all".to_string(), Some(anchor), None, None)
        }
    };

    {
        let conn = st.db();
        let _ = conn.execute(
            "INSERT INTO qbit_downloads (info_hash, anilist_id, ep_key, title, save_path, added_at, batch_mode, ep_start, ep_end, selected_eps_json, priorities_applied)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)
             ON CONFLICT(info_hash) DO UPDATE SET
                anilist_id = excluded.anilist_id,
                ep_key = COALESCE(excluded.ep_key, qbit_downloads.ep_key),
                title = excluded.title,
                save_path = excluded.save_path,
                batch_mode = excluded.batch_mode,
                ep_start = excluded.ep_start,
                ep_end = excluded.ep_end,
                selected_eps_json = excluded.selected_eps_json,
                priorities_applied = 0",
            params![
                hash_key,
                req.anilist_id,
                req.ep_key,
                req.title,
                save_path_str,
                now(),
                batch_mode,
                anchor_ep,
                ep_end,
                selected_eps_json
            ],
        );
    }

    // Apply initial smart file priorities immediately (within ~200-600ms for `.torrent` files; magnets apply automatically once metadata resolves)
    if handed_off {
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(160)).await;
            if let Ok((_, applied_any, _)) = reconcile_and_list_downloads(st, false).await {
                if applied_any {
                    break;
                }
            }
        }
    }

    Ok(save_path_str)
}

/// Determine the user's next unwatched episode (`1`-based) for `anilist_id` from local `watch_state` + `anilist_entries`.
pub fn next_unwatched_episode_for_media(conn: &Connection, anilist_id: i64) -> i64 {
    if anilist_id <= 0 {
        return 1;
    }
    let local_max: i64 = conn
        .prepare("SELECT ep_key FROM watch_state WHERE anilist_id = ?1")
        .and_then(|mut s| {
            let rows = s.query_map([anilist_id], |r| r.get::<_, String>(0))?;
            let mut max_ep = 0i64;
            for k in rows.flatten() {
                if let Ok(n) = k.trim().parse::<i64>() {
                    if n > max_ep {
                        max_ep = n;
                    }
                }
            }
            Ok(max_ep)
        })
        .unwrap_or(0);

    let remote_prog: i64 = conn
        .query_row(
            "SELECT progress FROM anilist_entries WHERE anilist_id = ?1",
            [anilist_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let total_eps: Option<i64> = conn
        .query_row(
            "SELECT episodes FROM media WHERE anilist_id = ?1",
            [anilist_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let watched = local_max.max(remote_prog);
    if watched <= 0 {
        return 1;
    }
    if let Some(tot) = total_eps {
        if tot > 0 && watched >= tot {
            return 1;
        }
    }
    watched + 1
}

fn compute_prequel_offset_for_media(conn: &Connection, anilist_id: i64) -> i64 {
    if anilist_id <= 0 {
        return 0;
    }
    let from_eps: Option<i64> = conn
        .query_row(
            "SELECT absolute_number - number FROM episodes
             WHERE anilist_id = ?1 AND is_special = 0 AND absolute_number IS NOT NULL AND absolute_number > number
             ORDER BY number LIMIT 1",
            [anilist_id],
            |r| r.get(0),
        )
        .ok();
    if let Some(off) = from_eps.filter(|&o| o > 0) {
        return off;
    }

    let mut offset = 0i64;
    let mut cur = anilist_id;
    let mut visited = HashSet::new();
    visited.insert(cur);
    while let Ok((pre_id, pre_eps)) = conn.query_row(
        "SELECT r.related_id, COALESCE(m.episodes, r.episodes, 0)
         FROM media_relations r
         LEFT JOIN media m ON m.anilist_id = r.related_id
         WHERE r.anilist_id = ?1 AND r.relation_type = 'PREQUEL'
           AND COALESCE(r.format, '') IN ('TV', 'TV_SHORT', 'ONA')
         LIMIT 1",
        [cur],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    ) {
        if !visited.insert(pre_id) {
            break;
        }
        if pre_eps > 0 {
            offset += pre_eps;
        }
        cur = pre_id;
    }
    offset
}

fn is_extra_or_bonus_dir_segment(seg: &str) -> bool {
    if matches!(
        crate::parser::classify_subfolder(seg),
        Some(crate::parser::SubfolderKind::Extras | crate::parser::SubfolderKind::Specials)
    ) {
        return true;
    }
    let low = seg.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "scans"
            | "scan"
            | "booklet"
            | "booklets"
            | "ost"
            | "soundtrack"
            | "soundtracks"
            | "cd"
            | "cds"
            | "menus"
            | "menu"
            | "bonus"
            | "extras"
            | "extra"
            | "nc"
            | "pv"
            | "cm"
            | "op_ed"
            | "oped"
            | "specials"
            | "ova"
            | "ovas"
    ) || low.starts_with("cd ")
        || low.starts_with("disc ")
        || low.contains("soundtrack")
        || low.contains("booklet")
        || low.contains("scans")
}

fn is_companion_sub_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "srt" | "ass" | "ssa" | "vtt" | "mks" | "sup"
            )
        })
        .unwrap_or(false)
}

/// Read already-cached mainline TV season chain (`Season 1`, `Season 2`, ...) from SQLite without blocking on HTTP.
fn cached_season_chain_from_db(conn: &Connection, base: i64) -> Vec<i64> {
    if base <= 0 {
        return Vec::new();
    }
    let base_format = db::media_lite(conn, base)
        .ok()
        .flatten()
        .and_then(|m| m.format)
        .unwrap_or_default();

    let mut visited: HashSet<i64> = HashSet::new();
    let mut queue: std::collections::VecDeque<i64> = std::collections::VecDeque::new();
    queue.push_back(base);
    visited.insert(base);

    while let Some(cur) = queue.pop_front() {
        if visited.len() > 40 {
            break;
        }
        let Ok(rels) = db::relations(conn, cur) else { continue };
        for r in rels {
            if r.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                continue;
            }
            let is_mainline = matches!(r.relation_type.as_str(), "PREQUEL" | "SEQUEL")
                || (r.relation_type == "SUMMARY" && r.format.as_deref() == Some("MOVIE"));
            if is_mainline && visited.insert(r.related_id) {
                queue.push_back(r.related_id);
            }
        }
    }

    let mut entries = Vec::new();
    for id in &visited {
        if let Ok(Some(m)) = db::media_lite(conn, *id) {
            let fmt = m.format.as_deref().unwrap_or("");
            if matches!(fmt, "TV" | "TV_SHORT" | "ONA") || fmt == base_format {
                let start = m.start_date.unwrap_or_else(|| "9999".into());
                let year = m.season_year.unwrap_or(9999);
                entries.push((*id, start, year));
            }
        }
    }
    entries.sort_by(|a, b| (&a.1, a.2, a.0).cmp(&(&b.1, b.2, b.0)));
    let mut chain: Vec<i64> = entries.into_iter().map(|(id, ..)| id).collect();
    if !chain.contains(&base) {
        chain.insert(0, base);
    }
    chain
}

static WARMED_FRANCHISE_CHAINS: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();

fn spawn_franchise_chain_warmup_once(st: &AppState, base: i64) {
    if base <= 0 {
        return;
    }
    let set = WARMED_FRANCHISE_CHAINS.get_or_init(|| Mutex::new(HashSet::new()));
    let should_spawn = set
        .lock()
        .map(|mut g| g.insert(base))
        .unwrap_or(false);
    if !should_spawn {
        return;
    }
    // Warm sequel metadata via a lightweight async task using Providers + db
    let db_path = st.data_dir.join("kyomi.db");
    tauri::async_runtime::spawn(async move {
        let http_providers = crate::providers::Providers::new();
        let Ok(conn) = db::open(&db_path) else { return };
        let token = db::get_setting(&conn, "anilist.token")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
        let mut visited: HashSet<i64> = HashSet::new();
        let mut queue: std::collections::VecDeque<i64> = std::collections::VecDeque::new();
        queue.push_back(base);
        visited.insert(base);
        while let Some(cur) = queue.pop_front() {
            if visited.len() > 24 {
                break;
            }
            if db::media_lite(&conn, cur).ok().flatten().is_none() {
                if let Ok(m) = http_providers.anilist_media_authed(cur, token.as_deref()).await {
                    let _ = crate::store::upsert_media(&conn, &m);
                }
            }
            if let Ok(rels) = db::relations(&conn, cur) {
                for r in rels {
                    if r.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                        continue;
                    }
                    if matches!(r.relation_type.as_str(), "PREQUEL" | "SEQUEL" | "SUMMARY")
                        && visited.insert(r.related_id)
                    {
                        queue.push_back(r.related_id);
                    }
                }
            }
        }
    });
}

/// Classify raw qBittorrent file entries into season-aware episodes, movies, and non-episode extras.
pub fn classify_torrent_files(
    raw_files: &[RawQbitTorrentFile],
    prequel_offset: i64,
    total_series_episodes: Option<i64>,
) -> Vec<ClassifiedTorrentFile> {
    let mut prelim: Vec<(usize, String, bool, i64, TorrentFileRole, f64, i32)> =
        Vec::with_capacity(raw_files.len());
    let mut unnumbered_videos = 0usize;
    let mut total_non_extra_videos = 0usize;

    for (pos, rf) in raw_files.iter().enumerate() {
        let idx = rf.index.unwrap_or(pos);
        let norm_rel = rf.name.replace('\\', "/");
        let clean_rel = norm_rel.strip_suffix(".!qB").unwrap_or(&norm_rel);
        let rel_path = Path::new(clean_rel);

        let parts: Vec<&str> = clean_rel.split('/').collect();
        let file_name = parts.last().copied().unwrap_or(clean_rel);
        // Ignore top-level torrent root folder name (`parts[0]` when `parts.len() >= 2`) when checking for Extras subfolders
        let sub_dirs = if parts.len() > 2 {
            &parts[1..parts.len() - 1]
        } else {
            &[][..]
        };
        let in_extra_dir = sub_dirs.iter().any(|d| is_extra_or_bonus_dir_segment(d));
        let is_vid = crate::parser::is_video_file(rel_path);
        let is_sub = is_companion_sub_extension(rel_path);

        if in_extra_dir || (!is_vid && !is_sub) {
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Extra,
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        let sub_season = sub_dirs
            .iter()
            .rev()
            .find_map(|d| crate::parser::parse_folder(d).season);
        let parsed = crate::parser::parse_filename(file_name);

        if parsed.extra {
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Extra,
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        if parsed.special == Some(crate::parser::SpecialKind::Movie) {
            let m_num = parsed.special_number.unwrap_or(1).max(1) as i64;
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Movie { number: m_num },
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        if parsed.special.is_some() || parsed.episode_fraction {
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Extra,
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        if is_vid {
            total_non_extra_videos += 1;
        }

        let raw_season = parsed.season.or(sub_season).map(|s| s as i64);
        let mut ep_num = parsed.episode.map(|e| e as i64);
        if let Some(ep) = ep_num {
            if raw_season.is_none() && prequel_offset > 0 && ep > prequel_offset {
                let shifted = ep - prequel_offset;
                if total_series_episodes
                    .map(|tot| tot <= 0 || shifted <= tot + 4)
                    .unwrap_or(true)
                {
                    ep_num = Some(shifted);
                }
            }
        } else if is_vid {
            unnumbered_videos += 1;
        }

        let role = if let Some(ep) = ep_num.filter(|&e| e > 0) {
            let season = raw_season.unwrap_or(1).max(1);
            TorrentFileRole::Episode { season, episode: ep }
        } else {
            TorrentFileRole::Extra
        };

        prelim.push((idx, rf.name.clone(), is_vid, rf.size, role, rf.progress, rf.priority));
    }

    // Single-movie torrent fallback: if there is exactly 1 non-extra video file and no episode number in its title, treat it as Episode 1
    let single_movie = total_non_extra_videos == 1 && unnumbered_videos == 1;

    prelim
        .into_iter()
        .map(|(index, rel_name, is_video, size, mut role, progress, priority)| {
            if single_movie && is_video && role == TorrentFileRole::Extra {
                role = TorrentFileRole::Episode {
                    season: 1,
                    episode: 1,
                };
            }
            ClassifiedTorrentFile {
                index,
                rel_name,
                role,
                is_video,
                size,
                progress,
                priority,
            }
        })
        .collect()
}

/// Compute target qBittorrent `filePrio` (`0` = skip, `1` = normal, `6` = high, `7` = maximal)
/// across single-season or multi-season (`S1 -> S2 -> Movies -> Extras`) batch torrents!
pub fn compute_smart_file_priorities(
    files: &[ClassifiedTorrentFile],
    smart_enabled: bool,
    batch_mode: &str,
    anchor_ep: i64,
    selected_eps: Option<&BTreeSet<i64>>,
) -> (HashMap<usize, i32>, Option<(i64, i64)>) {
    let is_range = batch_mode.eq_ignore_ascii_case("range") && selected_eps.is_some();

    let mut ep_incomplete: BTreeMap<(i64, i64), bool> = BTreeMap::new();
    for f in files {
        if let TorrentFileRole::Episode { season, episode } = f.role {
            let inc = f.progress < 0.9999;
            ep_incomplete
                .entry((season, episode))
                .and_modify(|v| *v |= inc)
                .or_insert(inc);
        }
    }

    let primary_season = ep_incomplete.keys().next().map(|(s, _)| *s).unwrap_or(1);

    let allowed_keys: Vec<(i64, i64)> = ep_incomplete
        .keys()
        .copied()
        .filter(|&(season, ep)| {
            if let Some(sel) = selected_eps.filter(|_| is_range) {
                season == primary_season && sel.contains(&ep)
            } else {
                true
            }
        })
        .collect();

    let anchor_key = (primary_season, anchor_ep.max(1));
    let mut ordered_incomplete: Vec<(i64, i64)> = Vec::new();
    for &key in &allowed_keys {
        if key >= anchor_key && ep_incomplete.get(&key).copied().unwrap_or(false) {
            ordered_incomplete.push(key);
        }
    }
    for &key in &allowed_keys {
        if key < anchor_key && ep_incomplete.get(&key).copied().unwrap_or(false) {
            ordered_incomplete.push(key);
        }
    }

    let maximal_key: Option<(i64, i64)> = if smart_enabled {
        ordered_incomplete.first().copied()
    } else {
        None
    };
    let high_keys: HashSet<(i64, i64)> = if smart_enabled {
        ordered_incomplete.iter().skip(1).take(10).copied().collect()
    } else {
        HashSet::new()
    };

    let mut desired: HashMap<usize, i32> = HashMap::with_capacity(files.len());
    for f in files {
        let target_prio = match f.role {
            TorrentFileRole::Extra | TorrentFileRole::Movie { .. } => {
                if is_range {
                    if f.progress >= 0.9999 { 1 } else { 0 }
                } else {
                    1
                }
            }
            TorrentFileRole::Episode { season, episode } => {
                let key = (season, episode);
                let selected = if let Some(sel) = selected_eps.filter(|_| is_range) {
                    season == primary_season && sel.contains(&episode)
                } else {
                    true
                };
                if !selected {
                    if f.progress >= 0.9999 { 1 } else { 0 }
                } else if !smart_enabled || f.progress >= 0.9999 {
                    1
                } else if maximal_key == Some(key) {
                    7
                } else if high_keys.contains(&key) {
                    6
                } else {
                    1
                }
            }
        };
        desired.insert(f.index, target_prio);
    }

    (desired, maximal_key)
}

#[derive(Debug, Clone)]
struct TrackedDbRow {
    info_hash: String,
    anilist_id: i64,
    ep_key: Option<String>,
    save_path: String,
    batch_mode: String,
    ep_start: Option<i64>,
    ep_end: Option<i64>,
    selected_eps: Option<BTreeSet<i64>>,
    priorities_applied: bool,
}

fn parse_selected_eps_json(raw: Option<&str>, ep_start: Option<i64>, ep_end: Option<i64>) -> Option<BTreeSet<i64>> {
    if let Some(s) = raw.filter(|s| !s.trim().is_empty()) {
        if let Ok(vec) = serde_json::from_str::<Vec<i64>>(s) {
            let set: BTreeSet<i64> = vec.into_iter().filter(|&e| e >= 1).collect();
            if !set.is_empty() {
                return Some(set);
            }
        }
    }
    if let (Some(s), Some(e)) = (ep_start, ep_end) {
        if s >= 1 && e >= s {
            return Some((s..=e).collect());
        }
    }
    None
}

static NOTIFIED_COMPLETED_FILES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn notified_completed_files() -> &'static Mutex<HashSet<String>> {
    NOTIFIED_COMPLETED_FILES.get_or_init(|| Mutex::new(HashSet::new()))
}

async fn qbit_get_with_relogin(
    base_url: &str,
    url: &str,
    username: &str,
    password: &str,
    timeout_ms: u64,
) -> Option<reqwest::Response> {
    let mut resp = attach_qbit_headers(qbit_http().get(url), base_url)
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .ok()?;
    if matches!(
        resp.status(),
        reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::UNAUTHORIZED
    ) && (!username.is_empty() || !password.is_empty())
    {
        if login_if_needed(base_url, username, password).await.is_ok() {
            resp = attach_qbit_headers(qbit_http().get(url), base_url)
                .timeout(Duration::from_millis(timeout_ms))
                .send()
                .await
                .ok()?;
        }
    }
    if resp.status().is_success() {
        Some(resp)
    } else {
        None
    }
}

async fn fetch_qbit_torrent_files(
    base_url: &str,
    hash: &str,
    username: &str,
    password: &str,
) -> Option<Vec<RawQbitTorrentFile>> {
    let url = format!("{base_url}/api/v2/torrents/files?hash={hash}");
    let resp = qbit_get_with_relogin(base_url, &url, username, password, 4000).await?;
    resp.json::<Vec<RawQbitTorrentFile>>().await.ok()
}

async fn apply_qbit_file_priority_diff(
    base_url: &str,
    hash: &str,
    username: &str,
    password: &str,
    files: &[ClassifiedTorrentFile],
    desired: &HashMap<usize, i32>,
) -> bool {
    let mut by_prio: BTreeMap<i32, Vec<String>> = BTreeMap::new();
    for f in files {
        if let Some(&target_p) = desired.get(&f.index) {
            if f.priority != target_p {
                by_prio.entry(target_p).or_default().push(f.index.to_string());
            }
        }
    }
    if by_prio.is_empty() {
        return false;
    }

    let prio_url = format!("{base_url}/api/v2/torrents/filePrio");
    let mut all_ok = true;
    for (prio, ids) in by_prio {
        let id_str = ids.join("|");
        let prio_str = prio.to_string();
        let mut res = attach_qbit_headers(qbit_http().post(&prio_url), base_url)
            .form(&[
                ("hash", hash),
                ("id", id_str.as_str()),
                ("priority", prio_str.as_str()),
            ])
            .timeout(Duration::from_millis(3000))
            .send()
            .await;
        if let Ok(ref r) = res {
            if matches!(
                r.status(),
                reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::UNAUTHORIZED
            ) && (!username.is_empty() || !password.is_empty())
            {
                if login_if_needed(base_url, username, password).await.is_ok() {
                    res = attach_qbit_headers(qbit_http().post(&prio_url), base_url)
                        .form(&[
                            ("hash", hash),
                            ("id", id_str.as_str()),
                            ("priority", prio_str.as_str()),
                        ])
                        .timeout(Duration::from_millis(3000))
                        .send()
                        .await;
                }
            }
        }
        if !matches!(res, Ok(r) if r.status().is_success()) {
            all_ok = false;
        }
    }
    all_ok
}

pub async fn list_kyomi_downloads(st: &AppState) -> Result<Vec<QbitDownloadLive>> {
    let (list, _, _) = reconcile_and_list_downloads(st, false).await?;
    Ok(list)
}

async fn reconcile_and_list_downloads(
    st: &AppState,
    collect_completed_videos: bool,
) -> Result<(Vec<QbitDownloadLive>, bool, Vec<PathBuf>)> {
    let (base_url, username, password, smart_enabled, db_rows, media_meta) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, _) = qbit_credentials(&conn);
        let smart = db::get_setting(&conn, "pref.smart_download_priority")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let mut stmt = conn.prepare(
            "SELECT info_hash, anilist_id, ep_key, save_path, batch_mode, ep_start, ep_end, selected_eps_json, priorities_applied
             FROM qbit_downloads ORDER BY added_at DESC",
        )?;
        let rows: Vec<TrackedDbRow> = stmt
            .query_map([], |r| {
                let bm: String = r.get::<_, Option<String>>(4)?.unwrap_or_else(|| "all".into());
                let ep_s: Option<i64> = r.get(5)?;
                let ep_e: Option<i64> = r.get(6)?;
                let sel_raw: Option<String> = r.get(7)?;
                let sel = if bm.eq_ignore_ascii_case("range") {
                    parse_selected_eps_json(sel_raw.as_deref(), ep_s, ep_e)
                } else {
                    None
                };
                Ok(TrackedDbRow {
                    info_hash: r.get(0)?,
                    anilist_id: r.get(1)?,
                    ep_key: r.get(2)?,
                    save_path: r.get(3)?,
                    batch_mode: bm,
                    ep_start: ep_s,
                    ep_end: ep_e,
                    selected_eps: sel,
                    priorities_applied: r.get::<_, i64>(8).unwrap_or(0) != 0,
                })
            })?
            .flatten()
            .collect();

        let mut meta_map: HashMap<i64, (i64, Option<i64>, Vec<i64>)> = HashMap::new();
        for row in &rows {
            if row.anilist_id > 0 && !meta_map.contains_key(&row.anilist_id) {
                let pre = compute_prequel_offset_for_media(&conn, row.anilist_id);
                let tot: Option<i64> = conn
                    .query_row(
                        "SELECT episodes FROM media WHERE anilist_id = ?1",
                        [row.anilist_id],
                        |r| r.get(0),
                    )
                    .ok()
                    .flatten();
                let chain = cached_season_chain_from_db(&conn, row.anilist_id);
                meta_map.insert(row.anilist_id, (pre, tot, chain));
            }
        }
        (base, u, p, smart, rows, meta_map)
    };

    let mut by_hash: HashMap<String, TrackedDbRow> = HashMap::new();
    let mut by_save_path: HashMap<String, TrackedDbRow> = HashMap::new();
    for r in db_rows {
        let norm_sp = r
            .save_path
            .trim_end_matches(['/', '\\'])
            .replace('\\', "/")
            .to_ascii_lowercase();
        by_save_path.entry(norm_sp).or_insert_with(|| r.clone());
        by_hash.insert(r.info_hash.to_ascii_lowercase(), r);
    }

    let info_url = format!("{base_url}/api/v2/torrents/info");
    let Some(resp) = qbit_get_with_relogin(&base_url, &info_url, &username, &password, 4000).await
    else {
        return Ok((Vec::new(), false, Vec::new()));
    };
    let raw_list: Vec<RawQbitTorrentInfo> = resp.json().await.unwrap_or_default();

    let mut out = Vec::new();
    let mut incomplete_paths: HashSet<String> = HashSet::new();
    let mut newly_completed_videos: Vec<PathBuf> = Vec::new();
    let mut applied_any_priorities = false;

    for item in raw_list {
        let h_low = item.hash.to_ascii_lowercase();
        let norm_sp = item
            .save_path
            .trim_end_matches(['/', '\\'])
            .replace('\\', "/")
            .to_ascii_lowercase();
        let has_kyomi_tag = item
            .tags
            .split(',')
            .any(|t| t.trim().eq_ignore_ascii_case("kyomi"));

        let tracked_opt = if let Some(t) = by_hash.get(&h_low).cloned() {
            Some(t)
        } else if let Some(t) = by_save_path.get(&norm_sp).cloned() {
            if t.info_hash.starts_with("pending-") && h_low.len() >= 32 {
                let conn = st.db();
                let _ = conn.execute(
                    "UPDATE OR IGNORE qbit_downloads SET info_hash = ?1 WHERE info_hash = ?2",
                    params![h_low, t.info_hash],
                );
                let _ = conn.execute(
                    "DELETE FROM qbit_downloads WHERE info_hash = ?1 AND EXISTS(SELECT 1 FROM qbit_downloads WHERE info_hash = ?2)",
                    params![t.info_hash, h_low],
                );
            }
            Some(TrackedDbRow {
                info_hash: h_low.clone(),
                ..t
            })
        } else if has_kyomi_tag {
            Some(TrackedDbRow {
                info_hash: h_low.clone(),
                anilist_id: 0,
                ep_key: None,
                save_path: item.save_path.clone(),
                batch_mode: "all".into(),
                ep_start: Some(1),
                ep_end: None,
                selected_eps: None,
                priorities_applied: false,
            })
        } else {
            None
        };

        let Some(tracked) = tracked_opt else {
            continue;
        };

        let mut completed = item.progress >= 0.999
            || matches!(
                item.state.as_str(),
                "uploading" | "stalledUP" | "queuedUP" | "pausedUP" | "stoppedUP" | "forcedUP" | "checkingUP"
            );

        let is_range_mode = tracked.batch_mode.eq_ignore_ascii_case("range");
        let should_inspect_files = !completed || is_range_mode || !tracked.priorities_applied;

        let mut is_batch = tracked.ep_key.is_none();
        let mut total_eps = 0usize;
        let mut selected_eps_count = 0usize;
        let mut completed_eps_count = 0usize;
        let mut paused_episodes: Vec<i64> = Vec::new();
        let mut active_episodes: Vec<i64> = Vec::new();
        let mut next_priority_episode: Option<i64> = None;
        let mut next_priority_season: Option<i64> = None;
        let mut episode_progress: Vec<QbitEpisodeProgress> = Vec::new();
        let mut related_ids_set: BTreeSet<i64> = BTreeSet::new();
        if tracked.anilist_id > 0 {
            related_ids_set.insert(tracked.anilist_id);
        }
        let mut effective_progress = item.progress.clamp(0.0, 1.0);

        if should_inspect_files && !h_low.is_empty() {
            if let Some(raw_files) =
                fetch_qbit_torrent_files(&base_url, &h_low, &username, &password).await
            {
                if !raw_files.is_empty() {
                    let (prequel_off, series_tot, season_chain) = media_meta
                        .get(&tracked.anilist_id)
                        .cloned()
                        .unwrap_or_else(|| (0, None, Vec::new()));
                    let mut classified =
                        classify_torrent_files(&raw_files, prequel_off, series_tot);

                    let mut distinct_keys: BTreeSet<(i64, i64)> = BTreeSet::new();
                    let mut max_season_seen = 1i64;
                    for f in &classified {
                        if let TorrentFileRole::Episode { season, episode } = f.role {
                            distinct_keys.insert((season, episode));
                            if season > max_season_seen {
                                max_season_seen = season;
                            }
                        }
                    }
                    if distinct_keys.len() > 1 {
                        is_batch = true;
                    }
                    if max_season_seen > 1 && season_chain.len() < max_season_seen as usize {
                        spawn_franchise_chain_warmup_once(st, tracked.anilist_id);
                    }
                    for s in 1..=max_season_seen {
                        if let Some(&sid) = season_chain.get((s - 1) as usize) {
                            if sid > 0 {
                                related_ids_set.insert(sid);
                            }
                        }
                    }

                    if (is_batch || is_range_mode) && (smart_enabled || is_range_mode) {
                        let anchor = tracked.ep_start.unwrap_or(1).max(1);
                        let (desired, max_key) = compute_smart_file_priorities(
                            &classified,
                            smart_enabled,
                            &tracked.batch_mode,
                            anchor,
                            tracked.selected_eps.as_ref(),
                        );
                        if let Some((ms, me)) = max_key {
                            next_priority_season = Some(ms);
                            next_priority_episode = Some(me);
                        }

                        if smart_enabled && !item.f_l_piece_prio && !completed {
                            let fl_url = format!("{base_url}/api/v2/torrents/toggleFirstLastPiecePrio");
                            let _ = attach_qbit_headers(qbit_http().post(&fl_url), &base_url)
                                .form(&[("hashes", h_low.as_str())])
                                .timeout(Duration::from_millis(1500))
                                .send()
                                .await;
                        }

                        if apply_qbit_file_priority_diff(
                            &base_url,
                            &h_low,
                            &username,
                            &password,
                            &classified,
                            &desired,
                        )
                        .await
                        {
                            for cf in &mut classified {
                                if let Some(&p) = desired.get(&cf.index) {
                                    cf.priority = p;
                                }
                            }
                            applied_any_priorities = true;
                        }

                        if !tracked.priorities_applied {
                            let conn = st.db();
                            let _ = conn.execute(
                                "UPDATE qbit_downloads SET priorities_applied = 1 WHERE lower(info_hash) = ?1",
                                [&h_low],
                            );
                            applied_any_priorities = true;
                        }
                    }

                    let save_base = Path::new(&item.save_path);
                    // `(season, ep)` -> `(any_selected, all_done, weighted_done_bytes, total_bytes, max_prio)`
                    let mut ep_states: BTreeMap<(i64, i64), (bool, bool, f64, i64, i32)> =
                        BTreeMap::new();
                    let mut sel_done_bytes: f64 = 0.0;
                    let mut sel_total_bytes: f64 = 0.0;

                    for cf in &classified {
                        if cf.priority > 0 && cf.size > 0 {
                            let sz = cf.size as f64;
                            sel_total_bytes += sz;
                            sel_done_bytes += sz * cf.progress.clamp(0.0, 1.0);
                        }

                        let clean_rel = cf.rel_name.strip_suffix(".!qB").unwrap_or(&cf.rel_name);
                        let disk_path = save_base.join(clean_rel);
                        let disk_key = crate::service::normalize_disk_path_key(&disk_path);

                        if cf.progress < 0.9999 {
                            incomplete_paths.insert(disk_key);
                        } else if collect_completed_videos
                            && cf.is_video
                            && cf.priority > 0
                            && matches!(
                                cf.role,
                                TorrentFileRole::Episode { .. } | TorrentFileRole::Movie { .. }
                            )
                        {
                            let qb_part = PathBuf::from(format!("{}.!qB", disk_path.display()));
                            if disk_path.is_file() && !qb_part.exists() {
                                let is_new = {
                                    let mut guard = notified_completed_files()
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    guard.insert(disk_key)
                                };
                                if is_new {
                                    newly_completed_videos.push(disk_path);
                                }
                            }
                        }

                        if let TorrentFileRole::Episode { season, episode } = cf.role {
                            if cf.is_video {
                                let sel = cf.priority > 0;
                                let done = cf.progress >= 0.9999;
                                let sz = cf.size.max(0);
                                let done_b = (sz as f64) * cf.progress.clamp(0.0, 1.0);
                                ep_states
                                    .entry((season, episode))
                                    .and_modify(|(any_s, all_d, acc_done, acc_sz, max_p)| {
                                        *any_s |= sel;
                                        *all_d &= done;
                                        *acc_done += done_b;
                                        *acc_sz += sz;
                                        if cf.priority > *max_p {
                                            *max_p = cf.priority;
                                        }
                                    })
                                    .or_insert((sel, done, done_b, sz, cf.priority));
                            }
                        }
                    }

                    if sel_total_bytes > 0.0 {
                        effective_progress = (sel_done_bytes / sel_total_bytes).clamp(0.0, 1.0);
                        if effective_progress >= 0.9995 {
                            completed = true;
                            effective_progress = 1.0;
                        }
                    }

                    let primary_season = ep_states.keys().next().map(|(s, _)| *s).unwrap_or(1);
                    total_eps = ep_states.len();
                    for ((season, ep), (sel, done, done_b, tot_sz, max_p)) in ep_states {
                        let ep_prog = if done {
                            1.0
                        } else if tot_sz > 0 {
                            (done_b / (tot_sz as f64)).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let resolved_aid = season_chain
                            .get((season - 1) as usize)
                            .copied()
                            .unwrap_or(if season == primary_season {
                                tracked.anilist_id
                            } else {
                                0
                            });
                        episode_progress.push(QbitEpisodeProgress {
                            anilist_id: resolved_aid,
                            season,
                            episode: ep,
                            progress: ep_prog,
                            size: tot_sz,
                            priority: max_p,
                        });

                        if done {
                            completed_eps_count += 1;
                            if sel {
                                selected_eps_count += 1;
                            }
                        } else if sel {
                            selected_eps_count += 1;
                            if season == primary_season || max_season_seen == 1 {
                                active_episodes.push(ep);
                            }
                        } else if season == primary_season || max_season_seen == 1 {
                            paused_episodes.push(ep);
                        }
                    }
                }
            }
        }

        out.push(QbitDownloadLive {
            info_hash: h_low,
            anilist_id: tracked.anilist_id,
            related_anilist_ids: related_ids_set.into_iter().collect(),
            ep_key: tracked.ep_key,
            name: item.name,
            state: item.state,
            progress: effective_progress,
            dlspeed: item.dlspeed,
            upspeed: item.upspeed,
            eta: item.eta,
            size: item.size,
            num_seeds: item.num_seeds,
            num_leechs: item.num_leechs,
            save_path: item.save_path,
            completed,
            is_batch,
            batch_mode: tracked.batch_mode,
            ep_start: tracked.ep_start,
            ep_end: tracked.ep_end,
            total_episodes_in_torrent: total_eps,
            selected_episodes_count: selected_eps_count,
            completed_episodes_count: completed_eps_count,
            paused_episodes,
            active_episodes,
            next_priority_episode,
            next_priority_season,
            episode_progress,
        });
    }

    st.set_incomplete_qbit_paths(incomplete_paths);

    Ok((out, applied_any_priorities, newly_completed_videos))
}

/// Unpause / expand episodes on an existing tracked batch torrent in qBittorrent (or bump an active episode to Maximal priority!)
/// without re-searching indexers.
pub async fn expand_or_unpause_batch(st: &AppState, req: ExpandBatchReq) -> Result<ExpandBatchReport> {
    let base_url = ensure_qbit_running(st).await?;
    let current_list = list_kyomi_downloads(st).await?;

    let target_dl = if let Some(ref h) = req.info_hash.as_ref().filter(|s| !s.trim().is_empty()) {
        let h_low = h.trim().to_ascii_lowercase();
        current_list.iter().find(|d| d.info_hash == h_low)
    } else {
        current_list.iter().find(|d| {
            (d.anilist_id == req.anilist_id || d.related_anilist_ids.contains(&req.anilist_id))
                && (!d.paused_episodes.is_empty() || d.is_batch)
        })
    }
    .ok_or_else(|| anyhow!("No active or partial batch torrent found in qBittorrent for this anime."))?;

    let hash = target_dl.info_hash.clone();
    let mode_low = req.mode.trim().to_ascii_lowercase();

    let (existing_bm, existing_s, existing_e, existing_sel_raw): (String, Option<i64>, Option<i64>, Option<String>) = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT batch_mode, ep_start, ep_end, selected_eps_json FROM qbit_downloads WHERE lower(info_hash) = ?1",
            [&hash],
            |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_else(|| "all".into()), r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap_or_else(|_| (target_dl.batch_mode.clone(), target_dl.ep_start, target_dl.ep_end, None))
    };

    let mut sel_set: BTreeSet<i64> = parse_selected_eps_json(existing_sel_raw.as_deref(), existing_s, existing_e)
        .unwrap_or_else(|| target_dl.active_episodes.iter().copied().collect());

    let mut unpaused: Vec<i64> = Vec::new();
    let next_batch_mode: String;
    let next_anchor: i64;
    let next_end: Option<i64>;
    let next_sel_json: Option<String>;

    match mode_low.as_str() {
        "all_remaining" | "all" => {
            unpaused = target_dl.paused_episodes.clone();
            next_anchor = unpaused
                .first()
                .copied()
                .or_else(|| target_dl.active_episodes.first().copied())
                .unwrap_or(1);
            next_batch_mode = "all".to_string();
            next_end = None;
            next_sel_json = None;
        }
        "next_n" => {
            let count = req.count.unwrap_or(10).max(1);
            let to_add: Vec<i64> = target_dl.paused_episodes.iter().take(count).copied().collect();
            if to_add.is_empty() {
                bail!("All episodes in this batch torrent are already queued or completed.");
            }
            for &ep in &to_add {
                sel_set.insert(ep);
            }
            unpaused = to_add;
            next_anchor = unpaused[0];
            next_end = sel_set.iter().next_back().copied();
            next_batch_mode = if sel_set.len() >= target_dl.total_episodes_in_torrent && target_dl.total_episodes_in_torrent > 0 {
                "all".to_string()
            } else {
                "range".to_string()
            };
            next_sel_json = if next_batch_mode == "range" {
                serde_json::to_string(&sel_set.into_iter().collect::<Vec<_>>()).ok()
            } else {
                None
            };
        }
        "episodes" => {
            let requested: Vec<i64> = req
                .episodes
                .unwrap_or_default()
                .into_iter()
                .filter(|&e| e >= 1)
                .collect();
            if requested.is_empty() {
                bail!("No episode number specified.");
            }
            next_anchor = requested[0];
            if existing_bm.eq_ignore_ascii_case("range") {
                for &ep in &requested {
                    if target_dl.paused_episodes.contains(&ep) {
                        unpaused.push(ep);
                    }
                    sel_set.insert(ep);
                }
                next_batch_mode = "range".to_string();
                next_end = sel_set.iter().next_back().copied();
                next_sel_json = serde_json::to_string(&sel_set.into_iter().collect::<Vec<_>>()).ok();
            } else {
                next_batch_mode = "all".to_string();
                next_end = None;
                next_sel_json = None;
            }
        }
        other => bail!("Unsupported batch expand mode '{other}'"),
    }

    {
        let conn = st.db();
        conn.execute(
            "UPDATE qbit_downloads
             SET batch_mode = ?2, ep_start = ?3, ep_end = ?4, selected_eps_json = ?5, priorities_applied = 0
             WHERE lower(info_hash) = ?1",
            params![hash, next_batch_mode, next_anchor, next_end, next_sel_json],
        )?;
    }
    crate::backup::mark_dirty();

    // Ensure torrent is started/resumed in qBittorrent in case user had stopped it after partial completion
    for resume_ep in ["/api/v2/torrents/start", "/api/v2/torrents/resume"] {
        let _ = attach_qbit_headers(qbit_http().post(format!("{base_url}{resume_ep}")), &base_url)
            .form(&[("hashes", hash.as_str())])
            .timeout(Duration::from_millis(1000))
            .send()
            .await;
    }

    let (updated_list, _, _) = reconcile_and_list_downloads(st, false).await?;
    let prio_ep = updated_list
        .iter()
        .find(|d| d.info_hash == hash)
        .and_then(|d| d.next_priority_episode)
        .or(Some(next_anchor));

    Ok(ExpandBatchReport {
        info_hash: hash,
        unpaused_episodes: unpaused,
        prioritized_episode: prio_ep,
        batch_mode: next_batch_mode,
    })
}

/// Background poller: polls qBittorrent every 2s ONLY when there are tracked `qbit_downloads`,
/// backing off to 6s idle checks when all downloads have completed!
/// Never pauses or removes completed torrents — qBittorrent's seeding rules stay in full control.
pub fn start_progress_poller(app: AppHandle, st: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut had_active = false;
        loop {
            let tracked_count: i64 = {
                let conn = st.db_read();
                conn.query_row("SELECT COUNT(*) FROM qbit_downloads", [], |r| r.get(0))
                    .unwrap_or(0)
            };

            if tracked_count == 0 {
                st.set_incomplete_qbit_paths(HashSet::new());
                tokio::time::sleep(Duration::from_secs(6)).await;
                continue;
            }

            let (list, _, newly_completed_videos) =
                reconcile_and_list_downloads(&st, true).await.unwrap_or_default();

            if !newly_completed_videos.is_empty() {
                crate::watcher::ingest_completed_paths(&app, &st, newly_completed_videos).await;
            }

            let any_incomplete = list.iter().any(|d| !d.completed);

            if any_incomplete || had_active {
                let _ = app.emit("qbit-progress", &list);
            }
            had_active = any_incomplete;

            let sleep_dur = if any_incomplete {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(6)
            };
            tokio::time::sleep(sleep_dur).await;
        }
    });
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedTorrent {
    pub info_hash: String,
    pub name: String,
    pub state: String,
    pub is_complete: bool,
    pub partial_batch: bool,
    pub matched_file_count: usize,
    pub total_file_count: usize,
}

struct MatchedTorrentDetail {
    info: AffectedTorrent,
    matched_indices: Vec<usize>,
    remaining_eps: Vec<i64>,
}

fn is_torrent_complete_state(progress: f64, state: &str) -> bool {
    progress >= 0.999
        || matches!(
            state,
            "uploading"
                | "stalledUP"
                | "queuedUP"
                | "pausedUP"
                | "stoppedUP"
                | "forcedUP"
                | "checkingUP"
        )
}

fn is_torrent_actively_transferring(progress: f64, state: &str) -> bool {
    !is_torrent_complete_state(progress, state)
        || matches!(
            state,
            "downloading"
                | "metaDL"
                | "forcedDL"
                | "queuedDL"
                | "stalledDL"
                | "checkingDL"
                | "allocating"
                | "uploading"
                | "forcedUP"
        )
}

fn save_path_contains_any_target(save_path: &str, target_keys: &HashSet<String>) -> bool {
    let norm_sp = crate::service::normalize_disk_path_key(Path::new(save_path));
    if norm_sp.is_empty() {
        return false;
    }
    let prefix = format!("{norm_sp}/");
    target_keys
        .iter()
        .any(|k| k == &norm_sp || k.starts_with(&prefix))
}

async fn inspect_torrents_for_paths(
    st: &AppState,
    paths: &[PathBuf],
    timeout_ms: u64,
) -> Option<(String, String, String, Vec<MatchedTorrentDetail>)> {
    if paths.is_empty() {
        return Some((String::new(), String::new(), String::new(), Vec::new()));
    }
    let target_keys: HashSet<String> = paths
        .iter()
        .map(|p| crate::service::normalize_disk_path_key(p))
        .collect();

    let (base_url, username, password) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, _) = qbit_credentials(&conn);
        (base, u, p)
    };

    let info_url = format!("{base_url}/api/v2/torrents/info");
    let resp = qbit_get_with_relogin(&base_url, &info_url, &username, &password, timeout_ms).await?;
    let raw_list: Vec<RawQbitTorrentInfo> = resp.json().await.unwrap_or_default();

    let mut matched = Vec::new();
    for item in raw_list {
        if !save_path_contains_any_target(&item.save_path, &target_keys) {
            continue;
        }
        let h_low = item.hash.to_ascii_lowercase();
        let Some(raw_files) =
            fetch_qbit_torrent_files(&base_url, &h_low, &username, &password).await
        else {
            continue;
        };
        let classified = classify_torrent_files(&raw_files, 0, None);
        let save_base = Path::new(&item.save_path);

        let mut matched_indices: Vec<usize> = Vec::new();
        let mut active_video_total = 0usize;
        let mut active_video_matched = 0usize;
        let mut remaining_eps_set: BTreeSet<i64> = BTreeSet::new();

        for cf in &classified {
            let clean_rel = cf.rel_name.strip_suffix(".!qB").unwrap_or(&cf.rel_name);
            let disk_path = save_base.join(clean_rel);
            let disk_key = crate::service::normalize_disk_path_key(&disk_path);
            let is_match = target_keys.contains(&disk_key);

            if cf.is_video && (cf.priority > 0 || cf.progress > 0.0) {
                active_video_total += 1;
                if is_match {
                    active_video_matched += 1;
                } else if let TorrentFileRole::Episode { episode, .. } = cf.role {
                    remaining_eps_set.insert(episode);
                }
            }
            if is_match {
                matched_indices.push(cf.index);
            }
        }

        if matched_indices.is_empty() {
            continue;
        }

        let is_complete = is_torrent_complete_state(item.progress, &item.state);
        let partial_batch = active_video_total > active_video_matched;

        matched.push(MatchedTorrentDetail {
            info: AffectedTorrent {
                info_hash: h_low,
                name: item.name,
                state: item.state,
                is_complete,
                partial_batch,
                matched_file_count: matched_indices.len(),
                total_file_count: classified.len(),
            },
            matched_indices,
            remaining_eps: remaining_eps_set.into_iter().collect(),
        });
    }

    Some((base_url, username, password, matched))
}

/// Inspect live qBittorrent torrents (non-blocking 1.5s timeout) to warn before manual deletion.
pub async fn find_torrents_for_paths(st: &AppState, paths: &[PathBuf]) -> Vec<AffectedTorrent> {
    inspect_torrents_for_paths(st, paths, 1500)
        .await
        .map(|(_, _, _, list)| list.into_iter().map(|m| m.info).collect())
        .unwrap_or_default()
}

/// Used by background auto-delete to safely skip any file belonging to an active or incomplete qBittorrent download.
pub async fn is_active_or_incomplete_torrent_path(st: &AppState, path: &Path) -> bool {
    if st.is_incomplete_qbit_path(path) {
        return true;
    }
    let qb_part = PathBuf::from(format!("{}.!qB", path.display()));
    if qb_part.exists() {
        return true;
    }
    if let Some((_, _, _, matched)) =
        inspect_torrents_for_paths(st, &[path.to_path_buf()], 1500).await
    {
        return matched
            .iter()
            .any(|m| is_torrent_actively_transferring(if m.info.is_complete { 1.0 } else { 0.0 }, &m.info.state));
    }
    false
}

/// Stop/update matching qBittorrent torrents before Kyomi deletes files from disk:
/// - For partial batches: sets deleted file indices to priority `0` (Do Not Download) and updates `qbit_downloads`
///   so Kyomi's smart-priority poller will not re-enable them.
/// - For torrents where all remaining active videos are being deleted: removes the torrent entry (`deleteFiles=false`)
///   so Kyomi handles file removal cleanly via Recycle Bin or Permanent mode without qBittorrent showing missing files.
pub async fn handle_torrents_before_delete(st: &AppState, paths: &[PathBuf]) -> Result<usize> {
    let Some((base_url, username, password, matched)) =
        inspect_torrents_for_paths(st, paths, 2500).await
    else {
        return Ok(0);
    };

    let mut handled = 0usize;
    for m in matched {
        let hash = m.info.info_hash.as_str();
        if m.info.partial_batch {
            let id_str = m
                .matched_indices
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join("|");
            if id_str.is_empty() {
                continue;
            }
            let prio_url = format!("{base_url}/api/v2/torrents/filePrio");
            let mut res = attach_qbit_headers(qbit_http().post(&prio_url), &base_url)
                .form(&[("hash", hash), ("id", id_str.as_str()), ("priority", "0")])
                .timeout(Duration::from_millis(3000))
                .send()
                .await;
            if matches!(&res, Ok(r) if r.status() == reqwest::StatusCode::FORBIDDEN)
                && !username.is_empty()
            {
                if login_if_needed(&base_url, &username, &password).await.is_ok() {
                    res = attach_qbit_headers(qbit_http().post(&prio_url), &base_url)
                        .form(&[("hash", hash), ("id", id_str.as_str()), ("priority", "0")])
                        .timeout(Duration::from_millis(3000))
                        .send()
                        .await;
                }
            }
            if matches!(res, Ok(r) if r.status().is_success()) {
                handled += 1;
                // Update tracked range in `qbit_downloads` so smart priority won't re-enable deleted episodes!
                let sel_json = serde_json::to_string(&m.remaining_eps).unwrap_or_else(|_| "[]".into());
                let ep_s = m.remaining_eps.first().copied();
                let ep_e = m.remaining_eps.last().copied();
                let conn = st.db();
                let _ = conn.execute(
                    "UPDATE qbit_downloads
                     SET batch_mode = 'range', ep_start = ?2, ep_end = ?3, selected_eps_json = ?4, priorities_applied = 1
                     WHERE lower(info_hash) = ?1",
                    params![hash, ep_s, ep_e, sel_json],
                );
            }
        } else {
            let del_url = format!("{base_url}/api/v2/torrents/delete");
            let mut res = attach_qbit_headers(qbit_http().post(&del_url), &base_url)
                .form(&[("hashes", hash), ("deleteFiles", "false")])
                .timeout(Duration::from_millis(3000))
                .send()
                .await;
            if matches!(&res, Ok(r) if r.status() == reqwest::StatusCode::FORBIDDEN)
                && !username.is_empty()
            {
                if login_if_needed(&base_url, &username, &password).await.is_ok() {
                    res = attach_qbit_headers(qbit_http().post(&del_url), &base_url)
                        .form(&[("hashes", hash), ("deleteFiles", "false")])
                        .timeout(Duration::from_millis(3000))
                        .send()
                        .await;
                }
            }
            if matches!(res, Ok(r) if r.status().is_success()) {
                handled += 1;
                let conn = st.db();
                let _ = conn.execute(
                    "DELETE FROM qbit_downloads WHERE lower(info_hash) = ?1",
                    [hash],
                );
            }
        }
    }

    Ok(handled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_qbittorrent_ini_non_destructively() {
        let sample = "[LegalNotice]\r\nAccepted=true\r\n\r\n[Preferences]\r\nDownloads\\SavePath=D:/Anime\r\nWebUI\\Enabled=false\r\nWebUI\\Port=9090\r\n\r\n[BitTorrent]\r\nSession\\MaxRatio=2.0\r\n";
        let patched = patch_qbit_ini_content(sample, 8080);

        // Existing unrelated sections & seeding ratio settings MUST be preserved untouched!
        assert!(patched.contains("[LegalNotice]\r\nAccepted=true"));
        assert!(patched.contains("Downloads\\SavePath=D:/Anime"));
        assert!(patched.contains("[BitTorrent]\r\nSession\\MaxRatio=2.0"));

        // Localhost WebUI settings MUST be applied cleanly
        assert!(patched.contains("WebUI\\Enabled=true"));
        assert!(patched.contains("WebUI\\Address=127.0.0.1"));
        assert!(patched.contains("WebUI\\Port=8080"));
        assert!(patched.contains("WebUI\\LocalHostAuth=false"));
        assert!(patched.contains("WebUI\\HostHeaderValidation=false"));
        assert!(!patched.contains("WebUI\\Enabled=false"));
        assert!(!patched.contains("WebUI\\Port=9090"));
    }

    #[test]
    fn generates_exact_qbittorrent_pbkdf2_hmac_sha512_hash() {
        // Official qBittorrent `src/base/utils/password.cpp` test vector for `"adminadmin"`
        // Salt `ARQ77eY1NUZaQsuDHbIMCA==` = [0x01, 0x14, 0x3b, 0xed, 0xe6, 0x35, 0x35, 0x46, 0x5a, 0x42, 0xcb, 0x83, 0x1d, 0xb2, 0x0c, 0x08]
        let salt: [u8; 16] = [
            0x01, 0x14, 0x3b, 0xed, 0xe6, 0x35, 0x35, 0x46,
            0x5a, 0x42, 0xcb, 0x83, 0x1d, 0xb2, 0x0c, 0x08,
        ];
        let formatted = format_qbit_password_pbkdf2("adminadmin", &salt);
        assert_eq!(
            formatted,
            "\"@ByteArray(ARQ77eY1NUZaQsuDHbIMCA==:0WMRkYTUWVT9wVvdDtHAjU9b3b7uB8NR1Gur2hmQCvCDpm39Q+PsJRJPaCU51dEiz+dTzh8qbPsL8WkFljQYFQ==)\""
        );
    }

    #[test]
    fn sanitizes_windows_save_paths_cleanly() {
        assert_eq!(
            sanitize_save_folder_name("Re:ZERO -Starting Life in Another World- Season 3?"),
            "Re ZERO -Starting Life in Another World- Season 3"
        );
        assert_eq!(sanitize_save_folder_name("CON"), "CON_");
        assert_eq!(sanitize_save_folder_name("Frieren: Beyond Journey's End..."), "Frieren Beyond Journey's End");
        let full = build_series_save_path(Path::new(r"D:\Anime"), "Oshi no Ko: Season 2");
        assert_eq!(full, PathBuf::from(r"D:\Anime\Oshi no Ko Season 2"));
    }

    #[test]
    fn reads_existing_webui_port_from_ini() {
        let ini = "[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=18080\n";
        assert_eq!(read_existing_webui_port(ini), Some(18080));
        assert_eq!(read_existing_webui_port("[Preferences]\nDownloads\\SavePath=C:/Anime\n"), None);
    }

    #[test]
    fn builds_valid_multipart_torrent_upload_without_uncreated_category() {
        let fake_torrent = b"d8:announce27:http://127.0.0.1:9000/tr4:infod4:name8:test.mkvee";
        let (ct, body) = build_qbit_add_multipart(fake_torrent, r"D:\Anime\Sousou no Frieren");
        assert!(ct.starts_with("multipart/form-data; boundary=----KyomiQbitForm"));
        let body_str = String::from_utf8_lossy(&body);
        assert!(body_str.contains("name=\"savepath\"\r\n\r\nD:\\Anime\\Sousou no Frieren\r\n"));
        assert!(body_str.contains("name=\"tags\"\r\n\r\nkyomi\r\n"));
        assert!(body_str.contains("name=\"autoTMM\"\r\n\r\nfalse\r\n"));
        assert!(!body_str.contains("name=\"category\""), "must omit uncreated category so qBittorrent never returns Fails.");
        assert!(body.windows(fake_torrent.len()).any(|w| w == fake_torrent));
    }

    #[test]
    fn classifies_batch_episodes_and_extras_accurately() {
        let mut raw = Vec::new();
        for ep in 1..=15 {
            raw.push(RawQbitTorrentFile {
                index: Some(ep - 1),
                name: format!("Sousou no Frieren (BD 1080p)/[StudioEncode] Sousou no Frieren - {ep:02} (BD 1080p).mkv"),
                size: 500_000_000,
                progress: if ep == 1 { 1.0 } else { 0.0 },
                priority: 1,
            });
        }
        raw.push(RawQbitTorrentFile {
            index: Some(15),
            name: "Sousou no Frieren (BD 1080p)/Extras/NCOP1.mkv".into(),
            size: 80_000_000,
            progress: 0.0,
            priority: 1,
        });
        raw.push(RawQbitTorrentFile {
            index: Some(16),
            name: "Sousou no Frieren (BD 1080p)/Scans/Booklet_01.png".into(),
            size: 25_000_000,
            progress: 0.0,
            priority: 1,
        });

        let classified = classify_torrent_files(&raw, 0, Some(15));
        assert_eq!(classified[0].role, TorrentFileRole::Episode { season: 1, episode: 1 });
        assert_eq!(classified[14].role, TorrentFileRole::Episode { season: 1, episode: 15 });
        assert_eq!(classified[15].role, TorrentFileRole::Extra);
        assert_eq!(classified[16].role, TorrentFileRole::Extra);

        let (prios_all, max_ep) = compute_smart_file_priorities(&classified, true, "all", 5, None);
        assert_eq!(max_ep, Some((1, 5)));
        assert_eq!(prios_all.get(&4), Some(&7)); // index 4 == Ep 5 -> Maximal (7)
        assert_eq!(prios_all.get(&5), Some(&6)); // index 5 == Ep 6 -> High (6)
        assert_eq!(prios_all.get(&14), Some(&6)); // index 14 == Ep 15 -> High (6)
        assert_eq!(prios_all.get(&15), Some(&1)); // Extras kept at Normal (1) on "all"
        assert_eq!(prios_all.get(&16), Some(&1)); // Scans kept at Normal (1) on "all"

        let sel: BTreeSet<i64> = [1, 2, 3].into_iter().collect();
        let (prios_range, max_ep_range) =
            compute_smart_file_priorities(&classified, true, "range", 1, Some(&sel));
        assert_eq!(max_ep_range, Some((1, 2)));
        assert_eq!(prios_range.get(&0), Some(&1)); // Ep 1 already 100% done -> 1
        assert_eq!(prios_range.get(&1), Some(&7)); // Ep 2 -> Maximal (7)
        assert_eq!(prios_range.get(&2), Some(&6)); // Ep 3 -> High (6)
        assert_eq!(prios_range.get(&3), Some(&0)); // Ep 4 -> Do Not Download (0)
        assert_eq!(prios_range.get(&15), Some(&0)); // Extras -> Do Not Download (0) on partial range!
        assert_eq!(prios_range.get(&16), Some(&0)); // Scans -> Do Not Download (0) on partial range!
    }

    #[test]
    fn prioritizes_multi_season_packs_sequentially() {
        let mut raw = Vec::new();
        let mut idx = 0usize;
        raw.push(RawQbitTorrentFile {
            index: Some(idx),
            name: "Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - Extras/[StudioEncode] Show S1 - Opening.mkv".into(),
            size: 30_000_000,
            progress: 0.0,
            priority: 1,
        });
        idx += 1;
        raw.push(RawQbitTorrentFile {
            index: Some(idx),
            name: "Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - Movies/[StudioEncode] Show Movie 01.mkv".into(),
            size: 800_000_000,
            progress: 0.0,
            priority: 1,
        });
        idx += 1;
        for ep in 1..=12 {
            raw.push(RawQbitTorrentFile {
                index: Some(idx),
                name: format!("Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - S1/[StudioEncode] Show S1 - {ep:02}.mkv"),
                size: 250_000_000,
                progress: 0.0,
                priority: 1,
            });
            idx += 1;
        }
        for ep in 1..=12 {
            raw.push(RawQbitTorrentFile {
                index: Some(idx),
                name: format!("Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - S2/[StudioEncode] Show S2 - {ep:02}.mkv"),
                size: 250_000_000,
                progress: 0.0,
                priority: 1,
            });
            idx += 1;
        }

        let classified = classify_torrent_files(&raw, 0, Some(12));
        assert_eq!(classified[0].role, TorrentFileRole::Extra);
        assert_eq!(classified[1].role, TorrentFileRole::Movie { number: 1 });
        assert_eq!(classified[2].role, TorrentFileRole::Episode { season: 1, episode: 1 });
        assert_eq!(classified[14].role, TorrentFileRole::Episode { season: 2, episode: 1 });

        // Season 1 Ep 1 gets Maximal (7), Season 1 Eps 2..=11 get High (6), and Season 2 stays at Normal (1) until Season 1 progresses!
        let (prios, max_key) = compute_smart_file_priorities(&classified, true, "all", 1, None);
        assert_eq!(max_key, Some((1, 1)));
        assert_eq!(prios.get(&2), Some(&7));  // S1 Ep 1 -> Maximal (7)
        assert_eq!(prios.get(&3), Some(&6));  // S1 Ep 2 -> High (6)
        assert_eq!(prios.get(&12), Some(&6)); // S1 Ep 11 -> High (6)
        assert_eq!(prios.get(&13), Some(&1)); // S1 Ep 12 -> Normal (1)
        assert_eq!(prios.get(&14), Some(&1)); // S2 Ep 1 -> Normal (1) (not competing with S1!)
    }
}
