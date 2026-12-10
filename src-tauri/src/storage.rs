//! Storage Management System for Kyomi Desktop (`興味`):
//! - Per-drive free/total disk space & library footprint breakdown
//! - Safe Recycle Bin / permanent deletion with library-root containment guard
//! - Same-directory companion subtitle cleanup (never touching separate Local Subtitle Folders)
//! - Upward empty-subfolder pruning (strictly never removing configured library roots)
//! - Watch-history, immersion stats, vocabulary & AniList preservation
//! - Player-only watched-episode auto-delete queue with configurable grace window & qBittorrent safety

use crate::db::{self, now};
use crate::qbit::{self, AffectedTorrent};
use crate::service::{normalize_disk_path_key, AppState};
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const COMPANION_SUB_EXTS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup"];

// ---------------------------------------------------------------------------
// Public DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveStorage {
    pub label: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub library_bytes: u64,
    pub folder_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowStorageSummary {
    pub anilist_id: i64,
    pub title_english: Option<String>,
    pub title_romaji: Option<String>,
    pub title_native: Option<String>,
    pub cover_path: Option<String>,
    pub cover_url: Option<String>,
    pub total_bytes: i64,
    pub watched_bytes: i64,
    pub watched_count: usize,
    pub unwatched_bytes: i64,
    pub unwatched_count: usize,
    pub extras_bytes: i64,
    pub extras_count: usize,
    pub other_bytes: i64,
    pub other_count: usize,
    pub protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingAutoDeleteItem {
    pub file_id: i64,
    pub anilist_id: i64,
    pub show_title: String,
    pub ep_key: String,
    pub file_name: String,
    pub size: i64,
    pub delete_after: i64,
    pub queued_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageOverview {
    pub drives: Vec<DriveStorage>,
    pub total_library_bytes: i64,
    pub unwatched_bytes: i64,
    pub watched_bytes: i64,
    pub reclaimable_watched_bytes: i64,
    pub reclaimable_watched_count: usize,
    pub extras_bytes: i64,
    pub reclaimable_extras_bytes: i64,
    pub reclaimable_extras_count: usize,
    pub other_bytes: i64,
    pub artwork_cache_bytes: u64,
    pub shows: Vec<ShowStorageSummary>,
    pub pending_auto_delete: Vec<PendingAutoDeleteItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowStorageDetail {
    pub anilist_id: i64,
    pub total_bytes: i64,
    pub total_count: usize,
    pub watched_bytes: i64,
    pub watched_count: usize,
    pub unwatched_bytes: i64,
    pub unwatched_count: usize,
    pub extras_bytes: i64,
    pub extras_count: usize,
    pub other_bytes: i64,
    pub other_count: usize,
    pub protected: bool,
    pub pending_auto_delete: Vec<PendingAutoDeleteItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeleteScope {
    Files {
        #[serde(rename = "fileIds")]
        file_ids: Vec<i64>,
    },
    ShowWatched {
        #[serde(rename = "anilistId")]
        anilist_id: i64,
    },
    ShowExtras {
        #[serde(rename = "anilistId")]
        anilist_id: i64,
    },
    ShowAll {
        #[serde(rename = "anilistId")]
        anilist_id: i64,
    },
    AllWatched,
    AllExtras,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePreview {
    pub video_count: usize,
    pub sidecar_count: usize,
    pub total_bytes: i64,
    pub delete_mode: String,
    pub affected_torrents: Vec<AffectedTorrent>,
    pub skipped_protected_shows: usize,
    pub active_playback_skipped: usize,
    pub sample_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteReport {
    pub deleted_videos: usize,
    pub deleted_sidecars: usize,
    pub freed_bytes: i64,
    pub pruned_dirs: usize,
    pub torrents_updated: usize,
    pub failed_paths: Vec<String>,
    pub delete_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkCacheClearReport {
    pub deleted_files: usize,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoDeleteEvent {
    pub anilist_id: i64,
    pub show_title: String,
    pub ep_key: String,
    pub freed_bytes: i64,
    pub delete_mode: String,
}

// ---------------------------------------------------------------------------
// Preference helpers
// ---------------------------------------------------------------------------

pub fn is_auto_delete_enabled(conn: &Connection) -> bool {
    db::get_setting(conn, "pref.storage_auto_delete_watched")
        .ok()
        .flatten()
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

pub fn auto_delete_delay_secs(conn: &Connection) -> i64 {
    match db::get_setting(conn, "pref.storage_auto_delete_delay")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("24h") => 24 * 3600,
        Some("7d") => 7 * 24 * 3600,
        _ => 0,
    }
}

pub fn delete_mode_pref(conn: &Connection) -> String {
    match db::get_setting(conn, "pref.storage_delete_mode")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("permanent") => "permanent".to_string(),
        _ => "trash".to_string(),
    }
}

pub fn is_media_protected(conn: &Connection, anilist_id: i64) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM storage_protected_media WHERE anilist_id = ?1)",
        [anilist_id],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}

pub fn set_media_protected(conn: &Connection, anilist_id: i64, protected: bool) -> Result<()> {
    if protected {
        conn.execute(
            "INSERT INTO storage_protected_media (anilist_id, protected_at)
             VALUES (?1, ?2)
             ON CONFLICT(anilist_id) DO UPDATE SET protected_at = excluded.protected_at",
            params![anilist_id, now()],
        )?;
        // Immediately cancel any pending auto-delete items for this show
        conn.execute(
            "DELETE FROM storage_auto_delete_queue WHERE anilist_id = ?1",
            [anilist_id],
        )?;
    } else {
        conn.execute(
            "DELETE FROM storage_protected_media WHERE anilist_id = ?1",
            [anilist_id],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Path safety & drive helpers
// ---------------------------------------------------------------------------

fn canonical_norm_key(path: &Path) -> String {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return normalize_disk_path_key(&canon);
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(canon_parent) = std::fs::canonicalize(parent) {
            return normalize_disk_path_key(&canon_parent.join(name));
        }
    }
    normalize_disk_path_key(path)
}

fn load_normalized_library_roots(conn: &Connection) -> Vec<String> {
    let Ok(mut stmt) = conn.prepare("SELECT path FROM library_folders") else {
        return Vec::new();
    };
    let Ok(iter) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
        return Vec::new();
    };
    let mut roots: Vec<String> = iter
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .map(|p| canonical_norm_key(Path::new(&p)))
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Strictly validates that `candidate` lies strictly INSIDE one of the user's configured
/// `library_folders` roots (never outside, never equal to a root itself, and never traversing `..`).
pub fn is_path_inside_library_roots(candidate: &Path, normalized_roots: &[String]) -> bool {
    if normalized_roots.is_empty() {
        return false;
    }
    if candidate.as_os_str().is_empty() {
        return false;
    }
    if candidate
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }
    let norm = canonical_norm_key(candidate);
    if norm.is_empty() {
        return false;
    }
    normalized_roots.iter().any(|root| {
        !root.is_empty() && norm != *root && norm.starts_with(&format!("{root}/"))
    })
}

fn drive_root_label(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw
        .strip_prefix(r"\\?\")
        .or_else(|| raw.strip_prefix("//?/"))
        .unwrap_or(&raw);
    let b = stripped.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return format!("{}:\\", (b[0] as char).to_ascii_uppercase());
    }
    if stripped.starts_with(r"\\") || stripped.starts_with("//") {
        let norm = stripped.replace('\\', "/");
        let trimmed = norm.trim_start_matches('/');
        let mut parts = trimmed.split('/');
        if let (Some(host), Some(share)) = (parts.next(), parts.next()) {
            return format!("\\\\{host}\\{share}\\");
        }
    }
    "/".to_string()
}

#[cfg(windows)]
fn query_disk_space(root_path: &str) -> Option<(u64, u64)> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lpDirectoryName: *const u16,
            lpFreeBytesAvailableToCaller: *mut u64,
            lpTotalNumberOfBytes: *mut u64,
            lpTotalNumberOfFreeBytes: *mut u64,
        ) -> i32;
    }

    let wide: Vec<u16> = OsStr::new(root_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_avail: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_free: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_avail,
            &mut total_bytes,
            &mut total_free,
        )
    };
    if ok != 0 && total_bytes > 0 {
        Some((free_avail, total_bytes))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn query_disk_space(_root_path: &str) -> Option<(u64, u64)> {
    None
}

fn dir_size_bytes(root: &Path) -> u64 {
    if !root.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if entry.file_type().is_file() {
            total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
        }
    }
    total
}

fn artwork_cache_size(data_dir: &Path) -> u64 {
    let img_dir = data_dir.join("images");
    ["covers", "banners", "logos", "thumbs"]
        .iter()
        .map(|sub| dir_size_bytes(&img_dir.join(sub)))
        .sum()
}

// ---------------------------------------------------------------------------
// Classification & inspection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct LocalFileRecord {
    id: i64,
    path: String,
    size: i64,
    anilist_id: Option<i64>,
    ep_key: Option<String>,
    is_extra: bool,
    is_watched: bool,
}

fn is_file_extra(special_hint: Option<&str>, parsed_json: &str) -> bool {
    special_hint == Some("extra") || parsed_json.contains("\"extra\":true")
}

fn load_all_local_files(conn: &Connection) -> Result<Vec<LocalFileRecord>> {
    let mut watched_set: HashSet<(i64, String)> = HashSet::new();
    {
        let mut ws = conn.prepare("SELECT anilist_id, ep_key FROM watch_state")?;
        let rows = ws.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows.flatten() {
            watched_set.insert(row);
        }
    }

    let mut stmt = conn.prepare(
        "SELECT id, path, size, anilist_id, ep_key, special_hint, parsed FROM local_files",
    )?;
    let rows = stmt.query_map([], |r| {
        let id: i64 = r.get(0)?;
        let path: String = r.get(1)?;
        let size: i64 = r.get::<_, i64>(2)?.max(0);
        let anilist_id: Option<i64> = r.get(3)?;
        let ep_key: Option<String> = r.get(4)?;
        let special_hint: Option<String> = r.get(5)?;
        let parsed: String = r.get(6)?;
        Ok((id, path, size, anilist_id, ep_key, special_hint, parsed))
    })?;

    let mut out = Vec::new();
    for row in rows.flatten() {
        let (id, path, size, anilist_id, ep_key, special_hint, parsed) = row;
        let is_extra = is_file_extra(special_hint.as_deref(), &parsed);
        let is_watched = !is_extra
            && match (anilist_id, ep_key.as_ref()) {
                (Some(aid), Some(ek)) => watched_set.contains(&(aid, ek.clone())),
                _ => false,
            };
        out.push(LocalFileRecord {
            id,
            path,
            size,
            anilist_id,
            ep_key,
            is_extra,
            is_watched,
        });
    }
    Ok(out)
}

fn load_protected_set(conn: &Connection) -> HashSet<i64> {
    let Ok(mut stmt) = conn.prepare("SELECT anilist_id FROM storage_protected_media") else {
        return HashSet::new();
    };
    let Ok(iter) = stmt.query_map([], |r| r.get::<_, i64>(0)) else {
        return HashSet::new();
    };
    iter.flatten().collect()
}

fn load_pending_auto_delete(
    conn: &Connection,
    filter_anilist_id: Option<i64>,
) -> Vec<PendingAutoDeleteItem> {
    let sql = if filter_anilist_id.is_some() {
        "SELECT q.file_id, q.anilist_id,
                COALESCE(m.title_english, m.title_romaji, m.title_native, 'Anime'),
                q.ep_key, q.path, COALESCE(lf.size, 0), q.delete_after, q.queued_at
         FROM storage_auto_delete_queue q
         LEFT JOIN local_files lf ON lf.id = q.file_id
         LEFT JOIN media m ON m.anilist_id = q.anilist_id
         WHERE q.anilist_id = ?1
         ORDER BY q.delete_after ASC"
    } else {
        "SELECT q.file_id, q.anilist_id,
                COALESCE(m.title_english, m.title_romaji, m.title_native, 'Anime'),
                q.ep_key, q.path, COALESCE(lf.size, 0), q.delete_after, q.queued_at
         FROM storage_auto_delete_queue q
         LEFT JOIN local_files lf ON lf.id = q.file_id
         LEFT JOIN media m ON m.anilist_id = q.anilist_id
         ORDER BY q.delete_after ASC"
    };
    let Ok(mut stmt) = conn.prepare(sql) else {
        return Vec::new();
    };
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<PendingAutoDeleteItem> {
        let path: String = r.get(4)?;
        let file_name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(path);
        Ok(PendingAutoDeleteItem {
            file_id: r.get(0)?,
            anilist_id: r.get(1)?,
            show_title: r.get(2)?,
            ep_key: r.get(3)?,
            file_name,
            size: r.get::<_, i64>(5)?.max(0),
            delete_after: r.get(6)?,
            queued_at: r.get(7)?,
        })
    };
    if let Some(aid) = filter_anilist_id {
        stmt.query_map([aid], map_row)
            .ok()
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    } else {
        stmt.query_map([], map_row)
            .ok()
            .map(|it| it.flatten().collect())
            .unwrap_or_default()
    }
}

pub fn get_storage_overview(conn: &Connection, data_dir: &Path) -> Result<StorageOverview> {
    let files = load_all_local_files(conn)?;
    let protected = load_protected_set(conn);

    // Map drive root -> (folder_count, library_bytes)
    let mut drive_map: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    {
        let mut stmt = conn.prepare("SELECT path FROM library_folders")?;
        let folders = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for folder in folders.flatten() {
            if folder.trim().is_empty() {
                continue;
            }
            let lbl = drive_root_label(Path::new(&folder));
            let entry = drive_map.entry(lbl).or_insert((0, 0));
            entry.0 += 1;
        }
    }

    let mut total_library_bytes = 0i64;
    let mut unwatched_bytes = 0i64;
    let mut watched_bytes = 0i64;
    let mut reclaimable_watched_bytes = 0i64;
    let mut reclaimable_watched_count = 0usize;
    let mut extras_bytes = 0i64;
    let mut reclaimable_extras_bytes = 0i64;
    let mut reclaimable_extras_count = 0usize;
    let mut other_bytes = 0i64;

    let mut by_show: HashMap<i64, ShowStorageSummary> = HashMap::new();

    for f in &files {
        total_library_bytes += f.size;
        let dlbl = drive_root_label(Path::new(&f.path));
        if let Some(entry) = drive_map.get_mut(&dlbl) {
            entry.1 = entry.1.saturating_add(f.size as u64);
        }

        let is_prot = f
            .anilist_id
            .map(|aid| protected.contains(&aid))
            .unwrap_or(false);

        if f.is_extra {
            extras_bytes += f.size;
            if !is_prot {
                reclaimable_extras_bytes += f.size;
                reclaimable_extras_count += 1;
            }
        } else if f.ep_key.is_some() && f.anilist_id.is_some() {
            if f.is_watched {
                watched_bytes += f.size;
                if !is_prot {
                    reclaimable_watched_bytes += f.size;
                    reclaimable_watched_count += 1;
                }
            } else {
                unwatched_bytes += f.size;
            }
        } else {
            other_bytes += f.size;
        }

        if let Some(aid) = f.anilist_id {
            let s = by_show.entry(aid).or_insert_with(|| ShowStorageSummary {
                anilist_id: aid,
                title_english: None,
                title_romaji: None,
                title_native: None,
                cover_path: None,
                cover_url: None,
                total_bytes: 0,
                watched_bytes: 0,
                watched_count: 0,
                unwatched_bytes: 0,
                unwatched_count: 0,
                extras_bytes: 0,
                extras_count: 0,
                other_bytes: 0,
                other_count: 0,
                protected: protected.contains(&aid),
            });
            s.total_bytes += f.size;
            if f.is_extra {
                s.extras_bytes += f.size;
                s.extras_count += 1;
            } else if f.ep_key.is_some() {
                if f.is_watched {
                    s.watched_bytes += f.size;
                    s.watched_count += 1;
                } else {
                    s.unwatched_bytes += f.size;
                    s.unwatched_count += 1;
                }
            } else {
                s.other_bytes += f.size;
                s.other_count += 1;
            }
        }
    }

    // Hydrate media metadata for every show with local files
    {
        let mut stmt = conn.prepare(
            "SELECT title_english, title_romaji, title_native, cover_path, cover_url
             FROM media WHERE anilist_id = ?1",
        )?;
        for (aid, summary) in &mut by_show {
            if let Ok(Some((en, ro, na, cp, cu))) = stmt
                .query_row([*aid], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                })
                .optional()
            {
                summary.title_english = en;
                summary.title_romaji = ro;
                summary.title_native = na;
                summary.cover_path = cp;
                summary.cover_url = cu;
            }
        }
    }

    let mut shows: Vec<ShowStorageSummary> = by_show.into_values().collect();
    shows.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| a.anilist_id.cmp(&b.anilist_id))
    });

    let mut drives: Vec<DriveStorage> = Vec::new();
    for (label, (folder_count, library_bytes)) in drive_map {
        let (free_bytes, total_bytes) = query_disk_space(&label).unwrap_or((0, 0));
        drives.push(DriveStorage {
            label,
            free_bytes,
            total_bytes,
            library_bytes,
            folder_count,
        });
    }

    let artwork_cache_bytes = artwork_cache_size(data_dir);
    let pending_auto_delete = load_pending_auto_delete(conn, None);

    Ok(StorageOverview {
        drives,
        total_library_bytes,
        unwatched_bytes,
        watched_bytes,
        reclaimable_watched_bytes,
        reclaimable_watched_count,
        extras_bytes,
        reclaimable_extras_bytes,
        reclaimable_extras_count,
        other_bytes,
        artwork_cache_bytes,
        shows,
        pending_auto_delete,
    })
}

