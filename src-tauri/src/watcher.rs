//! Background filesystem watcher monitoring library folders & triggering hands-free Jimaku sidecar sync.

use crate::service::AppState;
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

#[derive(Clone)]
pub struct WatcherHandle {
    reload_tx: UnboundedSender<()>,
}

impl WatcherHandle {
    pub fn new() -> (Self, UnboundedReceiver<()>) {
        let (reload_tx, reload_rx) = unbounded_channel();
        (Self { reload_tx }, reload_rx)
    }

    pub fn reload(&self) {
        let _ = self.reload_tx.send(());
    }
}

pub fn start(app: AppHandle, st: Arc<AppState>, reload_rx: UnboundedReceiver<()>) {
    tauri::async_runtime::spawn(async move {
        run_worker(app, st, reload_rx).await;
    });
}

pub fn is_temp_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return true; };
    if name.starts_with('.') {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".tmp")
        || lower.ends_with(".part")
        || lower.ends_with(".!qb")
        || lower.ends_with(".crdownload")
        || lower.ends_with(".partial")
        || lower.ends_with(".download")
        || lower.ends_with(".aria2")
        || lower.ends_with(".bak")
        || lower.ends_with('~')
}

fn is_image_asset(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()) else { return false; };
    let Some(ext) = path.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()) else { return false; };
    let valid_exts = ["jpg", "jpeg", "png", "webp"];
    if !valid_exts.contains(&ext.as_str()) {
        return false;
    }
    let asset_names = [
        "fanart", "backdrop", "background", "art",
        "clearlogo", "logo", "clearart",
        "poster", "cover", "folder",
    ];
    asset_names.contains(&stem.as_str())
}

fn is_file_ready(path: &Path, last_size: Option<u64>) -> (bool, Option<u64>) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (false, None);
    };
    let len = meta.len();
    if len == 0 {
        return (false, None);
    }
    let Some(prev) = last_size else {
        return (false, Some(len));
    };
    if prev != len {
        return (false, Some(len));
    }
    match std::fs::OpenOptions::new().read(true).open(path) {
        Ok(_) => (true, Some(len)),
        Err(_) => (false, Some(len)),
    }
}

#[derive(Clone)]
struct PendingItem {
    last_event: Instant,
    last_size: Option<u64>,
}

fn collect_dir_candidates(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(dir)
        .follow_links(true)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
    {
        if let Ok(entry) = entry {
            let ep = entry.path();
            if ep.is_file()
                && (crate::parser::is_video_file(ep) || is_image_asset(ep))
                && !is_temp_path(ep)
            {
                out.push(ep.to_path_buf());
            }
        }
    }
    out
}

