//! Preferences, AniList OAuth/Sync, Backup & Restore, and Diagnostics commands.

use crate::backup;
use crate::commands::{allow_all_library_folders_in_scope, err, CmdResult, St};
use crate::db;
use crate::player;
use crate::scan;
use serde::Serialize;
use std::collections::HashMap;
use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn get_prefs(st: St<'_>) -> CmdResult<HashMap<String, String>> {
    let conn = st.db_read();
    let mut stmt = conn
        .prepare("SELECT key, value FROM settings WHERE key LIKE 'pref.%'")
        .map_err(err)?;
    let mut rows: HashMap<String, String> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(err)?
        .flatten()
        .map(|(k, v)| (k.strip_prefix("pref.").unwrap_or(&k).to_string(), v))
        .collect();

    for &(full_key, default_val) in db::DEFAULT_PREFS {
        let short = full_key.strip_prefix("pref.").unwrap_or(full_key);
        rows.entry(short.to_string())
            .or_insert_with(|| default_val.to_string());
    }
    Ok(rows)
}

#[tauri::command]
pub async fn set_pref(app: AppHandle, st: St<'_>, key: String, value: String) -> CmdResult<()> {
    let clean_key = key.trim().strip_prefix("pref.").unwrap_or(key.trim());
    if clean_key.is_empty() {
        return Err("Empty preference key".into());
    }
    if clean_key == "discord_rpc" && value == "0" {
        st.discord.clear();
    }
    db::set_setting(&st.db(), &format!("pref.{clean_key}"), &value).map_err(err)?;
    if clean_key == "folder_watcher" {
        st.watcher.reload();
    }
    if clean_key == "player_prewarm" {
        if value.trim() == "0" || value.trim().eq_ignore_ascii_case("false") {
            player::shutdown_standby(&st);
        } else {
            player::warm_standby_delayed(app.clone(), st.inner().clone(), 400);
        }
    } else if clean_key.starts_with("player_")
        || clean_key == "watched_threshold"
        || clean_key == "anki_enabled"
    {
        crate::player_bridge::push_player_settings_live(&st);
    } else if clean_key == "quick_dict_corner" || clean_key == "quick_dict_hide_on_blur" {
        crate::quick_dict::refresh_visible_popup(&app);
    }
    if clean_key == "smart_download_priority" {
        let app_dl = app.clone();
        let st_dl = st.inner().clone();
        tauri::async_runtime::spawn(async move {
            if let Ok(list) = crate::qbit::list_kyomi_downloads(&st_dl).await {
                let _ = app_dl.emit("qbit-progress", &list);
            }
        });
    }
    if (clean_key == "jimaku_api_key" && !value.trim().is_empty())
        || (clean_key == "jimaku_auto_sync" && value.trim() == "1")
    {
        // Clear negative Jimaku entry cache and immediately backfill library episodes missing `.ja` sidecars
        let _ = st.db().execute("DELETE FROM jimaku_cache WHERE payload = 'null'", []);
        crate::subtitles::spawn_backfill_library_subtitles(app, st.inner().clone(), false);
    } else if clean_key == "local_subtitle_folders" {
        let folders: Vec<String> = serde_json::from_str(&value).unwrap_or_default();
        if !folders.is_empty() {
            crate::subtitles::spawn_backfill_library_subtitles(app, st.inner().clone(), false);
        }
    } else if clean_key == "storage_auto_delete_watched" {
        if value.trim() == "0" || value.trim().eq_ignore_ascii_case("false") {
            let _ = crate::storage::cancel_pending_auto_delete(&st.db(), None);
        }
    } else if clean_key == "storage_auto_delete_delay" {
        let _ = crate::storage::reschedule_pending_auto_delete(&st.db());
        let app_sw = app.clone();
        let st_sw = st.inner().clone();
        tauri::async_runtime::spawn(async move {
            crate::storage::process_auto_delete_queue(&app_sw, &st_sw, None).await;
        });
    }
    crate::backup::mark_dirty();
    Ok(())
}