pub fn get_show_storage(conn: &Connection, anilist_id: i64) -> Result<ShowStorageDetail> {
    let files = load_all_local_files(conn)?;
    let protected = is_media_protected(conn, anilist_id);
    let mut detail = ShowStorageDetail {
        anilist_id,
        total_bytes: 0,
        total_count: 0,
        watched_bytes: 0,
        watched_count: 0,
        unwatched_bytes: 0,
        unwatched_count: 0,
        extras_bytes: 0,
        extras_count: 0,
        other_bytes: 0,
        other_count: 0,
        protected,
        pending_auto_delete: load_pending_auto_delete(conn, Some(anilist_id)),
    };

    for f in files.into_iter().filter(|f| f.anilist_id == Some(anilist_id)) {
        detail.total_bytes += f.size;
        detail.total_count += 1;
        if f.is_extra {
            detail.extras_bytes += f.size;
            detail.extras_count += 1;
        } else if f.ep_key.is_some() {
            if f.is_watched {
                detail.watched_bytes += f.size;
                detail.watched_count += 1;
            } else {
                detail.unwatched_bytes += f.size;
                detail.unwatched_count += 1;
            }
        } else {
            detail.other_bytes += f.size;
            detail.other_count += 1;
        }
    }

    Ok(detail)
}

