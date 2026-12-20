//! Subtitle management for Kyomi Desktop (`興味`):
//! 1. **Smart Subtitle Matcher** (Anime Subtitle Renamer v3 + `ani.zip` absolute mapping).
//! 2. **Automatic Sidecar Retiming** (Alass dynamic programming alignment for `.srt`, `.ass`/`.ssa`, `.vtt`
//!    against embedded `.mkv` Matroska EBML subtitle tracks, writing portable `.ja.srt` / `.ja.ass` sidecars
//!    right next to the `.mkv` while keeping lossless originals in `<AppData>/sub_originals/<anilist_id>/`).
//! 3. **Hands-Free Jimaku Fetcher + Airing Retry Queue** (`https://jimaku.cc/api` lookup by `anilist_id`,
//!    automatic watcher trigger, and 30m → 6h retry queue for newly aired episodes).

use crate::db::{self, now};
use crate::service::AppState;
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::DeflateDecoder;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

mod matching;
pub use matching::*;
mod alignment;
pub use alignment::*;
mod matroska;
pub use matroska::*;
mod archive;
pub(crate) use archive::*;
mod language;
pub use language::*;
mod jimaku;
pub use jimaku::*;
mod local_folders;
pub use local_folders::*;
mod background;
pub use background::*;
mod cues;
pub use cues::*;
#[cfg(test)]
mod tests;

pub const SUB_EXTENSIONS: &[&str] = &["ass", "ssa", "srt", "vtt", "sub"];