#[tauri::command]
pub async fn set_media_track_pref(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    pref: Option<db::MediaTrackPref>,
) -> CmdResult<()> {
    db::set_media_track_pref(&st.db(), anilist_id, pref).map_err(err)?;
    let _ = app.emit("library-changed", ());
    crate::backup::mark_dirty();
    Ok(())
}

#[tauri::command]
pub async fn rebuild_metadata(app: AppHandle, st: St<'_>) -> CmdResult<()> {
    {
        let conn = st.db();
        conn.execute_batch(
            "DELETE FROM episodes;
             DELETE FROM media_relations;
             DELETE FROM media;
             UPDATE match_groups SET attempted = 0 WHERE manual = 0;
             UPDATE local_files SET ep_key = NULL WHERE anilist_id IS NULL;",
        )
        .map_err(err)?;
    }

    let img_dir = st.data_dir.join("images");
    let _ = tokio::task::spawn_blocking(move || {
        for sub in ["covers", "banners", "logos", "thumbs"] {
            let p = img_dir.join(sub);
            if p.exists() {
                let _ = std::fs::remove_dir_all(&p);
                let _ = std::fs::create_dir_all(&p);
            }
        }
    })
    .await;

    let _ = app.emit("library-changed", ());
    scan::spawn_scan(app, st.inner().clone(), None);
    Ok(())
}