// ---------------------------------------------------------------------------
// Target resolution & same-directory companion subtitle discovery
// ---------------------------------------------------------------------------

struct ResolvedDeletionPlan {
    videos: Vec<LocalFileRecord>,
    sidecars: Vec<(PathBuf, u64)>,
    skipped_protected_shows: usize,
    active_playback_skipped: usize,
    total_bytes: i64,
}

fn discover_same_dir_sidecars(
    conn: &Connection,
    video: &LocalFileRecord,
    normalized_roots: &[String],
    seen_keys: &mut HashSet<String>,
) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    let vpath = Path::new(&video.path);
    let Some(vdir) = vpath.parent() else {
        return found;
    };
    let vdir_key = canonical_norm_key(vdir);

    let mut consider = |p: PathBuf| {
        if !p.is_file() {
            return;
        }
        let Some(parent) = p.parent() else { return };
        // Strictly same directory as the video file — NEVER touch external Local Subtitle Folders!
        if canonical_norm_key(parent) != vdir_key {
            return;
        }
        if !is_path_inside_library_roots(&p, normalized_roots) {
            return;
        }
        let key = canonical_norm_key(&p);
        if seen_keys.insert(key) {
            let sz = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            found.push((p, sz));
        }
    };

    // 1. Linked subtitles recorded in SQLite for this episode that live beside the video
    if let (Some(aid), Some(ek)) = (video.anilist_id, video.ep_key.as_deref()) {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT path FROM linked_subtitles WHERE anilist_id = ?1 AND ep_key = ?2",
        ) {
            if let Ok(iter) = stmt.query_map(params![aid, ek], |r| r.get::<_, String>(0)) {
                for sub_path in iter.flatten() {
                    consider(PathBuf::from(sub_path));
                }
            }
        }
    }

    // 2. Adjacent `<video_stem>*.{srt,ass,ssa,vtt,sub,idx,sup}` files in the same folder
    if let Some(vstem) = vpath.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()) {
        if !vstem.is_empty() {
            let dot_prefix = format!("{vstem}.");
            if let Ok(rd) = std::fs::read_dir(vdir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_file() {
                        continue;
                    }
                    let ext_ok = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| {
                            let low = e.to_ascii_lowercase();
                            COMPANION_SUB_EXTS.contains(&low.as_str())
                        })
                        .unwrap_or(false);
                    if !ext_ok {
                        continue;
                    }
                    let stem_low = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_ascii_lowercase())
                        .unwrap_or_default();
                    if stem_low == vstem || stem_low.starts_with(&dot_prefix) {
                        consider(p);
                    }
                }
            }
        }
    }

    found
}