async fn run_worker(app: AppHandle, st: Arc<AppState>, mut reload_rx: UnboundedReceiver<()>) {
    let (event_tx, mut event_rx) = unbounded_channel::<notify::Result<Event>>();

    let mut watcher = match RecommendedWatcher::new(
        move |res| {
            let _ = event_tx.send(res);
        },
        Config::default(),
    ) {
        Ok(w) => w,
        Err(e) => {
            crate::klog!("[kyomi-watcher] failed to initialize watcher: {e}");
            return;
        }
    };

    let mut current_watched: HashSet<PathBuf> = HashSet::new();
    reload_watches(&st, &mut watcher, &mut current_watched);

    let mut pending: HashMap<PathBuf, PendingItem> = HashMap::new();
    let debounce_duration = Duration::from_secs(3);
    let mut ticker = tokio::time::interval(Duration::from_millis(500));

    loop {
        tokio::select! {
            Some(()) = reload_rx.recv() => {
                reload_watches(&st, &mut watcher, &mut current_watched);
            }
            Some(res) = event_rx.recv() => {
                if let Ok(event) = res {
                    let event_paths = event.paths;
                    if let Ok(discovered) = tauri::async_runtime::spawn_blocking(move || {
                        expand_fs_event_paths(event_paths)
                    }).await {
                        let now = Instant::now();
                        for path in discovered {
                            pending.entry(path).and_modify(|item| item.last_event = now).or_insert(PendingItem {
                                last_event: now,
                                last_size: None,
                            });
                        }
                    }
                }
            }
            _ = ticker.tick() => {
                if !pending.is_empty() {
                    let now = Instant::now();
                    let due: Vec<(PathBuf, Option<u64>)> = pending
                        .iter()
                        .filter(|(_, item)| now.duration_since(item.last_event) >= debounce_duration)
                        .map(|(p, item)| (p.clone(), item.last_size))
                        .collect();

                    if due.is_empty() {
                        continue;
                    }

                    let st_check = st.clone();
                    let Ok((ready, updates, to_remove, newly_discovered)) =
                        tauri::async_runtime::spawn_blocking(move || {
                            let mut ready = Vec::new();
                            let mut updates = Vec::new();
                            let mut to_remove = Vec::new();
                            let mut newly_discovered = Vec::new();

                            for (path, last_size) in due {
                                if !path.exists() {
                                    to_remove.push(path.clone());
                                    ready.push(path);
                                } else if path.is_file() {
                                    if st_check.is_incomplete_qbit_path(&path) {
                                        let cur_len = std::fs::metadata(&path).ok().map(|m| m.len());
                                        updates.push((path, cur_len));
                                        continue;
                                    }
                                    let (is_ready, next_size) = is_file_ready(&path, last_size);
                                    if is_ready {
                                        to_remove.push(path.clone());
                                        ready.push(path);
                                    } else {
                                        updates.push((path, next_size));
                                    }
                                } else if path.is_dir() {
                                    to_remove.push(path.clone());
                                    newly_discovered.extend(collect_dir_candidates(&path));
                                } else {
                                    to_remove.push(path);
                                }
                            }
                            (ready, updates, to_remove, newly_discovered)
                        })
                        .await
                    else {
                        continue;
                    };

                    let tick_now = Instant::now();
                    for path in to_remove {
                        pending.remove(&path);
                    }
                    for (path, next_size) in updates {
                        if let Some(item) = pending.get_mut(&path) {
                            item.last_size = next_size;
                            item.last_event = tick_now;
                        }
                    }
                    for ep in newly_discovered {
                        pending.entry(ep).or_insert(PendingItem {
                            last_event: tick_now,
                            last_size: None,
                        });
                    }

                    if !ready.is_empty() {
                        process_ready_batch(&app, &st, ready).await;
                    }
                }
            }
        }
    }
}

fn reload_watches(
    st: &AppState,
    watcher: &mut RecommendedWatcher,
    current_watched: &mut HashSet<PathBuf>,
) {
    let enabled = {
        let conn = st.db();
        let val: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'pref.folder_watcher'",
                [],
                |r| r.get(0),
            )
            .ok();
        val.as_deref() != Some("0")
    };

    if !enabled {
        for p in current_watched.drain() {
            let _ = watcher.unwatch(&p);
        }
        return;
    }

    let roots: HashSet<PathBuf> = {
        let conn = st.db();
        let mut stmt = match conn.prepare("SELECT DISTINCT path FROM library_folders") {
            Ok(s) => s,
            Err(e) => {
                crate::klog!("[kyomi-watcher] db error querying library_folders: {e}");
                return;
            }
        };
        stmt.query_map([], |r| r.get::<_, String>(0))
            .ok()
            .map(|rows| rows.flatten().map(PathBuf::from).filter(|p| p.is_dir()).collect())
            .unwrap_or_default()
    };

    let to_remove: Vec<PathBuf> = current_watched.difference(&roots).cloned().collect();
    for p in to_remove {
        let _ = watcher.unwatch(&p);
        current_watched.remove(&p);
    }

    let to_add: Vec<PathBuf> = roots.difference(current_watched).cloned().collect();
    for p in to_add {
        if let Err(e) = watcher.watch(&p, RecursiveMode::Recursive) {
            crate::klog!("[kyomi-watcher] failed to watch {}: {e}", p.display());
        } else {
            current_watched.insert(p);
        }
    }
}

fn expand_fs_event_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if is_temp_path(&path) {
            continue;
        }
        if path.is_file() {
            if crate::parser::is_video_file(&path) || is_image_asset(&path) {
                out.push(path);
            }
        } else if path.is_dir() {
            if path.exists() {
                out.extend(collect_dir_candidates(&path));
            } else {
                out.push(path);
            }
        } else if !path.exists() {
            out.push(path);
        }
    }
    out
}

fn escape_sql_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

pub async fn ingest_completed_paths(app: &AppHandle, st: &Arc<AppState>, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    process_ready_batch(app, st, paths).await;
}