#[tauri::command]
pub async fn export_backup(st: St<'_>, path: String) -> CmdResult<backup::BackupSummary> {
    let snap = backup::snapshot(&st.db()).map_err(|e| format!("Could not read backup data: {e:#}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        let p = std::path::PathBuf::from(&path);
        backup::write_file(&p, &snap).map_err(|e| format!("{e:#}"))?;
        Ok(backup::summarize(&p, &snap))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn preview_backup(path: String) -> CmdResult<backup::BackupSummary> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = std::path::PathBuf::from(&path);
        let b = backup::read_file(&p).map_err(|e| format!("{e:#}"))?;
        Ok(backup::summarize(&p, &b))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn import_backup(
    app: AppHandle,
    st: St<'_>,
    path: String,
    options: backup::ImportOptions,
) -> CmdResult<backup::ImportReport> {
    let b = tauri::async_runtime::spawn_blocking(move || {
        backup::read_file(std::path::Path::new(&path))
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))?;
    let report = backup::apply(&st.db(), &b, &options).map_err(|e| format!("{e:#}"))?;

    if options.libraries {
        allow_all_library_folders_in_scope(&app, &st.db_read());
    }
    if options.settings {
        let rpc_off = db::get_setting(&st.db_read(), "pref.discord_rpc")
            .ok()
            .flatten()
            .as_deref()
            == Some("0");
        if rpc_off {
            st.discord.clear();
        }
    }
    st.watcher.reload();
    crate::backup::mark_dirty();
    let _ = app.emit("library-changed", ());
    if options.libraries || options.matches {
        scan::spawn_scan(app, st.inner().clone(), None);
    }
    Ok(report)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyCopy {
    pub path: String,
    pub modified: Option<i64>,
}

#[tauri::command]
pub async fn backup_status(st: St<'_>) -> CmdResult<Vec<SafetyCopy>> {
    let dir = st.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        backup::safety_paths(&dir)
            .into_iter()
            .map(|p| {
                let modified = std::fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64);
                SafetyCopy {
                    path: p.to_string_lossy().to_string(),
                    modified,
                }
            })
            .collect()
    })
    .await
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub report: String,
    pub log_path: String,
    pub players: Vec<player::Detected>,
    pub log_tail: Vec<String>,
}

async fn folders_reachable(paths: &[String]) -> Vec<Option<bool>> {
    let tasks: Vec<_> = paths
        .iter()
        .map(|p| {
            let p = p.clone();
            tauri::async_runtime::spawn_blocking(move || std::path::Path::new(&p).is_dir())
        })
        .collect();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(1500);
    let mut out = Vec::with_capacity(tasks.len());
    for t in tasks {
        out.push(match tokio::time::timeout_at(deadline, t).await {
            Ok(Ok(ok)) => Some(ok),
            _ => None,
        });
    }
    out
}

#[tauri::command]
pub async fn get_diagnostics(app: AppHandle, st: St<'_>) -> CmdResult<Diagnostics> {
    use std::fmt::Write as _;

    struct Snap {
        libs: Vec<(i64, String)>,
        folders: Vec<(i64, String)>,
        files: i64,
        matched: i64,
        unmatched: i64,
        watched: i64,
        progress: i64,
        indexers: i64,
        subs: i64,
        settings: Vec<(String, String)>,
    }
    let st_arc = st.inner().clone();
    let snap = tokio::task::spawn_blocking(move || {
        let conn = st_arc.db_read();
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
        let list = |sql: &str| -> Vec<(i64, String)> {
            conn.prepare(sql)
                .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default()
        };
        let settings: Vec<(String, String)> = conn
            .prepare("SELECT key, value FROM settings WHERE key LIKE 'pref.%' ORDER BY key")
            .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .unwrap_or_default();
        Snap {
            libs: list("SELECT id, name FROM libraries ORDER BY id"),
            folders: list("SELECT library_id, path FROM library_folders ORDER BY id"),
            files: count("SELECT COUNT(*) FROM local_files"),
            matched: count("SELECT COUNT(DISTINCT anilist_id) FROM local_files WHERE anilist_id IS NOT NULL"),
            unmatched: count("SELECT COUNT(*) FROM match_groups WHERE anilist_id IS NULL"),
            watched: count("SELECT COUNT(*) FROM watch_state"),
            progress: count("SELECT COUNT(*) FROM watch_progress"),
            indexers: count("SELECT COUNT(*) FROM indexers WHERE enabled = 1"),
            subs: count("SELECT COUNT(*) FROM rss_subscriptions WHERE enabled = 1"),
            settings,
        }
    })
    .await
    .map_err(err)?;

    let folder_paths: Vec<String> = snap.folders.iter().map(|(_, p)| p.clone()).collect();
    let reachable = folders_reachable(&folder_paths).await;
    let players = tauri::async_runtime::spawn_blocking(player::detect_all)
        .await
        .unwrap_or_default();
    let data_dir = st.data_dir.clone();
    let (db_size, log_tail) = {
        let dir = data_dir.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let db_len = std::fs::metadata(dir.join("kyomi.db"))
                .map(|m| m.len())
                .unwrap_or(0);
            let redacted_tail: Vec<String> = crate::logging::tail(&dir, 120)
                .into_iter()
                .map(|line| db::redact_sensitive_text(&line))
                .collect();
            (db_len, redacted_tail)
        })
        .await
        .map_err(err)?
    };

    let mut r = String::new();
    let _ = writeln!(r, "Kyomi diagnostics — {}", chrono::Local::now().format("%Y-%m-%d %H:%M"));
    let _ = writeln!(
        r,
        "App: Kyomi {} ({})",
        app.package_info().version,
        if cfg!(debug_assertions) { "debug" } else { "release" }
    );
    let _ = writeln!(r, "OS: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(r, "WebView: {}", tauri::webview_version().unwrap_or_else(|_| "unknown".into()));
    let _ = writeln!(r, "Data folder: {}", data_dir.display());
    let _ = writeln!(r, "Database: {:.1} MB", db_size as f64 / 1_048_576.0);

    let _ = writeln!(r, "\n[Library]");
    for (id, name) in &snap.libs {
        let _ = writeln!(r, "- {name}");
        for ((lib, path), ok) in snap.folders.iter().zip(&reachable) {
            if lib == id {
                let state = match ok {
                    Some(true) => "ok",
                    Some(false) => "NOT FOUND",
                    None => "no response (sleeping drive?)",
                };
                let _ = writeln!(r, "    {path}  [{state}]");
            }
        }
    }
    let _ = writeln!(
        r,
        "Files: {} · matched shows: {} · unmatched groups: {} · indexers: {} · airing subs: {}",
        snap.files, snap.matched, snap.unmatched, snap.indexers, snap.subs
    );
    let _ = writeln!(r, "Watched episodes: {} · resume points: {}", snap.watched, snap.progress);

    let _ = writeln!(r, "\n[Playback]");
    if players.is_empty() {
        let _ = writeln!(r, "Detected players: none");
    }
    for p in &players {
        let _ = writeln!(r, "Detected {}: {}", p.kind, p.path);
    }

    let _ = writeln!(r, "\n[Settings]");
    for (k, v) in &snap.settings {
        let shown: std::borrow::Cow<'_, str> = if backup::is_sensitive_setting_key(k) && !v.is_empty() {
            std::borrow::Cow::Borrowed("(set, hidden)")
        } else {
            std::borrow::Cow::Owned(db::redact_sensitive_text(v))
        };
        let _ = writeln!(r, "{} = {}", k.strip_prefix("pref.").unwrap_or(k), shown);
    }

    let _ = writeln!(r, "\n[Recent log]");
    for l in log_tail.iter().rev().take(60).collect::<Vec<_>>().into_iter().rev() {
        let _ = writeln!(r, "{l}");
    }

    Ok(Diagnostics {
        report: r,
        log_path: crate::logging::log_path(&data_dir).to_string_lossy().to_string(),
        players,
        log_tail,
    })
}