fn resolve_deletion_plan(
    conn: &Connection,
    scope: &DeleteScope,
    active_playing_key: Option<&str>,
) -> Result<ResolvedDeletionPlan> {
    let all_files = load_all_local_files(conn)?;
    let protected = load_protected_set(conn);
    let normalized_roots = load_normalized_library_roots(conn);

    let mut skipped_protected_aids: HashSet<i64> = HashSet::new();
    let mut selected: Vec<LocalFileRecord> = Vec::new();

    match scope {
        DeleteScope::Files { file_ids } => {
            let wanted: HashSet<i64> = file_ids.iter().copied().collect();
            for f in all_files {
                if wanted.contains(&f.id) {
                    selected.push(f);
                }
            }
        }
        DeleteScope::ShowWatched { anilist_id } => {
            for f in all_files {
                if f.anilist_id == Some(*anilist_id) && f.is_watched && !f.is_extra {
                    selected.push(f);
                }
            }
        }
        DeleteScope::ShowExtras { anilist_id } => {
            for f in all_files {
                if f.anilist_id == Some(*anilist_id) && f.is_extra {
                    selected.push(f);
                }
            }
        }
        DeleteScope::ShowAll { anilist_id } => {
            for f in all_files {
                if f.anilist_id == Some(*anilist_id) {
                    selected.push(f);
                }
            }
        }
        DeleteScope::AllWatched => {
            for f in all_files {
                if f.is_watched && !f.is_extra {
                    if let Some(aid) = f.anilist_id {
                        if protected.contains(&aid) {
                            skipped_protected_aids.insert(aid);
                            continue;
                        }
                    }
                    selected.push(f);
                }
            }
        }
        DeleteScope::AllExtras => {
            for f in all_files {
                if f.is_extra {
                    if let Some(aid) = f.anilist_id {
                        if protected.contains(&aid) {
                            skipped_protected_aids.insert(aid);
                            continue;
                        }
                    }
                    selected.push(f);
                }
            }
        }
    }

    let mut videos: Vec<LocalFileRecord> = Vec::new();
    let mut sidecars: Vec<(PathBuf, u64)> = Vec::new();
    let mut seen_sidecars: HashSet<String> = HashSet::new();
    let mut active_playback_skipped = 0usize;
    let mut total_bytes = 0i64;

    for f in selected {
        let p = Path::new(&f.path);
        if let Some(active_key) = active_playing_key {
            if normalize_disk_path_key(p) == active_key {
                active_playback_skipped += 1;
                continue;
            }
        }
        if !is_path_inside_library_roots(p, &normalized_roots) {
            continue;
        }
        let scs = discover_same_dir_sidecars(conn, &f, &normalized_roots, &mut seen_sidecars);
        for (_, sz) in &scs {
            total_bytes += *sz as i64;
        }
        total_bytes += f.size;
        sidecars.extend(scs);
        videos.push(f);
    }

    Ok(ResolvedDeletionPlan {
        videos,
        sidecars,
        skipped_protected_shows: skipped_protected_aids.len(),
        active_playback_skipped,
        total_bytes,
    })
}

// ---------------------------------------------------------------------------
// Preview & Execute Deletion
// ---------------------------------------------------------------------------

pub async fn preview_delete(st: &AppState, scope: DeleteScope) -> Result<DeletePreview> {
    let active_key = st
        .active_playing_path
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();

    let (plan, delete_mode) = {
        let conn = st.db_read();
        let plan = resolve_deletion_plan(&conn, &scope, active_key.as_deref())?;
        let mode = delete_mode_pref(&conn);
        (plan, mode)
    };

    let video_paths: Vec<PathBuf> = plan
        .videos
        .iter()
        .map(|v| PathBuf::from(&v.path))
        .collect();
    let affected_torrents = qbit::find_torrents_for_paths(st, &video_paths).await;

    let sample_files: Vec<String> = plan
        .videos
        .iter()
        .take(5)
        .map(|v| {
            Path::new(&v.path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| v.path.clone())
        })
        .collect();

    Ok(DeletePreview {
        video_count: plan.videos.len(),
        sidecar_count: plan.sidecars.len(),
        total_bytes: plan.total_bytes,
        delete_mode,
        affected_torrents,
        skipped_protected_shows: plan.skipped_protected_shows,
        active_playback_skipped: plan.active_playback_skipped,
        sample_files,
    })
}

