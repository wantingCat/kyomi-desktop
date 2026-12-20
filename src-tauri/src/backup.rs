//! Secret-redacted user-data backups for Kyomi Desktop (`kyomi_backup.json`).
//! Also accepts Kura v1/v2 backup files seamlessly so migrating users keep their watch history!

use crate::db::{now, BackupLibrary};
use crate::service::AppState;
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const FORMAT: u32 = 2;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Backup {
    #[serde(default)]
    pub app: String,
    pub version: u32,
    pub updated_at: i64,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub settings: HashMap<String, String>,
    #[serde(default)]
    pub libraries: Vec<BackupLibrary>,
    #[serde(default)]
    pub watched: Vec<WatchedRow>,
    #[serde(default)]
    pub progress: Vec<ProgressRow>,
    #[serde(default)]
    pub track_prefs: Vec<TrackPrefRow>,
    #[serde(default)]
    pub manual_matches: Vec<ManualMatch>,
    #[serde(default)]
    pub indexers: Vec<IndexerBackupRow>,
    #[serde(default)]
    pub protected_media: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexerBackupRow {
    pub name: String,
    pub kind: String,
    pub search_url: String,
    pub rss_latest_url: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchedRow {
    pub anilist_id: i64,
    pub ep_key: String,
    #[serde(default)]
    pub watched_at_ms: Option<i64>,
    pub watched_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressRow {
    pub anilist_id: i64,
    pub ep_key: String,
    pub position: f64,
    pub duration: f64,
    #[serde(default)]
    pub updated_at_ms: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackPrefRow {
    pub anilist_id: i64,
    pub audio_pref: Option<String>,
    pub sub_pref: Option<String>,
    pub sub_fallback: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualMatch {
    pub library: String,
    pub root: String,
    pub rest: String,
    pub folder_path: Option<String>,
    pub display_name: String,
    pub title_guess: String,
    pub title_full: String,
    pub year_hint: Option<i64>,
    pub anilist_id: i64,
}

fn rows<T>(conn: &Connection, sql: &str, f: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>) -> Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let iter = stmt.query_map([], f)?;
    Ok(iter.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn is_sensitive_setting_key(k: &str) -> bool {
    let low = k.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "anilist.token"
            | "pref.player_path"
            | "pref.jimaku_api_key"
            | "pref.fanart_api_key"
            | "pref.qbit_password"
            | "fanart_api_key"
            | "jimaku_api_key"
    ) || low.contains("token")
        || low.contains("api_key")
        || low.contains("apikey")
        || low.contains("passkey")
        || low.contains("secret")
        || low.contains("password")
}

fn is_sensitive_field_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.contains("token")
        || low.contains("key")
        || low.contains("secret")
        || low.contains("password")
        || low.contains("passwd")
        || low.contains("pwd")
        || low.contains("auth")
        || low.contains("cookie")
        || low.contains("passkey")
}

pub fn strip_sensitive_url_params(raw: &str) -> String {
    let Ok(mut parsed) = reqwest::Url::parse(raw.trim()) else {
        return crate::db::redact_sensitive_text(raw);
    };
    let _ = parsed.set_password(None);
    let _ = parsed.set_username("");
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| !is_sensitive_field_name(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        for (k, v) in pairs {
            qp.append_pair(&k, &v);
        }
    }
    parsed.to_string().replace("%7Bquery%7D", "{query}")
}

pub fn snapshot(conn: &Connection) -> Result<Backup> {
    // Keep every section on the same SQLite snapshot, including during a scan.
    let tx = conn.unchecked_transaction()?;
    let conn = &*tx;
    let settings: HashMap<String, String> = rows(
        conn,
        "SELECT key, value FROM settings",
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?
    .into_iter()
    .filter(|(k, _)| !is_sensitive_setting_key(k))
    .collect();

    let libs: Vec<(i64, String, String)> =
        rows(conn, "SELECT id, name, kind FROM libraries ORDER BY id", |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let folders: Vec<(i64, String)> =
        rows(conn, "SELECT library_id, path FROM library_folders ORDER BY id", |r| Ok((r.get(0)?, r.get(1)?)))?;
    let libraries: Vec<BackupLibrary> = libs
        .iter()
        .map(|(id, name, kind)| BackupLibrary {
            name: name.clone(),
            kind: kind.clone(),
            folders: folders.iter().filter(|(l, _)| l == id).map(|(_, p)| p.clone()).collect(),
        })
        .collect();

    let watched = rows(conn, "SELECT anilist_id, ep_key, watched_at, watched_at_ms FROM watch_state ORDER BY anilist_id, ep_key", |r| {
        Ok(WatchedRow { anilist_id: r.get(0)?, ep_key: r.get(1)?, watched_at: r.get(2)?, watched_at_ms: r.get(3)? })
    })?;
    let progress = rows(
        conn,
        "SELECT anilist_id, ep_key, position, duration, updated_at, updated_at_ms FROM watch_progress ORDER BY anilist_id, ep_key",
        |r| {
            Ok(ProgressRow {
                anilist_id: r.get(0)?,
                ep_key: r.get(1)?,
                position: r.get(2)?,
                duration: r.get(3)?,
                updated_at: r.get(4)?, updated_at_ms: r.get(5)?,
            })
        },
    )?;
    let track_prefs = rows(
        conn,
        "SELECT anilist_id, audio_pref, sub_pref, sub_fallback, updated_at FROM media_track_prefs ORDER BY anilist_id",
        |r| {
            Ok(TrackPrefRow {
                anilist_id: r.get(0)?,
                audio_pref: r.get(1)?,
                sub_pref: r.get(2)?,
                sub_fallback: r.get(3)?,
                updated_at: r.get(4)?,
            })
        },
    )?;

    let lib_name = |id: i64| libs.iter().find(|(l, ..)| *l == id).map(|(_, n, _)| n.clone());
    let groups: Vec<(i64, String, Option<String>, String, String, String, Option<i64>, i64)> = rows(
        conn,
        "SELECT library_id, group_key, folder_path, display_name, title_guess, title_full, year_hint, anilist_id
         FROM match_groups WHERE manual = 1 AND anilist_id IS NOT NULL ORDER BY id",
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
    )?;
    let mut manual_matches = Vec::new();
    for (lib, key, folder_path, display_name, title_guess, title_full, year_hint, anilist_id) in groups {
        let Some(library) = lib_name(lib) else { continue };
        let root = folders
            .iter()
            .filter(|(l, p)| *l == lib && key.starts_with(&format!("{p}|")))
            .map(|(_, p)| p.clone())
            .max_by_key(|p| p.len());
        let Some(root) = root else { continue };
        let rest = key[root.len() + 1..].to_string();
        manual_matches.push(ManualMatch {
            library,
            root,
            rest,
            folder_path,
            display_name,
            title_guess,
            title_full,
            year_hint,
            anilist_id,
        });
    }

    // Indexers are backed up WITHOUT api_key and with any query-param secrets stripped!
    let indexers = rows(
        conn,
        "SELECT name, kind, search_url, rss_latest_url, enabled FROM indexers ORDER BY id",
        |r| {
            let s_url: String = r.get(2)?;
            let r_url: Option<String> = r.get(3)?;
            Ok(IndexerBackupRow {
                name: r.get(0)?,
                kind: r.get(1)?,
                search_url: strip_sensitive_url_params(&s_url),
                rss_latest_url: r_url.map(|u| strip_sensitive_url_params(&u)),
                enabled: r.get::<_, i64>(4)? != 0,
            })
        },
    )?;

    let protected_media: Vec<i64> = rows(
        conn,
        "SELECT anilist_id FROM storage_protected_media ORDER BY anilist_id",
        |r| r.get(0),
    )?;

    tx.commit()?;
    Ok(Backup {
        app: "kyomi".into(),
        version: FORMAT,
        updated_at: now(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        settings,
        libraries,
        watched,
        progress,
        track_prefs,
        manual_matches,
        indexers,
        protected_media,
    })
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOptions {
    pub settings: bool,
    pub libraries: bool,
    pub history: bool,
    pub track_prefs: bool,
    pub matches: bool,
    #[serde(default = "default_true")]
    pub indexers: bool,
}

fn default_true() -> bool {
    true
}

impl ImportOptions {
    pub const ALL: Self = Self {
        settings: true,
        libraries: true,
        history: true,
        track_prefs: true,
        matches: true,
        indexers: true,
    };
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub settings: usize,
    pub libraries_added: usize,
    pub folders_added: usize,
    pub watched_added: usize,
    pub progress_added: usize,
    pub track_prefs: usize,
    pub matches: usize,
    pub matches_skipped: usize,
    pub indexers_added: usize,
}

pub fn is_safe_library_folder(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.contains('\0') {
        return false;
    }
    if s.starts_with("\\\\") || s.starts_with("//") {
        return false;
    }
    if s.split(['/', '\\']).any(|seg| seg == "..") {
        return false;
    }

    let bytes = s.as_bytes();
    let is_win_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    let is_unix_abs = s.starts_with('/');
    if !is_win_drive && !is_unix_abs {
        return false;
    }

    let trimmed = s.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() || (is_win_drive && trimmed.len() <= 2) {
        return false;
    }
    if Path::new(s).parent().is_none() {
        return false;
    }

    let norm = trimmed.replace('\\', "/").to_ascii_lowercase();
    if is_win_drive {
        let after_drive = &norm[2..];
        for forbidden in [
            "/windows",
            "/program files",
            "/program files (x86)",
            "/programdata",
            "/system volume information",
            "/$recycle.bin",
        ] {
            if after_drive == forbidden
                || after_drive
                    .strip_prefix(forbidden)
                    .map_or(false, |rest| rest.starts_with('/'))
            {
                return false;
            }
        }
        if after_drive == "/users" {
            return false;
        }
    } else {
        for forbidden in [
            "/etc", "/usr", "/bin", "/sbin", "/lib", "/lib64", "/proc", "/sys", "/dev", "/boot",
            "/system", "/var/run", "/private/etc",
        ] {
            if norm == forbidden
                || norm
                    .strip_prefix(forbidden)
                    .map_or(false, |rest| rest.starts_with('/'))
            {
                return false;
            }
        }
        if matches!(norm.as_str(), "/home" | "/users" | "/root" | "/var" | "/tmp") {
            return false;
        }
    }

    true
}

fn remap_root(conn: &Connection, lib_id: i64, root: &str) -> Option<String> {
    let folders: Vec<String> = {
        let mut stmt = conn.prepare("SELECT path FROM library_folders WHERE library_id = ?1").ok()?;
        let r = stmt.query_map([lib_id], |r| r.get(0)).ok()?.flatten().collect();
        r
    };
    if folders.iter().any(|f| f == root) {
        return Some(root.to_string());
    }
    if folders.len() == 1 {
        return folders.into_iter().next();
    }
    let base = |p: &str| p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    let want = base(root);
    let mut same: Vec<String> = folders.into_iter().filter(|f| !want.is_empty() && base(f) == want).collect();
    if same.len() == 1 {
        same.pop()
    } else {
        None
    }
}

pub fn apply(conn: &Connection, b: &Backup, o: &ImportOptions) -> Result<ImportReport> {
    let tx = conn.unchecked_transaction()?;
    let mut rep = ImportReport::default();

    if o.settings {
        for (k, v) in &b.settings {
            if is_sensitive_setting_key(k) {
                continue;
            }
            if !k.starts_with("pref.") && !k.starts_with("anilist.") {
                continue;
            }
            let mapped_val = if k == "pref.player" && v == "builtin" {
                "kyomi"
            } else {
                v.as_str()
            };
            tx.execute(
                "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, mapped_val],
            )?;
            rep.settings += 1;
        }
    }

    let lib_id = |tx: &Connection, name: &str| -> Result<Option<i64>> {
        Ok(tx.query_row("SELECT id FROM libraries WHERE name = ?1 ORDER BY id LIMIT 1", [name], |r| r.get(0)).optional()?)
    };
    if o.libraries {
        for lib in &b.libraries {
            let id = match lib_id(&tx, &lib.name)? {
                Some(id) => id,
                None => {
                    tx.execute(
                        "INSERT INTO libraries (name, kind, created_at) VALUES (?1, ?2, ?3)",
                        params![lib.name, lib.kind, now()],
                    )?;
                    rep.libraries_added += 1;
                    tx.last_insert_rowid()
                }
            };
            for f in &lib.folders {
                let trimmed = f.trim();
                if !is_safe_library_folder(trimmed) {
                    continue;
                }
                rep.folders_added += tx.execute(
                    "INSERT OR IGNORE INTO library_folders (library_id, path) VALUES (?1, ?2)",
                    params![id, trimmed],
                )?;
            }
        }
    }

    if o.history {
        for w in &b.watched {
            rep.watched_added += tx.execute(
                "INSERT INTO watch_state (anilist_id, ep_key, watched_at, watched_at_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(anilist_id, ep_key) DO UPDATE SET
                   watched_at = excluded.watched_at, watched_at_ms = excluded.watched_at_ms
                 WHERE COALESCE(excluded.watched_at_ms, excluded.watched_at * 1000)
                     > COALESCE(watch_state.watched_at_ms, watch_state.watched_at * 1000)",
                params![w.anilist_id, w.ep_key, w.watched_at, w.watched_at_ms],
            )?;
            tx.execute(
                "DELETE FROM watch_progress WHERE anilist_id = ?1 AND ep_key = ?2
                   AND COALESCE(updated_at_ms, updated_at * 1000) <= COALESCE(?4, ?3 * 1000)",
                params![w.anilist_id, w.ep_key, w.watched_at, w.watched_at_ms],
            )?;
        }
        for p in &b.progress {
            rep.progress_added += tx.execute(
                "INSERT INTO watch_progress (anilist_id, ep_key, position, duration, updated_at, updated_at_ms)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6
                 WHERE NOT EXISTS (SELECT 1 FROM watch_state WHERE anilist_id = ?1 AND ep_key = ?2
                    AND COALESCE(watched_at_ms, watched_at * 1000) >= COALESCE(?6, ?5 * 1000))
                 ON CONFLICT(anilist_id, ep_key) DO UPDATE SET
                    position = excluded.position, duration = excluded.duration, updated_at = excluded.updated_at,
                    updated_at_ms = excluded.updated_at_ms
                 WHERE COALESCE(excluded.updated_at_ms, excluded.updated_at * 1000)
                     > COALESCE(watch_progress.updated_at_ms, watch_progress.updated_at * 1000)",
                params![p.anilist_id, p.ep_key, p.position, p.duration, p.updated_at, p.updated_at_ms],
            )?;
        }
    }

    if o.track_prefs {
        for t in &b.track_prefs {
            rep.track_prefs += tx.execute(
                "INSERT INTO media_track_prefs (anilist_id, audio_pref, sub_pref, sub_fallback, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(anilist_id) DO UPDATE SET
                    audio_pref = excluded.audio_pref, sub_pref = excluded.sub_pref,
                    sub_fallback = excluded.sub_fallback, updated_at = excluded.updated_at
                 WHERE excluded.updated_at >= media_track_prefs.updated_at",
                params![t.anilist_id, t.audio_pref, t.sub_pref, t.sub_fallback, t.updated_at],
            )?;
        }
    }

    if o.matches {
        for m in &b.manual_matches {
            let Some(lib) = lib_id(&tx, &m.library)? else {
                rep.matches_skipped += 1;
                continue;
            };
            let Some(root) = remap_root(&tx, lib, &m.root) else {
                rep.matches_skipped += 1;
                continue;
            };
            let key = format!("{root}|{}", m.rest);
            let folder_path = m.folder_path.as_ref().map(|fp| match fp.strip_prefix(&m.root) {
                Some(tail) => format!("{root}{tail}"),
                None => fp.clone(),
            });
            let current: Option<(i64, Option<i64>)> = tx
                .query_row(
                    "SELECT id, anilist_id FROM match_groups WHERE library_id = ?1 AND group_key = ?2",
                    params![lib, key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match current {
                Some((gid, aid)) => {
                    tx.execute(
                        "UPDATE match_groups SET anilist_id = ?2, confidence = 1.0, manual = 1, attempted = 1 WHERE id = ?1",
                        params![gid, m.anilist_id],
                    )?;
                    if aid != Some(m.anilist_id) {
                        tx.execute("UPDATE local_files SET anilist_id = NULL, ep_key = NULL WHERE group_id = ?1", [gid])?;
                    }
                }
                None => {
                    tx.execute(
                        "INSERT INTO match_groups (library_id, group_key, folder_path, display_name, title_guess, title_full,
                            year_hint, anilist_id, confidence, manual, attempted, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1.0, 1, 1, ?9)",
                        params![lib, key, folder_path, m.display_name, m.title_guess, m.title_full, m.year_hint, m.anilist_id, now()],
                    )?;
                }
            }
            rep.matches += 1;
        }
    }

    if o.indexers {
        for idx in &b.indexers {
            let clean_url = strip_sensitive_url_params(&idx.search_url);
            if clean_url.trim().is_empty() {
                continue;
            }
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM indexers WHERE name = ?1 OR search_url = ?2)",
                    params![idx.name, clean_url],
                    |r| r.get(0),
                )?;
            if !exists {
                rep.indexers_added += tx.execute(
                    "INSERT INTO indexers (name, kind, search_url, rss_latest_url, api_key, enabled, created_at)
                     VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6)",
                    params![
                        idx.name,
                        idx.kind,
                        clean_url,
                        idx.rss_latest_url.as_deref().map(strip_sensitive_url_params),
                        i64::from(idx.enabled),
                        now()
                    ],
                )?;
            }
        }
    }

    if o.settings && !b.protected_media.is_empty() {
        let ts = now();
        for &aid in &b.protected_media {
            tx.execute(
                "INSERT OR IGNORE INTO storage_protected_media (anilist_id, protected_at) VALUES (?1, ?2)",
                params![aid, ts],
            )?;
        }
    }

    tx.commit()?;
    Ok(rep)
}

pub fn parse(json: &str) -> Result<Backup> {
    let b: Backup = serde_json::from_str(json)
        .context("This file isn't a valid Kyomi/Kura JSON backup.")?;
    if !b.app.is_empty() && b.app != "kyomi" && b.app != "kura" {
        bail!("This file isn't a Kyomi backup.");
    }
    if b.version == 0 || b.version > FORMAT {
        bail!("This backup was created by a newer version of Kyomi.");
    }
    if b.progress.iter().any(|p| !p.position.is_finite() || !p.duration.is_finite()
        || p.position < 0.0 || p.duration < 0.0 || p.updated_at < 0
        || p.updated_at_ms.is_some_and(|ms| ms < 0 || ms / 1000 != p.updated_at)) {
        bail!("Invalid playback progress in this backup.");
    }
    Ok(b)
}

pub fn read_file(path: &Path) -> Result<Backup> {
    let json = std::fs::read_to_string(path).with_context(|| format!("Couldn't read {}", path.display()))?;
    parse(&json)
}

fn write_bytes_atomic(path: &Path, json_bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(json_bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).with_context(|| format!("Couldn't replace {}", path.display()))?;
    Ok(())
}

pub fn write_file(path: &Path, b: &Backup) -> Result<()> {
    let json_bytes = serde_json::to_vec_pretty(b)?;
    write_bytes_atomic(path, &json_bytes)
}

pub fn safety_paths(data_dir: &Path) -> Vec<PathBuf> {
    let mut paths = vec![data_dir.join("kyomi_backup.json")];
    if cfg!(test) {
        return paths;
    }

    #[cfg(windows)]
    {
        if let Some(user_profile) = std::env::var_os("USERPROFILE") {
            paths.push(PathBuf::from(user_profile).join(".kyomi").join("kyomi_backup.json"));
        }
        if let Some(app_data) = std::env::var_os("APPDATA") {
            paths.push(PathBuf::from(app_data).join("Kyomi").join("kyomi_backup.json"));
        }
    }

    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            paths.push(home.join(".kyomi").join("kyomi_backup.json"));
            paths.push(home.join(".config").join("kyomi").join("kyomi_backup.json"));
        }
    }

    paths
}

fn meaningful(b: &Backup) -> bool {
    !b.protected_media.is_empty()
        || !b.track_prefs.is_empty()
        || !b.manual_matches.is_empty()
        || b.settings.keys().any(|key| key.starts_with("pref."))
        || !b.libraries.is_empty()
        || !b.watched.is_empty()
        || !b.progress.is_empty()
        || !b.indexers.is_empty()
}

fn write_safety_copy_from(b: &Backup, data_dir: &Path) -> Result<()> {
    let json_bytes = serde_json::to_vec_pretty(b)?;
    let paths = safety_paths(data_dir);
    let any_exists = paths.iter().any(|p| p.exists());
    if !meaningful(b) && !any_exists && DIRTY_REVISION.load(Ordering::Acquire) == 0 {
        return Ok(());
    }
    let mut failed = false;
    for path in paths {
        if let Err(e) = write_bytes_atomic(&path, &json_bytes) {
            failed = true;
            crate::klog!("[kyomi] safety backup to {} failed: {e:#}", path.display());
        }
    }
    if failed { bail!("Could not save every safety backup"); }
    Ok(())
}

pub fn write_safety_copy_conn(conn: &Connection, data_dir: &Path) {
    if let Err(e) = snapshot(conn).and_then(|b| write_safety_copy_from(&b, data_dir)) {
        crate::klog!("[kyomi] safety backup failed: {e:#}");
    }
}

pub fn write_safety_copy(st: &AppState) {
    let cur_rev = DIRTY_REVISION.load(Ordering::Acquire);
    let last_rev = FLUSHED_REVISION.load(Ordering::Acquire);
    let paths = safety_paths(&st.data_dir);
    let any_exists = paths.iter().any(|p| p.exists());
    if cur_rev == last_rev && any_exists {
        return;
    }
    let snap = snapshot(&st.db());
    match snap.and_then(|b| write_safety_copy_from(&b, &st.data_dir)) {
        Ok(()) => { FLUSHED_REVISION.fetch_max(cur_rev, Ordering::AcqRel); }
        Err(e) => crate::klog!("[kyomi] safety backup failed: {e:#}"),
    }
}

pub fn restore_if_needed(conn: &Connection, data_dir: &Path) -> Result<bool> {
    let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0));
    let watch_state = count("SELECT COUNT(*) FROM watch_state")? + count("SELECT COUNT(*) FROM watch_progress")?;
    let libraries = count("SELECT COUNT(*) FROM libraries")?;
    let user_prefs = count("SELECT COUNT(*) FROM settings WHERE key LIKE 'pref.%' AND key NOT LIKE 'pref.%_v1'")?;
    let indexers = count("SELECT COUNT(*) FROM indexers")?;

    let protected = count("SELECT COUNT(*) FROM storage_protected_media")?;
    let tracks = count("SELECT COUNT(*) FROM media_track_prefs")?;
    if !(protected == 0 && tracks == 0 && watch_state == 0 && libraries == 0 && user_prefs == 0 && indexers == 0) {
        return Ok(false);
    }

    let newest = safety_paths(data_dir)
        .into_iter()
        .filter_map(|p| read_file(&p).ok().map(|b| (p, b)))
        .max_by_key(|(_, b)| b.updated_at);
    let Some((path, b)) = newest else { return Ok(false) };

    let opts = ImportOptions {
        settings: !b.settings.is_empty() || !b.protected_media.is_empty(),
        libraries: !b.libraries.is_empty(),
        history: !b.watched.is_empty() || !b.progress.is_empty(),
        track_prefs: !b.track_prefs.is_empty(),
        matches: !b.manual_matches.is_empty(),
        indexers: !b.indexers.is_empty(),
    };
    if !(opts.settings || opts.libraries || opts.history || opts.track_prefs || opts.matches || opts.indexers) {
        return Ok(false);
    }
    apply(conn, &b, &opts)?;
    crate::klog!("[kyomi] restored user data from backup: {}", path.display());
    Ok(true)
}

static DIRTY_REVISION: AtomicU64 = AtomicU64::new(0);
static FLUSHED_REVISION: AtomicU64 = AtomicU64::new(0);

pub fn mark_dirty() {
    DIRTY_REVISION.fetch_add(1, Ordering::AcqRel);
}

pub fn start_auto(st: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let cur_rev = DIRTY_REVISION.load(Ordering::Acquire);
            if cur_rev == FLUSHED_REVISION.load(Ordering::Acquire) {
                continue;
            }
            let st_clone = st.clone();
            let flushed = tauri::async_runtime::spawn_blocking(move || {
                let snap = {
                    let conn = st_clone.db_read();
                    snapshot(&conn)
                };
                snap.and_then(|b| write_safety_copy_from(&b, &st_clone.data_dir))
            })
            .await;
            match flushed {
                Ok(Ok(())) => { FLUSHED_REVISION.fetch_max(cur_rev, Ordering::AcqRel); }
                Ok(Err(e)) => crate::klog!("[kyomi] auto backup failed: {e:#}"),
                Err(e) => crate::klog!("[kyomi] auto backup task failed: {e}"),
            }
        }
    });
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySummary {
    pub name: String,
    pub folders: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub path: String,
    pub created_at: i64,
    pub app_version: String,
    pub format: u32,
    pub settings: usize,
    pub libraries: Vec<LibrarySummary>,
    pub watched: usize,
    pub shows_watched: usize,
    pub progress: usize,
    pub track_prefs: usize,
    pub manual_matches: usize,
    pub indexers: usize,
}

pub fn summarize(path: &Path, b: &Backup) -> BackupSummary {
    let mut shows: Vec<i64> = b.watched.iter().map(|w| w.anilist_id).collect();
    shows.sort_unstable();
    shows.dedup();
    BackupSummary {
        path: path.to_string_lossy().to_string(),
        created_at: b.updated_at,
        app_version: b.app_version.clone(),
        format: b.version,
        settings: b.settings.keys().filter(|k| k.starts_with("pref.")).count(),
        libraries: b
            .libraries
            .iter()
            .map(|l| LibrarySummary {
                name: l.name.clone(),
                folders: l.folders.len(),
            })
            .collect(),
        watched: b.watched.len(),
        shows_watched: shows.len(),
        progress: b.progress.len(),
        track_prefs: b.track_prefs.len(),
        manual_matches: b.manual_matches.len(),
        indexers: b.indexers.len(),
    }
}

#[cfg(test)]
mod tests;