#[tauri::command]
pub async fn get_anilist_account(st: St<'_>) -> CmdResult<crate::anilist_sync::AnilistAccount> {
    Ok(crate::anilist_sync::get_account(&st.db()))
}

#[tauri::command]
pub async fn anilist_update_entry(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    status: Option<String>,
    progress: Option<i64>,
    score: Option<f64>,
) -> CmdResult<crate::anilist_sync::AnilistRemoteEntry> {
    crate::anilist_sync::update_entry(&app, st.inner(), anilist_id, status, progress, score)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn anilist_start_oauth(
    app: AppHandle,
    st: St<'_>,
    client_id: Option<String>,
) -> CmdResult<String> {
    crate::anilist_sync::start_oauth_flow(app, st.inner().clone(), client_id).map_err(err)
}

#[tauri::command]
pub async fn anilist_disconnect(
    app: AppHandle,
    st: St<'_>,
) -> CmdResult<crate::anilist_sync::AnilistAccount> {
    let acct = {
        let conn = st.db();
        crate::anilist_sync::disconnect(&conn).map_err(err)?;
        crate::anilist_sync::get_account(&conn)
    };
    let _ = app.emit("anilist-changed", &acct);
    Ok(acct)
}

#[tauri::command]
pub async fn anilist_sync_now(
    app: AppHandle,
    st: St<'_>,
) -> CmdResult<crate::anilist_sync::AnilistSyncReport> {
    crate::anilist_sync::sync_now(&app, st.inner())
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn set_quick_dict_shortcut(
    app: AppHandle,
    st: St<'_>,
    enabled: bool,
    shortcut: String,
) -> CmdResult<()> {
    let prev = crate::quick_dict::read_config(st.inner());
    let clean_shortcut = shortcut.trim().to_string();
    crate::quick_dict::apply_shortcut(
        &app,
        enabled,
        &clean_shortcut,
        Some((prev.enabled, prev.shortcut)),
    )?;
    {
        let conn = st.db();
        db::set_setting(&conn, "pref.quick_dict_enabled", if enabled { "1" } else { "0" }).map_err(err)?;
        if !clean_shortcut.is_empty() {
            db::set_setting(&conn, "pref.quick_dict_shortcut", &clean_shortcut).map_err(err)?;
        }
    }
    crate::quick_dict::refresh_visible_popup(&app);
    crate::backup::mark_dirty();
    Ok(())
}

#[tauri::command]
pub async fn toggle_quick_dict(app: AppHandle) -> CmdResult<()> {
    crate::quick_dict::toggle_popup(&app);
    Ok(())
}

#[tauri::command]
pub async fn hide_quick_dict(app: AppHandle) -> CmdResult<()> {
    crate::quick_dict::hide_popup(&app);
    Ok(())
}