fn remove_single_file_with_retry(path: &Path, permanent: bool) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut last_err = String::new();
    for attempt in 0..3 {
        let res: Result<(), String> = if permanent {
            std::fs::remove_file(path).map_err(|e| e.to_string())
        } else {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                trash::delete(path).map_err(|e| e.to_string())
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                std::fs::remove_file(path).map_err(|e| e.to_string())
            }
        };
        match res {
            Ok(()) => return Ok(()),
            Err(e) => {
                if !path.exists() {
                    return Ok(());
                }
                last_err = e;
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        }
    }
    Err(last_err)
}

fn remove_files_from_disk(paths: &[PathBuf], permanent: bool) -> (HashSet<String>, Vec<String>) {
    let mut succeeded: HashSet<String> = HashSet::new();
    let mut failed: Vec<String> = Vec::new();

    if paths.is_empty() {
        return (succeeded, failed);
    }

    let mut existing: Vec<&PathBuf> = Vec::new();
    for p in paths {
        if !p.exists() {
            succeeded.insert(normalize_disk_path_key(p));
        } else {
            existing.push(p);
        }
    }

    if existing.is_empty() {
        return (succeeded, failed);
    }

    // Fast batch Recycle Bin deletion on desktop when permanent == false
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if !permanent && existing.len() > 1 {
        let batch: Vec<&Path> = existing.iter().map(|p| p.as_path()).collect();
        if trash::delete_all(&batch).is_ok() {
            for p in &existing {
                if !p.exists() {
                    succeeded.insert(normalize_disk_path_key(p));
                }
            }
            let remaining: Vec<&PathBuf> = existing
                .into_iter()
                .filter(|p| !succeeded.contains(&normalize_disk_path_key(p)))
                .collect();
            if remaining.is_empty() {
                return (succeeded, failed);
            }
            for p in remaining {
                match remove_single_file_with_retry(p, false) {
                    Ok(()) => {
                        succeeded.insert(normalize_disk_path_key(p));
                    }
                    Err(_) => failed.push(p.to_string_lossy().to_string()),
                }
            }
            return (succeeded, failed);
        }
    }

    for p in existing {
        match remove_single_file_with_retry(p, permanent) {
            Ok(()) => {
                succeeded.insert(normalize_disk_path_key(p));
            }
            Err(_) => failed.push(p.to_string_lossy().to_string()),
        }
    }

    (succeeded, failed)
}

/// Recursively prune completely empty parent directories upward, strictly stopping before
/// any configured `library_folders` root.
pub fn prune_empty_parent_dirs(start_dirs: &[PathBuf], normalized_roots: &[String]) -> usize {
    let mut candidates: Vec<PathBuf> = start_dirs.to_vec();
    candidates.sort_by_key(|p| std::cmp::Reverse(p.components().count()));

    let mut visited: HashSet<String> = HashSet::new();
    let mut pruned = 0usize;

    for dir in candidates {
        let mut cur = Some(dir.as_path());
        while let Some(d) = cur {
            let norm = canonical_norm_key(d);
            if !visited.insert(norm.clone()) {
                break;
            }
            // Strictly stop at or outside any library root
            if !is_path_inside_library_roots(d, normalized_roots) {
                break;
            }
            if !d.is_dir() {
                break;
            }
            let is_empty = match std::fs::read_dir(d) {
                Ok(mut rd) => rd.next().is_none(),
                Err(_) => false,
            };
            if !is_empty {
                break;
            }
            if std::fs::remove_dir(d).is_ok() {
                pruned += 1;
                cur = d.parent();
            } else {
                break;
            }
        }
    }
    pruned
}

fn cleanup_db_after_delete(
    conn: &Connection,
    deleted_videos: &[LocalFileRecord],
    deleted_sidecars: &[PathBuf],
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;

    let mut affected_eps: HashSet<(i64, String)> = HashSet::new();
    for v in deleted_videos {
        tx.execute("DELETE FROM local_files WHERE id = ?1", [v.id])?;
        tx.execute(
            "DELETE FROM storage_auto_delete_queue WHERE file_id = ?1",
            [v.id],
        )?;
        if let (Some(aid), Some(ek)) = (v.anilist_id, v.ep_key.as_deref()) {
            affected_eps.insert((aid, ek.to_string()));
        }
    }

    for sc in deleted_sidecars {
        let sc_str = sc.to_string_lossy().to_string();
        let sc_norm = normalize_disk_path_key(sc);
        tx.execute("DELETE FROM linked_subtitles WHERE path = ?1", [&sc_str])?;
        // Also catch case/slash variations on Windows
        let matching_ids: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id, path FROM linked_subtitles")?;
            let ids: Vec<i64> = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .flatten()
                .filter(|(_, p)| normalize_disk_path_key(Path::new(p)) == sc_norm)
                .map(|(id, _)| id)
                .collect();
            ids
        };
        for id in matching_ids {
            tx.execute("DELETE FROM linked_subtitles WHERE id = ?1", [id])?;
        }
    }

    // Clear Jimaku retry queue entries for episodes that no longer have any local video files
    for (aid, ek) in affected_eps {
        let remaining: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM local_files WHERE anilist_id = ?1 AND ep_key = ?2",
                params![aid, ek],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if remaining == 0 {
            tx.execute(
                "DELETE FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
                params![aid, ek],
            )?;
        }
    }

    // Clean up orphaned auto-created match_groups that have 0 remaining local files
    tx.execute(
        "DELETE FROM match_groups
         WHERE manual = 0
           AND id NOT IN (SELECT DISTINCT group_id FROM local_files WHERE group_id IS NOT NULL)",
        [],
    )?;

    tx.commit()?;
    Ok(())
}