// ---------------------------------------------------------------------------
// Data models exposed to Tauri commands
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedSubtitle {
    pub id: i64,
    pub anilist_id: i64,
    pub ep_key: String,
    pub path: String,
    pub file_name: String,
    pub lang: String,
    pub cc: bool,
    pub source: String,
    pub retimed: bool,
    pub offset_ms: Option<i64>,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleMatchItem {
    pub source_path: String,
    pub source_name: String,
    pub ep_key: String,
    pub episode_number: i64,
    pub video_path: String,
    pub video_name: String,
    pub target_path: String,
    pub target_name: String,
    pub lang: String,
    pub cc: bool,
    pub resolution_note: Option<String>,
    pub already_linked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleSkipItem {
    pub source_path: String,
    pub source_name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleMatchPreview {
    pub anilist_id: i64,
    pub scanned_folders: Vec<String>,
    pub matches: Vec<SubtitleMatchItem>,
    pub skipped: Vec<SubtitleSkipItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleApplyReport {
    pub linked: usize,
    pub renamed: usize,
    pub retimed: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetimeReport {
    pub subtitle_path: String,
    pub output_path: String,
    pub offset_ms: i64,
    pub segments: usize,
    pub matched_cues: usize,
    pub total_cues: usize,
    pub reference_source: String,
    pub loaded_into_mpv: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JimakuEntry {
    pub id: i64,
    pub name: String,
    pub english_name: Option<String>,
    pub japanese_name: Option<String>,
    pub anilist_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JimakuFileItem {
    pub name: String,
    pub url: String,
    pub size: i64,
    pub last_modified: Option<String>,
    pub is_archive: bool,
    pub is_rar: bool,
    pub is_bilingual: bool,
    pub detected_episode: Option<i64>,
    pub match_score: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JimakuSearchResponse {
    pub configured: bool,
    pub entry: Option<JimakuEntry>,
    pub files: Vec<JimakuFileItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JimakuDownloadResult {
    pub saved_paths: Vec<String>,
    pub linked_count: usize,
    pub stripped_bilingual_lines: usize,
    pub retime_report: Option<RetimeReport>,
    pub loaded_into_mpv: bool,
}

// ---------------------------------------------------------------------------
// Database helpers for linked_subtitles
// ---------------------------------------------------------------------------

pub fn list_linked_subtitles(conn: &Connection, anilist_id: i64) -> Result<Vec<LinkedSubtitle>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, anilist_id, ep_key, path, lang, cc, source, retimed, offset_ms
         FROM linked_subtitles
         WHERE anilist_id = ?1
         ORDER BY CAST(ep_key AS INTEGER), id",
    )?;
    let raw_rows: Vec<(i64, i64, String, String, String, bool, String, bool, Option<i64>)> = stmt
        .query_map([anilist_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)? != 0,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, Option<i64>>(8)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(raw_rows.len());
    for (id, anilist_id, ep_key, path, lang, cc, source, retimed, offset_ms) in raw_rows {
        let p = Path::new(&path);
        let file_name = p
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        let exists = p.is_file();
        out.push(LinkedSubtitle {
            id,
            anilist_id,
            ep_key,
            path,
            file_name,
            lang,
            cc,
            source,
            retimed,
            offset_ms,
            exists,
        });
    }
    Ok(out)
}

pub fn episode_subtitle_paths(conn: &Connection, anilist_id: i64, ep_key: &str) -> Vec<String> {
    episode_subtitle_paths_for_pref(conn, anilist_id, ep_key, None)
}

pub fn episode_subtitle_paths_for_pref(
    conn: &Connection,
    anilist_id: i64,
    ep_key: &str,
    sub_pref: Option<&str>,
) -> Vec<String> {
    if let Some(pref) = sub_pref.map(|s| s.trim().to_ascii_lowercase()) {
        if pref == "off" || pref == "none" {
            return Vec::new();
        }
    }
    let mut stmt = match conn.prepare_cached(
        "SELECT path, lang FROM linked_subtitles
         WHERE anilist_id = ?1 AND ep_key = ?2
         ORDER BY retimed DESC, id DESC",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let rows: Vec<(String, String)> = match stmt.query_map(params![anilist_id, ep_key], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    }) {
        Ok(r) => r.flatten().collect(),
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (path, lang) in rows {
        if let Some(pref) = sub_pref {
            let p_trim = pref.trim();
            if !p_trim.is_empty()
                && !p_trim.eq_ignore_ascii_case("any")
                && !p_trim.eq_ignore_ascii_case("default")
                && !crate::player::lang_matches_code(&lang, Some(&path), p_trim)
            {
                continue;
            }
        }
        let norm_key = if cfg!(windows) {
            path.replace('/', r"\").to_ascii_lowercase()
        } else {
            path.clone()
        };
        if !seen.insert(norm_key) {
            continue;
        }
        let probe = crate::player::win_long_path(&path);
        if Path::new(&probe).is_file() {
            out.push(if cfg!(windows) {
                path.replace('/', r"\")
            } else {
                path
            });
        }
    }
    out
}

pub fn has_saved_subtitle(conn: &Connection, anilist_id: i64, ep_key: &str) -> bool {
    !episode_subtitle_paths(conn, anilist_id, ep_key).is_empty()
}

pub fn sub_originals_dir(data_dir: &Path, anilist_id: i64) -> PathBuf {
    data_dir.join("sub_originals").join(anilist_id.to_string())
}

/// Prune `linked_subtitles` rows whose file was deleted from disk by the user.
/// Portable `.ja.srt` / `.ja.ass` sidecars in anime library folders are NEVER deleted automatically!
pub fn cleanup_watched_subtitles(conn: &Connection, _data_dir: &Path) -> usize {
    let rows: Vec<(i64, String)> = {
        let Ok(mut stmt) = conn.prepare("SELECT id, path FROM linked_subtitles") else {
            return 0;
        };
        let Ok(mapped) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        else {
            return 0;
        };
        mapped.flatten().collect()
    };

    let mut pruned = 0usize;
    for (id, path) in rows {
        if !Path::new(&path).is_file() {
            if conn.execute("DELETE FROM linked_subtitles WHERE id = ?1", [id]).is_ok() {
                pruned += 1;
            }
        }
    }
    pruned
}

pub fn upsert_linked_subtitle(
    conn: &Connection,
    anilist_id: i64,
    ep_key: &str,
    path: &str,
    lang: &str,
    cc: bool,
    source: &str,
    retimed: bool,
    offset_ms: Option<i64>,
) -> Result<i64> {
    let norm_path: String = if cfg!(windows) {
        path.replace('/', r"\")
    } else {
        path.to_string()
    };
    conn.execute(
        "INSERT INTO linked_subtitles (anilist_id, ep_key, path, lang, cc, source, retimed, offset_ms, content, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)
         ON CONFLICT(anilist_id, ep_key, path) DO UPDATE SET
            lang = excluded.lang,
            cc = excluded.cc,
            source = excluded.source,
            retimed = excluded.retimed,
            offset_ms = COALESCE(excluded.offset_ms, linked_subtitles.offset_ms),
            content = NULL,
            created_at = excluded.created_at",
        params![
            anilist_id,
            ep_key,
            norm_path,
            lang,
            cc as i64,
            source,
            retimed as i64,
            offset_ms,
            now()
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn remove_linked_subtitle(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM linked_subtitles WHERE id = ?1", [id])?;
    Ok(())
}

/// Extract reference subtitle spans from:
/// 1. Embedded Matroska `.mkv` subtitle track (pure Rust, instant).
/// 2. Sibling external subtitle file in the same directory (e.g. `.en.srt` / `.en.ass`).
/// 3. `ffmpeg` CLI fallback (`ffmpeg -v quiet -i <video> -map 0:s:0 -f srt -`).
pub fn extract_reference_spans(
    video_path: &Path,
    target_sub_path: &Path,
) -> Result<(Vec<Span>, String)> {
    // 1. Pure-Rust MKV EBML parser
    if video_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("mkv"))
        .unwrap_or(false)
    {
        if let Ok(res) = extract_mkv_subtitle_spans(video_path) {
            return Ok(res);
        }
    }

    // 2. Sibling external subtitle next to the video
    if let Some(parent) = video_path.parent() {
        let v_stem = video_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p == target_sub_path || !p.is_file() || !is_subtitle_file(&p) {
                    continue;
                }
                let fname = p
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !v_stem.is_empty() && fname.to_lowercase().starts_with(&v_stem) {
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("srt");
                        let spans = parse_subtitle_spans(&content, ext);
                        if spans.len() >= 15 {
                            return Ok((spans, format!("Sibling subtitle ({fname})")));
                        }
                    }
                }
            }
        }
    }

    // 3. ffmpeg fallback (for MP4 / M4V / external containers)
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-v", "quiet", "-i"])
        .arg(video_path)
        .args(["-map", "0:s:0", "-f", "srt", "-"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let spans = parse_subtitle_spans(&text, "srt");
            if spans.len() >= 10 {
                return Ok((spans, "Embedded subtitle stream (via ffmpeg)".to_string()));
            }
        }
    }

    bail!("Could not find reference subtitles in the video container or folder to align against.")
}

/// Retime `sub_path` against `video_path` and write the synchronized subtitle to `out_path`.
pub fn retime_subtitle_file(
    sub_path: &Path,
    video_path: &Path,
    out_path: &Path,
) -> Result<RetimeReport> {
    let raw_bytes =
        read_bytes_shared(sub_path).with_context(|| format!("Reading {}", sub_path.display()))?;
    // Strip UTF-8 BOM if present
    let content = String::from_utf8_lossy(&raw_bytes);
    let content = content.strip_prefix('\u{feff}').unwrap_or(&content);
    let ext = sub_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();

    let target_spans = parse_subtitle_spans(content, &ext);
    if target_spans.len() < 5 {
        bail!(
            "Subtitle file has too few dialogue lines ({}) to auto-retime.",
            target_spans.len()
        );
    }

    let (ref_spans, reference_source) = extract_reference_spans(video_path, sub_path)?;
    let model = align_subtitle_spans(&target_spans, &ref_spans).ok_or_else(|| {
        anyhow!("Could not compute a reliable alignment between target and reference subtitles.")
    })?;

    let retimed_text = rewrite_subtitle_with_model(content, &ext, &model);
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_subtitle(out_path, retimed_text.as_bytes())
        .with_context(|| format!("Writing retimed subtitle to {}", out_path.display()))?;

    Ok(RetimeReport {
        subtitle_path: sub_path.to_string_lossy().to_string(),
        output_path: out_path.to_string_lossy().to_string(),
        offset_ms: model.primary_offset_ms,
        segments: model.segments.len(),
        matched_cues: model.matched_cues,
        total_cues: target_spans.len(),
        reference_source,
        loaded_into_mpv: false,
    })
}

// Keep the previous subtitle intact until the replacement is fully written.
fn write_subtitle(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if bytes.is_empty() {
        bail!("Cannot save an empty subtitle to {}", path.display());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("Cannot create a subtitle in {}", parent.display()))?;
    staged.write_all(bytes).and_then(|_| staged.as_file().sync_all())
        .with_context(|| format!("Cannot write subtitle {}", path.display()))?;
    staged.persist(path)
        .with_context(|| format!("Cannot replace subtitle {}", path.display()))?;
    Ok(())
}

/// Extract all subtitle files (`.srt`, `.ass`, `.ssa`, `.vtt`) from a `.zip` archive into `dest_dir`.
pub fn extract_subtitles_from_zip(zip_bytes: &[u8], dest_dir: &Path) -> Result<Vec<PathBuf>> {
    const MAX_SUB_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
    const MAX_TOTAL_UNCOMP_BYTES: u64 = 64 * 1024 * 1024;

    std::fs::create_dir_all(dest_dir)?;
    let mut extracted = Vec::new();
    let mut total_written = 0u64;

    for entry in iter_zip_entries(zip_bytes)? {
        if entry.name.ends_with('/') || entry.name.ends_with('\\') {
            continue;
        }
        let Some(base_name) = Path::new(&entry.name)
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
        else {
            continue;
        };
        if base_name.starts_with('.') || !is_subtitle_file(Path::new(&base_name)) {
            continue;
        }
        let Ok(out_bytes) = entry.decompress(MAX_SUB_ENTRY_BYTES) else {
            continue;
        };
        total_written = total_written.saturating_add(out_bytes.len() as u64);
        if total_written > MAX_TOTAL_UNCOMP_BYTES {
            bail!("Subtitle ZIP archive exceeds maximum total extracted size (64 MiB)");
        }
        let out_path = dest_dir.join(&base_name);
        if !out_bytes.is_empty() {
            write_subtitle(&out_path, &out_bytes)?;
            extracted.push(out_path);
        }
    }

    Ok(extracted)
}

// ---------------------------------------------------------------------------
// 3. Jimaku Subtitle Fetcher API Client
// ---------------------------------------------------------------------------

pub fn get_jimaku_api_key(conn: &Connection) -> Option<String> {
    db::get_setting(conn, "pref.jimaku_api_key")
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Remove any old `.ja.*` / `.jpn.*` sidecars next to `video_path` (except `keep_path`) so replacing
/// a `.ja.ass` with a `.ja.srt` (or vice-versa) never leaves stale duplicate sidecars on disk!
fn remove_stale_ja_sidecars_on_disk(video_path: &Path, keep_path: &Path) {
    let Some(parent) = video_path.parent() else {
        return;
    };
    let Some(stem) = video_path.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    for ext in ["srt", "ass", "ssa", "vtt"] {
        for cc in [false, true] {
            let cand = build_target_sub_path(video_path, "ja", cc, ext);
            if cand != keep_path && cand.is_file() {
                let _ = std::fs::remove_file(&cand);
            }
        }
        let jpn_cand = parent.join(format!("{stem}.jpn.{ext}"));
        if jpn_cand != keep_path && jpn_cand.is_file() {
            let _ = std::fs::remove_file(&jpn_cand);
        }
    }
}

/// Retime `sub_path` against already-parsed reference cues using piecewise Alass alignment.
pub fn retime_subtitle_against_reference_cues(
    sub_path: &Path,
    ref_cues: &[SubtitleCue],
    out_path: &Path,
    reference_label: &str,
) -> Result<RetimeReport> {
    let raw_bytes =
        std::fs::read(sub_path).with_context(|| format!("Reading {}", sub_path.display()))?;
    let content = String::from_utf8_lossy(&raw_bytes);
    let content = content.strip_prefix('\u{feff}').unwrap_or(&content);
    let ext = sub_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();

    let target_spans = parse_subtitle_spans(content, &ext);
    if target_spans.len() < 5 {
        bail!(
            "Subtitle file has too few dialogue lines ({}) to auto-retime.",
            target_spans.len()
        );
    }

    let mut ref_spans: Vec<Span> = ref_cues
        .iter()
        .filter(|c| c.end_ms > c.start_ms && (c.end_ms - c.start_ms) <= 15_000)
        .map(|c| Span {
            start_ms: c.start_ms,
            end_ms: c.end_ms,
        })
        .collect();
    ref_spans.sort_by_key(|s| s.start_ms);
    ref_spans.dedup_by(|a, b| (a.start_ms - b.start_ms).abs() < 40);
    if ref_spans.len() < 8 {
        bail!(
            "Reference subtitle track has too few dialogue cues ({}) to align against.",
            ref_spans.len()
        );
    }

    let model = align_subtitle_spans(&target_spans, &ref_spans).ok_or_else(|| {
        anyhow!("Could not compute a reliable alignment between Jimaku and stream subtitles.")
    })?;

    let retimed_text = rewrite_subtitle_with_model(content, &ext, &model);
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_subtitle(out_path, retimed_text.as_bytes())
        .with_context(|| format!("Writing retimed subtitle to {}", out_path.display()))?;

    Ok(RetimeReport {
        subtitle_path: sub_path.to_string_lossy().to_string(),
        output_path: out_path.to_string_lossy().to_string(),
        offset_ms: model.primary_offset_ms,
        segments: model.segments.len(),
        matched_cues: model.matched_cues,
        total_cues: target_spans.len(),
        reference_source: reference_label.to_string(),
        loaded_into_mpv: false,
    })
}

/// Compute the next retry delay (in seconds) for a newly aired episode waiting on Jimaku subs:
/// - Every 30 minutes for the first 24 hours (`age < 86_400`)
/// - Every 6 hours for the next 3 days (`age < 4 * 86_400`)
/// - `None` after 4 days total
pub fn compute_next_jimaku_retry_delay(first_queued_at: i64, now_ts: i64) -> Option<i64> {
    let age = (now_ts - first_queued_at).max(0);
    if age < 86_400 {
        Some(30 * 60)
    } else if age < 4 * 86_400 {
        Some(6 * 3600)
    } else {
        None
    }
}

/// Discover an existing portable Japanese sidecar (e.g. `<Stem>.ja.srt` / `<Stem>.ja.ass`) next to `video_path`.
pub fn discover_existing_ja_sidecar(video_path: &Path) -> Option<PathBuf> {
    let parent = video_path.parent()?;
    let stem = video_path.file_stem()?.to_str()?;
    for ext in ["srt", "ass", "ssa", "vtt"] {
        for cc in [false, true] {
            let cand = build_target_sub_path(video_path, "ja", cc, ext);
            if cand.is_file() {
                return Some(cand);
            }
        }
        let jpn_cand = parent.join(format!("{stem}.jpn.{ext}"));
        if jpn_cand.is_file() {
            return Some(jpn_cand);
        }
    }
    None
}

fn compute_prequel_offset(conn: &Connection, anilist_id: i64) -> i64 {
    let from_abs: Option<i64> = conn
        .query_row(
            "SELECT MIN(absolute_number - number)
             FROM episodes
             WHERE anilist_id = ?1 AND is_special = 0 AND absolute_number IS NOT NULL AND absolute_number > number",
            [anilist_id],
            |r| r.get::<_, Option<i64>>(0),
        )
        .ok()
        .flatten();
    if let Some(off) = from_abs.filter(|&o| o > 0) {
        return off;
    }

    let mut prequel_offset = 0i64;
    let mut cur = anilist_id;
    let mut visited = HashSet::new();
    visited.insert(cur);
    while let Ok(Some((pre_id, pre_eps))) = conn
        .query_row(
            "SELECT r.related_id, COALESCE(m.episodes, r.episodes, 0)
             FROM media_relations r
             LEFT JOIN media m ON m.anilist_id = r.related_id
             WHERE r.anilist_id = ?1 AND r.relation_type = 'PREQUEL'
               AND COALESCE(r.format, '') IN ('TV', 'TV_SHORT', 'ONA')
             LIMIT 1",
            [cur],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
    {
        if !visited.insert(pre_id) {
            break;
        }
        if pre_eps > 0 {
            prequel_offset += pre_eps;
        }
        cur = pre_id;
    }
    prequel_offset
}

/// Validate `linked_subtitles` rows for `(anilist_id, ep_key)` without rolling back valid retimed files (`H-12`).
/// Only recovers missing retimed files if deleted from disk and prunes clearly mismatched `pack/` rows after
/// checking `absolute_number`, TVDB season/episode, and franchise prequel offsets.
fn heal_linked_subtitles_for_episode(conn: &Connection, anilist_id: i64, ep_key: &str) {
    let Ok(mut stmt) = conn.prepare_cached(
        "SELECT id, path FROM linked_subtitles WHERE anilist_id = ?1 AND ep_key = ?2",
    ) else {
        return;
    };
    let rows: Vec<(i64, String)> = stmt
        .query_map(params![anilist_id, ep_key], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();

    if rows.is_empty() {
        return;
    }

    let ep_meta: Option<(i64, Option<i64>, Option<i64>, Option<i64>)> = conn
        .query_row(
            "SELECT number, tvdb_season, tvdb_episode, absolute_number
             FROM episodes WHERE anilist_id = ?1 AND ep_key = ?2 LIMIT 1",
            params![anilist_id, ep_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .ok()
        .flatten();
    let prequel_offset = compute_prequel_offset(conn, anilist_id);

    for (row_id, path_str) in rows {
        let p = Path::new(&path_str);
        let Some(parent) = p.parent() else { continue };
        let fname = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();

        // Only if a retimed cache file was deleted from disk while `pack/{orig_fname}` still exists, point back to it.
        let retimed_prefix = format!("ep{ep_key}_retimed_");
        if !p.is_file() {
            if let Some(orig_fname) = fname.strip_prefix(&retimed_prefix) {
                let pack_cand = parent.join("pack").join(orig_fname);
                if pack_cand.is_file() {
                    let clean_str = pack_cand.to_string_lossy().to_string();
                    let _ = conn.execute(
                        "UPDATE linked_subtitles SET path = ?1, retimed = 0, offset_ms = NULL WHERE id = ?2",
                        params![clean_str, row_id],
                    );
                }
            }
            continue;
        }

        // If this file came from `.../pack/{fname}`, verify its detected episode matches `ep_key`, `absolute_number`, TVDB, or prequel offset.
        if parent.file_name().and_then(|n| n.to_str()) == Some("pack") {
            if let Some(parsed) = parse_subtitle_filename(fname) {
                if let Some(det_ep) = parsed.episode {
                    let mut matches_ep = det_ep.to_string() == ep_key;
                    if !matches_ep {
                        if let Some((num, tvdb_s, tvdb_e, abs_num)) = ep_meta {
                            if det_ep == num || abs_num == Some(det_ep) {
                                matches_ep = true;
                            } else if let Some(s) = parsed.season {
                                if tvdb_s == Some(s) && tvdb_e == Some(det_ep) {
                                    matches_ep = true;
                                }
                            }
                            if !matches_ep
                                && prequel_offset > 0
                                && det_ep == num + prequel_offset
                            {
                                matches_ep = true;
                            }
                        } else if let Ok(ep_num) = ep_key.parse::<i64>() {
                            if prequel_offset > 0 && det_ep == ep_num + prequel_offset {
                                matches_ep = true;
                            }
                        }
                    }
                    if !matches_ep {
                        let _ = conn.execute("DELETE FROM linked_subtitles WHERE id = ?1", [row_id]);
                    }
                }
            }
        }
    }
}

/// Load external subtitle cues for an episode (either from linked subtitles in DB or sibling `.srt`/`.ass` files).
pub fn candidate_subtitle_paths_for_episode(
    conn: &Connection,
    anilist_id: i64,
    ep_key: &str,
) -> Vec<String> {
    heal_linked_subtitles_for_episode(conn, anilist_id, ep_key);
    episode_subtitle_paths(conn, anilist_id, ep_key)
}

pub fn load_cues_from_candidates(
    mut candidate_paths: Vec<String>,
    video_path: &str,
) -> (Option<String>, Vec<SubtitleCue>) {
    let vpath = Path::new(video_path);
    if let (Some(parent), Some(stem)) = (vpath.parent(), vpath.file_stem().and_then(|s| s.to_str()))
    {
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !SUB_EXTENSIONS.iter().any(|s| s.eq_ignore_ascii_case(ext)) {
                    continue;
                }
                let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if fname.starts_with(stem) {
                    let p_str = p.to_string_lossy().to_string();
                    if !candidate_paths.contains(&p_str) {
                        candidate_paths.push(p_str);
                    }
                }
            }
        }
    }

    for sub_path in candidate_paths {
        let p = Path::new(&sub_path);
        if p.is_file() {
            let cues = parse_subtitle_file_cues(p);
            if !cues.is_empty() {
                return (Some(sub_path), cues);
            }
        }
    }
    (None, Vec::new())
}