async fn process_ready_batch(app: &AppHandle, st: &Arc<AppState>, paths: Vec<PathBuf>) {
    let Ok((deleted_paths, video_paths, image_paths)) =
        tauri::async_runtime::spawn_blocking(move || {
            let mut deleted_paths = Vec::new();
            let mut video_paths = Vec::new();
            let mut image_paths = Vec::new();
            for p in paths {
                if !p.exists() {
                    deleted_paths.push(p);
                } else if p.is_file() {
                    if crate::parser::is_video_file(&p) {
                        video_paths.push(p);
                    } else if is_image_asset(&p) {
                        image_paths.push(p);
                    }
                }
            }
            (deleted_paths, video_paths, image_paths)
        })
        .await
    else {
        return;
    };

    let mut changed = false;
    let mut needs_scan = false;

    if !deleted_paths.is_empty() {
        let conn = st.db();
        for p in deleted_paths {
            let p_str = p.to_string_lossy().to_string();
            let rows_affected = conn.execute("DELETE FROM local_files WHERE path = ?1", [&p_str]).unwrap_or(0);
            if rows_affected > 0 {
                changed = true;
            } else {
                let trimmed = p_str.trim_end_matches(['/', '\\']);
                let escaped = escape_sql_like(trimmed);
                let dir_pattern1 = format!("{escaped}/%");
                let dir_pattern2 = format!("{escaped}\\\\%");
                let dir_deleted = conn
                    .execute(
                        "DELETE FROM local_files WHERE path = ?1 OR path LIKE ?2 ESCAPE '\\' OR path LIKE ?3 ESCAPE '\\'",
                        rusqlite::params![p_str, dir_pattern1, dir_pattern2],
                    )
                    .unwrap_or(0);
                if dir_deleted > 0 {
                    changed = true;
                }
            }
        }
    }

    if !image_paths.is_empty() {
        for img in image_paths {
            if let Some(parent) = img.parent() {
                let p_str = parent.to_string_lossy();
                let trimmed_parent = p_str.trim_end_matches(['/', '\\']);
                let escaped_parent = escape_sql_like(trimmed_parent);
                let parent_fwd = format!("{escaped_parent}/%");
                let parent_win = format!("{escaped_parent}\\\\%");
                let anilist_id: Option<i64> = {
                    let conn = st.db_read();
                    conn.query_row(
                        "SELECT anilist_id FROM local_files
                         WHERE (path LIKE ?1 ESCAPE '\\' OR path LIKE ?2 ESCAPE '\\')
                           AND anilist_id IS NOT NULL
                         LIMIT 1",
                        rusqlite::params![parent_fwd, parent_win],
                        |r| r.get(0),
                    )
                    .ok()
                };
                if let Some(id) = anilist_id {
                    let dirs = vec![parent.to_path_buf()];
                    let Ok(local) = tauri::async_runtime::spawn_blocking(move || {
                        crate::scan::scan_folder_assets(&dirs)
                    })
                    .await
                    else {
                        continue;
                    };
                    let conn = st.db();
                    if let Some(poster) = local.poster {
                        crate::commands::allow_artwork_file_in_asset_scope(app, &poster);
                        let _ = conn.execute(
                            "UPDATE media SET cover_path = ?2 WHERE anilist_id = ?1",
                            rusqlite::params![id, poster.to_string_lossy().to_string()],
                        );
                        changed = true;
                    }
                    if let Some(backdrop) = local.backdrop {
                        crate::commands::allow_artwork_file_in_asset_scope(app, &backdrop);
                        let _ = conn.execute(
                            "UPDATE media SET banner_path = ?2 WHERE anilist_id = ?1",
                            rusqlite::params![id, backdrop.to_string_lossy().to_string()],
                        );
                        changed = true;
                    }
                    if let Some(logo) = local.logo {
                        crate::commands::allow_artwork_file_in_asset_scope(app, &logo);
                        let _ = conn.execute(
                            "UPDATE media SET logo_path = ?2 WHERE anilist_id = ?1",
                            rusqlite::params![id, logo.to_string_lossy().to_string()],
                        );
                        changed = true;
                    }
                }
            }
        }
    }

    if !video_paths.is_empty() {
        let folders: Vec<(i64, PathBuf)> = {
            let conn = st.db();
            let mut stmt = match conn.prepare("SELECT library_id, path FROM library_folders") {
                Ok(s) => s,
                Err(_) => return,
            };
            stmt.query_map([], |r| Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?))))
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default()
        };

        for path in video_paths {
            if st.is_incomplete_qbit_path(&path) {
                continue;
            }
            let matched_folder = folders.iter().find(|(_, root)| path.starts_with(root));
            let Some((lib_id, root)) = matched_folder else {
                continue;
            };

            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let size = meta.len() as i64;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let path_s = path.to_string_lossy().to_string();

            let existing: Option<(i64, i64, Option<String>)> = {
                let conn = st.db();
                conn.query_row(
                    "SELECT size, mtime, ep_key FROM local_files WHERE path = ?1",
                    [&path_s],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok()
            };

            if let Some((ex_size, ex_mtime, Some(_))) = existing {
                if ex_size == size && ex_mtime == mtime {
                    continue;
                }
            }

            let file_name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let parsed = crate::parser::parse_filename(&file_name);
            let Some(group) = crate::scan::compute_group(root, &path, &parsed) else {
                continue;
            };

            let mut group_row: Option<(i64, Option<i64>)> = {
                let conn = st.db();
                conn.query_row(
                    "SELECT id, anilist_id FROM match_groups WHERE library_id = ?1 AND group_key = ?2",
                    rusqlite::params![lib_id, group.key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok()
            };

            // If this folder was created by Kyomi's qBittorrent downloader, we already know its exact `anilist_id`!
            if group_row.and_then(|(_, aid)| aid).is_none() {
                let qbit_aid: Option<i64> = {
                    let conn = st.db_read();
                    let mut stmt = conn
                        .prepare("SELECT anilist_id, save_path FROM qbit_downloads WHERE anilist_id > 0")
                        .ok();
                    let mut found_aid = None;
                    if let Some(ref mut s) = stmt {
                        let norm_vid = crate::service::normalize_disk_path_key(&path);
                        if let Ok(rows) = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
                            for (aid, sp) in rows.flatten() {
                                let norm_sp = crate::service::normalize_disk_path_key(Path::new(&sp));
                                if !norm_sp.is_empty()
                                    && (norm_vid == norm_sp || norm_vid.starts_with(&format!("{norm_sp}/")))
                                {
                                    found_aid = Some(aid);
                                    break;
                                }
                            }
                        }
                    }
                    found_aid
                };
                if let Some(aid) = qbit_aid {
                    let _ = crate::service::ensure_media(st, aid).await;
                    let conn = st.db();
                    let _ = conn.execute(
                        "INSERT INTO match_groups (library_id, group_key, folder_path, display_name, title_guess, title_full, year_hint, anilist_id, attempted, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9)
                         ON CONFLICT(library_id, group_key) DO UPDATE SET
                            anilist_id = COALESCE(match_groups.anilist_id, excluded.anilist_id),
                            attempted = 1",
                        rusqlite::params![
                            lib_id,
                            group.key,
                            group.folder_path,
                            group.display_name,
                            group.title_guess,
                            group.title_full,
                            group.year,
                            aid,
                            crate::db::now()
                        ],
                    );
                    group_row = conn
                        .query_row(
                            "SELECT id, anilist_id FROM match_groups WHERE library_id = ?1 AND group_key = ?2",
                            rusqlite::params![lib_id, group.key],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .ok();
                }
            }

            match group_row {
                Some((group_id, Some(anilist_id))) => {
                    let is_extra = parsed.extra || group.extra_folder;
                    let special_hint = if is_extra {
                        Some("extra")
                    } else if group.movie_folder {
                        Some("movie")
                    } else if group.special_folder {
                        Some("special")
                    } else {
                        None
                    };

                    let insert_res: rusqlite::Result<i64> = (|| {
                        let conn = st.db();
                        conn.execute(
                            "INSERT INTO local_files (library_id, group_id, path, size, mtime, parsed, season_hint, special_hint, anilist_id, ep_key, added_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, NULL, ?9)
                             ON CONFLICT(path) DO UPDATE SET
                                library_id = excluded.library_id, group_id = excluded.group_id, size = excluded.size,
                                mtime = excluded.mtime, parsed = excluded.parsed, season_hint = excluded.season_hint,
                                special_hint = excluded.special_hint",
                            rusqlite::params![
                                lib_id,
                                group_id,
                                path_s,
                                size,
                                mtime,
                                serde_json::to_string(&parsed).unwrap_or_default(),
                                group.season_hint,
                                special_hint,
                                crate::db::now()
                            ],
                        )?;
                        conn.query_row("SELECT id FROM local_files WHERE path = ?1", [&path_s], |r| r.get(0))
                    })();

                    if let Ok(file_id) = insert_res {
                        let resolve_res = crate::service::resolve_file(
                            st,
                            anilist_id,
                            crate::service::FileHints {
                                season: group.season_hint,
                                special_folder: group.special_folder,
                                movie_folder: group.movie_folder,
                                extra_folder: is_extra,
                                file_name: &file_name,
                                parsed: &parsed,
                            },
                        )
                        .await;

                        match resolve_res {
                            Ok(Some((resolved_id, ep_key))) => {
                                {
                                    let conn = st.db();
                                    let _ = conn.execute(
                                        "UPDATE local_files SET anilist_id = ?2, ep_key = ?3 WHERE id = ?1",
                                        rusqlite::params![file_id, resolved_id, ep_key],
                                    );
                                }
                                crate::klog!("[kyomi-watcher] targeted ingestion: {path_s} -> ep {ep_key} (anilist {resolved_id})");
                                let _ = crate::service::ensure_episodes(st, resolved_id).await;

                                // Hands-free Jimaku sidecar fetch + MKV Alass retimer
                                if !ep_key.starts_with('S') && !ep_key.starts_with("extra:") {
                                    let app_sub = app.clone();
                                    let st_sub = st.clone();
                                    let ep_sub = ep_key.clone();
                                    let vid_sub = path_s.clone();
                                    tauri::async_runtime::spawn(async move {
                                        crate::subtitles::auto_sync_episode_jimaku(
                                            &app_sub,
                                            &st_sub,
                                            resolved_id,
                                            &ep_sub,
                                            &vid_sub,
                                        )
                                        .await;
                                    });
                                }

                                if existing.is_none() && !ep_key.starts_with("extra:") {
                                    let (notify_on, title): (bool, Option<String>) = {
                                        let conn = st.db();
                                        let on = crate::db::get_setting(&conn, "pref.airing_notifications")
                                            .ok()
                                            .flatten()
                                            .map(|v| v != "0" && v != "false")
                                            .unwrap_or(true);
                                        let t = conn
                                            .query_row(
                                                "SELECT COALESCE(title_english, title_romaji) FROM media WHERE anilist_id = ?1",
                                                [resolved_id],
                                                |r| r.get(0),
                                            )
                                            .ok()
                                            .flatten();
                                        (on, t)
                                    };
                                    if notify_on {
                                        let name = title.unwrap_or_else(|| group.display_name.clone());
                                        let _ = app.emit(
                                            "airing-notification",
                                            serde_json::json!({
                                                "anilistId": resolved_id,
                                                "title": name,
                                                "episode": ep_key,
                                                "kind": "episode",
                                                "message": format!("New episode ready: {name} · Ep {ep_key}")
                                            }),
                                        );
                                    }
                                }
                                changed = true;
                            }
                            Ok(None) => {
                                let conn = st.db();
                                let _ = conn.execute(
                                    "UPDATE local_files SET anilist_id = ?2, ep_key = NULL WHERE id = ?1",
                                    rusqlite::params![file_id, anilist_id],
                                );
                                changed = true;
                            }
                            Err(e) => crate::klog!("[kyomi-watcher] resolve error for {path_s}: {e}"),
                        }
                    }
                }
                _ => {
                    needs_scan = true;
                }
            }
        }
    }

    if changed {
        let _ = st.db().execute(
            "DELETE FROM match_groups WHERE id NOT IN (SELECT DISTINCT group_id FROM local_files WHERE group_id IS NOT NULL)",
            [],
        );
        let _ = app.emit("library-changed", ());
    }

    if needs_scan {
        crate::scan::spawn_scan(app.clone(), st.clone(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_qbittorrent_partials_and_temp_files() {
        assert!(is_temp_path(Path::new("Frieren - 01.mkv.part")));
        assert!(is_temp_path(Path::new("Frieren - 01.mkv.!qB")));
        assert!(is_temp_path(Path::new(".hidden.mkv")));
        assert!(!is_temp_path(Path::new("[ReleaseGroup] Sousou no Frieren - 01 (1080p).mkv")));
    }
}