/// Core deletion pipeline shared by manual UI commands and the auto-delete worker.
pub async fn execute_delete(
    app: &AppHandle,
    st: &Arc<AppState>,
    scope: DeleteScope,
    handle_qbit: bool,
    extra_exclude_path: Option<&str>,
) -> Result<DeleteReport> {
    let active_key = extra_exclude_path
        .map(|p| normalize_disk_path_key(Path::new(p)))
        .or_else(|| {
            st.active_playing_path
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        });

    let (plan, delete_mode, normalized_roots) = {
        let conn = st.db_read();
        let plan = resolve_deletion_plan(&conn, &scope, active_key.as_deref())?;
        let mode = delete_mode_pref(&conn);
        let roots = load_normalized_library_roots(&conn);
        (plan, mode, roots)
    };

    if plan.videos.is_empty() {
        return Ok(DeleteReport {
            deleted_videos: 0,
            deleted_sidecars: 0,
            freed_bytes: 0,
            pruned_dirs: 0,
            torrents_updated: 0,
            failed_paths: Vec::new(),
            delete_mode,
        });
    }

    // Optional qBittorrent priority=0 / torrent removal BEFORE deleting files from disk
    let mut torrents_updated = 0usize;
    if handle_qbit {
        let mut all_paths: Vec<PathBuf> = plan
            .videos
            .iter()
            .map(|v| PathBuf::from(&v.path))
            .collect();
        all_paths.extend(plan.sidecars.iter().map(|(p, _)| p.clone()));
        if let Ok(n) = qbit::handle_torrents_before_delete(st, &all_paths).await {
            torrents_updated = n;
        }
    }

    let permanent = delete_mode == "permanent";
    let mut disk_targets: Vec<PathBuf> = plan
        .videos
        .iter()
        .map(|v| PathBuf::from(&v.path))
        .collect();
    disk_targets.extend(plan.sidecars.iter().map(|(p, _)| p.clone()));

    let roots_clone = normalized_roots.clone();
    let (succeeded_keys, failed_paths, pruned_dirs) = tokio::task::spawn_blocking(move || {
        let (ok_keys, failed) = remove_files_from_disk(&disk_targets, permanent);
        let parent_dirs: Vec<PathBuf> = disk_targets
            .iter()
            .filter(|p| ok_keys.contains(&normalize_disk_path_key(p)))
            .filter_map(|p| p.parent().map(|d| d.to_path_buf()))
            .collect();
        let pruned = prune_empty_parent_dirs(&parent_dirs, &roots_clone);
        (ok_keys, failed, pruned)
    })
    .await
    .map_err(|e| anyhow!("Storage deletion task failed: {e}"))?;

    let mut deleted_videos = Vec::new();
    let mut freed_bytes = 0i64;
    for v in plan.videos {
        if succeeded_keys.contains(&normalize_disk_path_key(Path::new(&v.path))) {
            freed_bytes += v.size;
            deleted_videos.push(v);
        }
    }

    let mut deleted_sidecars = Vec::new();
    for (p, sz) in plan.sidecars {
        if succeeded_keys.contains(&normalize_disk_path_key(&p)) {
            freed_bytes += sz as i64;
            deleted_sidecars.push(p);
        }
    }

    if !deleted_videos.is_empty() || !deleted_sidecars.is_empty() {
        let conn = st.db();
        cleanup_db_after_delete(&conn, &deleted_videos, &deleted_sidecars)?;
        drop(conn);
        let _ = app.emit("library-changed", ());
        crate::backup::mark_dirty();
    }

    Ok(DeleteReport {
        deleted_videos: deleted_videos.len(),
        deleted_sidecars: deleted_sidecars.len(),
        freed_bytes,
        pruned_dirs,
        torrents_updated,
        failed_paths,
        delete_mode,
    })
}

// ---------------------------------------------------------------------------
// Artwork cache cleanup
// ---------------------------------------------------------------------------

pub async fn clear_artwork_cache(
    app: &AppHandle,
    st: &Arc<AppState>,
) -> Result<ArtworkCacheClearReport> {
    let img_dir = st.data_dir.join("images");
    let (deleted_files, freed_bytes) = tokio::task::spawn_blocking(move || {
        let mut count = 0usize;
        let mut bytes = 0u64;
        for sub in ["covers", "banners", "logos", "thumbs"] {
            let p = img_dir.join(sub);
            if !p.is_dir() {
                continue;
            }
            for entry in walkdir::WalkDir::new(&p).into_iter().flatten() {
                if entry.file_type().is_file() {
                    let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    if std::fs::remove_file(entry.path()).is_ok() {
                        count += 1;
                        bytes = bytes.saturating_add(sz);
                    }
                }
            }
            let _ = std::fs::create_dir_all(&p);
        }
        (count, bytes)
    })
    .await
    .map_err(|e| anyhow!("Artwork cleanup failed: {e}"))?;

    {
        let conn = st.db();
        conn.execute_batch(
            "UPDATE media SET cover_path = NULL, banner_path = NULL, logo_path = NULL;
             UPDATE episodes SET thumb_path = NULL;",
        )?;
    }

    let _ = app.emit("library-changed", ());
    Ok(ArtworkCacheClearReport {
        deleted_files,
        freed_bytes,
    })
}

// ---------------------------------------------------------------------------
// Player-only auto-delete queue & background sweep worker
// ---------------------------------------------------------------------------

/// Enqueue a file that was just finished inside Kyomi Player for auto-deletion.
/// Strictly ignored if:
/// - `pref.storage_auto_delete_watched` is off (default),
/// - the episode is an Extra (`extra:...`),
/// - the show is pinned in `storage_protected_media`, or
/// - the path isn't indexed in `local_files`.
pub fn enqueue_player_watched(
    conn: &Connection,
    anilist_id: i64,
    ep_key: &str,
    video_path: &str,
) -> Result<bool> {
    if !is_auto_delete_enabled(conn) {
        return Ok(false);
    }
    if ep_key.starts_with("extra:") || anilist_id <= 0 {
        return Ok(false);
    }
    if is_media_protected(conn, anilist_id) {
        return Ok(false);
    }

    // Resolve `local_files.id` by exact path first, then normalized path match for this `(anilist_id, ep_key)`
    let target_key = normalize_disk_path_key(Path::new(video_path));
    let file_row: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, path FROM local_files WHERE path = ?1",
            [video_path],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .or_else(|| {
            let mut stmt = conn
                .prepare("SELECT id, path FROM local_files WHERE anilist_id = ?1 AND ep_key = ?2")
                .ok()?;
            let mut iter = stmt
                .query_map(params![anilist_id, ep_key], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })
                .ok()?;
            iter.find_map(|res| {
                let (id, p) = res.ok()?;
                if normalize_disk_path_key(Path::new(&p)) == target_key {
                    Some((id, p))
                } else {
                    None
                }
            })
        });

    let Some((file_id, stored_path)) = file_row else {
        return Ok(false);
    };

    let ts = now();
    let delay = auto_delete_delay_secs(conn);
    let delete_after = ts + delay;

    conn.execute(
        "INSERT INTO storage_auto_delete_queue (file_id, anilist_id, ep_key, path, delete_after, queued_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(file_id) DO UPDATE SET
             delete_after = MIN(storage_auto_delete_queue.delete_after, excluded.delete_after)",
        params![file_id, anilist_id, ep_key, stored_path, delete_after, ts],
    )?;

    Ok(true)
}

pub fn cancel_pending_auto_delete(conn: &Connection, file_id: Option<i64>) -> Result<usize> {
    let n = match file_id {
        Some(id) => conn.execute("DELETE FROM storage_auto_delete_queue WHERE file_id = ?1", [id])?,
        None => conn.execute("DELETE FROM storage_auto_delete_queue", [])?,
    };
    Ok(n)
}

/// Reschedule existing pending items when the user changes `pref.storage_auto_delete_delay`.
pub fn reschedule_pending_auto_delete(conn: &Connection) -> Result<()> {
    let delay = auto_delete_delay_secs(conn);
    conn.execute(
        "UPDATE storage_auto_delete_queue SET delete_after = queued_at + ?1",
        [delay],
    )?;
    Ok(())
}

fn auto_delete_sweep_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Process all due items in `storage_auto_delete_queue`.
/// Re-verifies auto-delete setting, show protection, watch_state, active playback, and active/incomplete qBittorrent torrents.
pub async fn process_auto_delete_queue(
    app: &AppHandle,
    st: &Arc<AppState>,
    exclude_path: Option<&str>,
) {
    let _guard = auto_delete_sweep_lock().lock().await;

    let due_items: Vec<(i64, i64, String, String, i64, String)> = {
        let conn = st.db_read();
        if !is_auto_delete_enabled(&conn) {
            return;
        }
        let ts = now();
        let Ok(mut stmt) = conn.prepare(
            "SELECT q.file_id, q.anilist_id, q.ep_key, q.path, q.queued_at,
                    COALESCE(m.title_english, m.title_romaji, m.title_native, 'Anime')
             FROM storage_auto_delete_queue q
             LEFT JOIN media m ON m.anilist_id = q.anilist_id
             WHERE q.delete_after <= ?1
             ORDER BY q.delete_after ASC",
        ) else {
            return;
        };
        let Ok(iter) = stmt.query_map([ts], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) else {
            return;
        };
        iter.flatten().collect()
    };

    if due_items.is_empty() {
        return;
    }

    let exclude_key = exclude_path.map(|p| normalize_disk_path_key(Path::new(p)));

    for (file_id, anilist_id, ep_key, path, queued_at, show_title) in due_items {
        let p = Path::new(&path);
        let p_key = normalize_disk_path_key(p);

        // Never delete while currently playing
        if exclude_key.as_deref() == Some(p_key.as_str()) || st.is_actively_playing_path(p) {
            continue;
        }

        // Re-check DB eligibility (show protected, episode unmarked watched, file already gone, or expired >14 days)
        let eligible = {
            let conn = st.db_read();
            if !is_auto_delete_enabled(&conn) {
                return;
            }
            let file_exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM local_files WHERE id = ?1)",
                    [file_id],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            let still_watched: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM watch_state WHERE anilist_id = ?1 AND ep_key = ?2)",
                    params![anilist_id, &ep_key],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            let protected = is_media_protected(&conn, anilist_id);
            let expired = now() - queued_at > 14 * 86400;
            file_exists && still_watched && !protected && !expired
        };

        if !eligible {
            let conn = st.db();
            let _ = conn.execute(
                "DELETE FROM storage_auto_delete_queue WHERE file_id = ?1",
                [file_id],
            );
            continue;
        }

        // Skip files belonging to an active or incomplete qBittorrent torrent
        if qbit::is_active_or_incomplete_torrent_path(st, p).await {
            crate::klog!(
                "[storage] auto-delete deferred for active/incomplete qBittorrent file: {}",
                path
            );
            continue;
        }

        match execute_delete(
            app,
            st,
            DeleteScope::Files {
                file_ids: vec![file_id],
            },
            false,
            exclude_path,
        )
        .await
        {
            Ok(rep) if rep.deleted_videos > 0 => {
                crate::klog!(
                    "[storage] auto-deleted {} ep {} ({} bytes, mode={})",
                    show_title,
                    ep_key,
                    rep.freed_bytes,
                    rep.delete_mode
                );
                let _ = app.emit(
                    "storage-auto-deleted",
                    AutoDeleteEvent {
                        anilist_id,
                        show_title,
                        ep_key,
                        freed_bytes: rep.freed_bytes,
                        delete_mode: rep.delete_mode,
                    },
                );
            }
            Ok(_) => {}
            Err(e) => {
                crate::klog!("[storage] auto-delete error for {}: {}", path, e);
            }
        }
    }
}

/// Start periodic background worker for delayed auto-delete (`24h` / `7d`) and locked-file retries.
pub fn start_worker(app: AppHandle, st: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            process_auto_delete_queue(&app, &st, None).await;
            tokio::time::sleep(Duration::from_secs(300)).await;
        }
    });
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "kyomi_storage_test_{}_{}",
            tag,
            db::random_hex_token(6)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn setup_test_db(lib_root: &Path) -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::migrate_for_tests(&conn).unwrap();
        db::seed_default_prefs_if_missing(&conn).unwrap();
        conn.execute(
            "INSERT INTO libraries (id, name, kind, created_at) VALUES (1, 'Anime', 'anime', 100)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO library_folders (library_id, path) VALUES (1, ?1)",
            [lib_root.to_string_lossy().to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media (anilist_id, title_english, fetched_at) VALUES (101, 'Frieren', 100)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media (anilist_id, title_english, fetched_at) VALUES (202, 'Bocchii', 100)",
            [],
        )
        .unwrap();
        conn
    }

    #[test]
    fn containment_guard_blocks_outside_and_root_paths() {
        let base = temp_test_dir("guard");
        let lib_root = base.join("Anime");
        let outside = base.join("Outside");
        std::fs::create_dir_all(&lib_root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let inside_file = lib_root.join("Show").join("ep01.mkv");
        std::fs::create_dir_all(inside_file.parent().unwrap()).unwrap();
        std::fs::write(&inside_file, b"video").unwrap();

        let outside_file = outside.join("secret.txt");
        std::fs::write(&outside_file, b"nope").unwrap();

        let conn = setup_test_db(&lib_root);
        let roots = load_normalized_library_roots(&conn);

        assert!(is_path_inside_library_roots(&inside_file, &roots));
        assert!(!is_path_inside_library_roots(&lib_root, &roots));
        assert!(!is_path_inside_library_roots(&outside_file, &roots));
        assert!(!is_path_inside_library_roots(
            &lib_root.join("..").join("Outside").join("secret.txt"),
            &roots
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sidecar_discovery_only_deletes_same_dir_subs_never_external_sub_folder() {
        let base = temp_test_dir("sidecars");
        let lib_root = base.join("Anime");
        let show_dir = lib_root.join("Frieren");
        let ext_sub_dir = base.join("OfflineSubs");
        std::fs::create_dir_all(&show_dir).unwrap();
        std::fs::create_dir_all(&ext_sub_dir).unwrap();

        let ep1 = show_dir.join("Frieren - 01.mkv");
        let ep1_ja = show_dir.join("Frieren - 01.ja.srt");
        let ep1_ass = show_dir.join("Frieren - 01.ja.retime.ass");
        let ep10_ja = show_dir.join("Frieren - 010.ja.srt"); // Must NOT match ep 01!
        let ext_sub = ext_sub_dir.join("Frieren - 01.ja.srt");

        for f in [&ep1, &ep1_ja, &ep1_ass, &ep10_ja, &ext_sub] {
            std::fs::write(f, b"data").unwrap();
        }

        let conn = setup_test_db(&lib_root);
        conn.execute(
            "INSERT INTO local_files (id, library_id, path, size, mtime, parsed, anilist_id, ep_key, added_at)
             VALUES (1, 1, ?1, 1000, 100, '{}', 101, '1', 100)",
            [ep1.to_string_lossy().to_string()],
        )
        .unwrap();
        // Link the external archive subtitle too — must NOT be deleted!
        conn.execute(
            "INSERT INTO linked_subtitles (anilist_id, ep_key, path, lang, source, created_at)
             VALUES (101, '1', ?1, 'ja', 'local_folder', 100)",
            [ext_sub.to_string_lossy().to_string()],
        )
        .unwrap();

        let plan = resolve_deletion_plan(
            &conn,
            &DeleteScope::Files { file_ids: vec![1] },
            None,
        )
        .unwrap();

        let sc_names: HashSet<String> = plan
            .sidecars
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert!(sc_names.contains("Frieren - 01.ja.srt"));
        assert!(sc_names.contains("Frieren - 01.ja.retime.ass"));
        assert!(!sc_names.contains("Frieren - 010.ja.srt"));
        assert!(
            plan.sidecars.iter().all(|(p, _)| p != &ext_sub),
            "External local subtitle folder must never be deleted"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn empty_folder_pruner_removes_empty_subfolders_but_never_library_root() {
        let base = temp_test_dir("prune");
        let lib_root = base.join("Anime");
        let season_dir = lib_root.join("ShowA").join("Season 1");
        let keep_dir = lib_root.join("ShowB");
        std::fs::create_dir_all(&season_dir).unwrap();
        std::fs::create_dir_all(&keep_dir).unwrap();
        std::fs::write(keep_dir.join("ep02.mkv"), b"keep").unwrap();

        let conn = setup_test_db(&lib_root);
        let roots = load_normalized_library_roots(&conn);

        let pruned = prune_empty_parent_dirs(&[season_dir.clone(), keep_dir.clone()], &roots);
        assert_eq!(pruned, 2); // Season 1 + ShowA pruned
        assert!(!season_dir.exists());
        assert!(!lib_root.join("ShowA").exists());
        assert!(keep_dir.exists(), "Non-empty folder must remain");
        assert!(lib_root.exists(), "Library root must NEVER be deleted");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn protected_shows_skipped_in_bulk_cleanup_and_history_preserved() {
        let base = temp_test_dir("prot");
        let lib_root = base.join("Anime");
        let d1 = lib_root.join("Frieren");
        let d2 = lib_root.join("Bocchii");
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        let f1 = d1.join("ep01.mkv");
        let f2 = d2.join("ep01.mkv");
        std::fs::write(&f1, b"1234").unwrap();
        std::fs::write(&f2, b"5678").unwrap();

        let conn = setup_test_db(&lib_root);
        conn.execute(
            "INSERT INTO local_files (id, library_id, path, size, mtime, parsed, anilist_id, ep_key, added_at)
             VALUES (1, 1, ?1, 1000, 100, '{}', 101, '1', 100),
                    (2, 1, ?2, 2000, 100, '{}', 202, '1', 100)",
            params![f1.to_string_lossy().to_string(), f2.to_string_lossy().to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO watch_state (anilist_id, ep_key, watched_at) VALUES (101, '1', 100), (202, '1', 100)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO immersion_daily (day_key, active_seconds, lookup_count, words_tracked, episodes_completed)
             VALUES ('2026-12-10', 1440, 5, 2, 1)",
            [],
        )
        .unwrap();

        set_media_protected(&conn, 202, true).unwrap();

        let plan = resolve_deletion_plan(&conn, &DeleteScope::AllWatched, None).unwrap();
        assert_eq!(plan.videos.len(), 1);
        assert_eq!(plan.videos[0].id, 1);
        assert_eq!(plan.skipped_protected_shows, 1);

        // Simulate DB cleanup after deleting file 1
        cleanup_db_after_delete(&conn, &plan.videos, &[]).unwrap();

        // File 1 removed from local_files, file 2 intact
        let lf_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM local_files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(lf_count, 1);

        // Watch history and immersion stats MUST remain 100% preserved!
        let ws_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM watch_state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ws_count, 2);
        let imm_sec: i64 = conn
            .query_row(
                "SELECT active_seconds FROM immersion_daily WHERE day_key = '2026-12-10'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(imm_sec, 1440);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn auto_delete_queue_respects_toggle_protection_and_delay() {
        let base = temp_test_dir("queue");
        let lib_root = base.join("Anime");
        std::fs::create_dir_all(&lib_root).unwrap();
        let f1 = lib_root.join("ep01.mkv");
        std::fs::write(&f1, b"video").unwrap();

        let conn = setup_test_db(&lib_root);
        conn.execute(
            "INSERT INTO local_files (id, library_id, path, size, mtime, parsed, anilist_id, ep_key, added_at)
             VALUES (1, 1, ?1, 1000, 100, '{}', 101, '1', 100)",
            [f1.to_string_lossy().to_string()],
        )
        .unwrap();

        // Off by default -> must NOT enqueue
        assert!(!enqueue_player_watched(&conn, 101, "1", &f1.to_string_lossy()).unwrap());

        // Turn on with 24h delay
        db::set_setting(&conn, "pref.storage_auto_delete_watched", "1").unwrap();
        db::set_setting(&conn, "pref.storage_auto_delete_delay", "24h").unwrap();

        // Protected show -> must NOT enqueue
        set_media_protected(&conn, 101, true).unwrap();
        assert!(!enqueue_player_watched(&conn, 101, "1", &f1.to_string_lossy()).unwrap());

        // Unprotect -> enqueues with +86400s delete_after
        set_media_protected(&conn, 101, false).unwrap();
        assert!(enqueue_player_watched(&conn, 101, "1", &f1.to_string_lossy()).unwrap());
        let (da, qa): (i64, i64) = conn
            .query_row(
                "SELECT delete_after, queued_at FROM storage_auto_delete_queue WHERE file_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(da - qa, 86400);

        // Protecting later cancels queued deletion immediately
        set_media_protected(&conn, 101, true).unwrap();
        let rem: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM storage_auto_delete_queue",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rem, 0);

        let _ = std::fs::remove_dir_all(&base);
    }
}
