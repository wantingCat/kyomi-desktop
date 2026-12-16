use super::*;

/// 4-step hands-free Japanese subtitle cascade triggered when a `.mkv`/`.mp4` arrives in a library folder:
/// 1. Inbuilt hoverable Japanese text subtitle track inside the `.mkv`
/// 2. Existing `.ja` sidecar next to the video
/// 3. User-configured Local Subtitle Folders (read-only copy + auto-retime)
/// 4. Jimaku API fallback + airing retry queue
pub async fn auto_sync_episode_jimaku(
    app: &tauri::AppHandle,
    st: &std::sync::Arc<AppState>,
    anilist_id: i64,
    ep_key: &str,
    video_path: &str,
) -> bool {
    let Ok(ep_num) = ep_key.parse::<i64>() else {
        return false;
    };
    if ep_num <= 0 {
        return false;
    }

    let vpath = Path::new(video_path);
    if !vpath.is_file() {
        return false;
    }

    // Step 1: Inbuilt hoverable Japanese text subtitle track inside the MKV — leave file clean!
    let vp_check = vpath.to_path_buf();
    let has_inbuilt = tokio::task::spawn_blocking(move || has_embedded_ja_text_sub(&vp_check))
        .await
        .unwrap_or(false);
    if has_inbuilt {
        let conn = st.db();
        let _ = conn.execute(
            "DELETE FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
            params![anilist_id, ep_key],
        );
        return true;
    }

    // Step 2: Existing `.ja.srt` / `.ja.ass` sidecar already sitting next to the video
    if let Some(existing_sidecar) = discover_existing_ja_sidecar(vpath) {
        let p_str = existing_sidecar.to_string_lossy().to_string();
        let cc = detect_cc_tag(&p_str);
        let conn = st.db();
        let _ = upsert_linked_subtitle(&conn, anilist_id, ep_key, &p_str, "ja", cc, "sidecar", false, None);
        let _ = conn.execute(
            "DELETE FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
            params![anilist_id, ep_key],
        );
        return true;
    }

    {
        let conn = st.db_read();
        if has_saved_subtitle(&conn, anilist_id, ep_key) {
            return true;
        }
    }

    // Step 3: Local Subtitle Folders (read-only copy + auto-retime)
    let st_local = st.clone();
    let ep_key_owned = ep_key.to_string();
    let vp_local = vpath.to_path_buf();
    let local_synced = tokio::task::spawn_blocking(move || {
        try_sync_episode_from_local_folders(&st_local, anilist_id, &ep_key_owned, ep_num, &vp_local)
    })
    .await
    .ok()
    .flatten();
    if local_synced.is_some() {
        let title: String = st
            .db_read()
            .query_row(
                "SELECT COALESCE(title_english, title_romaji, 'Anime') FROM media WHERE anilist_id = ?1",
                [anilist_id],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "Anime".into());
        let _ = tauri::Emitter::emit(
            app,
            "airing-notification",
            serde_json::json!({
                "anilistId": anilist_id,
                "title": title,
                "episode": ep_key,
                "kind": "local_sub",
                "message": format!("Japanese subtitle matched from local folder: {title} · Ep {ep_key}")
            }),
        );
        let _ = tauri::Emitter::emit(app, "library-changed", ());
        return true;
    }

    // Step 4: Jimaku API fallback
    let (auto_sync_on, has_key, is_releasing_or_recent) = {
        let conn = st.db_read();
        let auto_on = db::get_setting(&conn, "pref.jimaku_auto_sync")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let key_ok = get_jimaku_api_key(&conn).is_some();
        let status: Option<String> = conn
            .query_row("SELECT status FROM media WHERE anilist_id = ?1", [anilist_id], |r| r.get(0))
            .ok()
            .flatten();
        let rel = matches!(status.as_deref(), Some("RELEASING") | None);
        (auto_on, key_ok, rel)
    };

    if !auto_sync_on || !has_key {
        return false;
    }

    if check_and_prefetch_jimaku_episode(st, anilist_id, ep_num).await {
        {
            let conn = st.db();
            let _ = conn.execute(
                "DELETE FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
                params![anilist_id, ep_key],
            );
        }
        let title: String = st
            .db_read()
            .query_row(
                "SELECT COALESCE(title_english, title_romaji, 'Anime') FROM media WHERE anilist_id = ?1",
                [anilist_id],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "Anime".into());
        let _ = tauri::Emitter::emit(
            app,
            "airing-notification",
            serde_json::json!({
                "anilistId": anilist_id,
                "title": title,
                "episode": ep_key,
                "kind": "jimaku_sub",
                "message": format!("Japanese sidecar synced: {title} · Ep {ep_key}")
            }),
        );
        let _ = tauri::Emitter::emit(app, "library-changed", ());
        return true;
    }

    // Schedule airing retry checks (30m for 24h, then 6h for 3 days) if not yet available on Jimaku
    if is_releasing_or_recent {
        let now_ts = now();
        let conn = st.db();
        let prev_first: Option<(i64, i64)> = conn
            .query_row(
                "SELECT first_queued_at, attempts FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
                params![anilist_id, ep_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (first_ts, attempts) = prev_first.map(|(f, a)| (f, a + 1)).unwrap_or((now_ts, 1));
        if let Some(delay) = compute_next_jimaku_retry_delay(first_ts, now_ts) {
            let _ = conn.execute(
                "INSERT INTO jimaku_retry_queue (anilist_id, ep_key, video_path, attempts, first_queued_at, next_retry_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(anilist_id, ep_key) DO UPDATE SET
                    video_path = excluded.video_path,
                    attempts = excluded.attempts,
                    next_retry_at = excluded.next_retry_at",
                params![anilist_id, ep_key, video_path, attempts, first_ts, now_ts + delay],
            );
        } else {
            let _ = conn.execute(
                "DELETE FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
                params![anilist_id, ep_key],
            );
        }
    }

    false
}

pub fn start_retry_worker(app: tauri::AppHandle, st: std::sync::Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        loop {
            interval.tick().await;
            let due: Vec<(i64, String, String)> = {
                let conn = st.db_read();
                let Ok(mut stmt) = conn.prepare(
                    "SELECT anilist_id, ep_key, video_path FROM jimaku_retry_queue WHERE next_retry_at <= ?1 LIMIT 10",
                ) else {
                    continue;
                };
                stmt.query_map([now()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .ok()
                    .map(|rows| rows.flatten().collect())
                    .unwrap_or_default()
            };
            for (aid, ep_key, vpath) in due {
                let _ = auto_sync_episode_jimaku(&app, &st, aid, &ep_key, &vpath).await;
            }
        }
    });
}

static SUB_BACKFILL_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SUB_BACKFILL_QUEUED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Spawn a non-blocking background pass that links existing `.ja.srt`/`.ja.ass` sidecars on disk
/// and backfills missing Japanese subtitles from Jimaku across all shows already in the library.
pub fn spawn_backfill_library_subtitles(
    app: tauri::AppHandle,
    st: std::sync::Arc<AppState>,
    force_manual: bool,
) {
    use std::sync::atomic::Ordering;
    if SUB_BACKFILL_ACTIVE.swap(true, Ordering::SeqCst) {
        SUB_BACKFILL_QUEUED.store(true, Ordering::SeqCst);
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut manual = force_manual;
        loop {
            SUB_BACKFILL_QUEUED.store(false, Ordering::SeqCst);
            let _ = backfill_missing_library_subtitles(&app, &st, manual).await;
            manual = false;
            if !SUB_BACKFILL_QUEUED.load(Ordering::SeqCst) {
                break;
            }
        }
        SUB_BACKFILL_ACTIVE.store(false, Ordering::SeqCst);
    });
}

/// Backfill missing `.ja` sidecars across all owned episodes in `local_files`.
pub async fn backfill_missing_library_subtitles(
    app: &tauri::AppHandle,
    st: &std::sync::Arc<AppState>,
    force_manual: bool,
) -> usize {
    let candidates: Vec<(i64, String, String)> = {
        let conn = st.db_read();
        let Ok(mut stmt) = conn.prepare(
            "SELECT anilist_id, ep_key, path
             FROM local_files
             WHERE anilist_id IS NOT NULL
               AND ep_key IS NOT NULL
               AND ep_key NOT LIKE 'S%'
               AND ep_key NOT LIKE 'extra:%'
             ORDER BY anilist_id, CAST(ep_key AS INTEGER), id",
        ) else {
            return 0;
        };
        let rows: Vec<(i64, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .ok()
            .map(|it| it.flatten().collect())
            .unwrap_or_default();
        rows.into_iter()
            .filter(|(aid, ek, _)| !has_saved_subtitle(&conn, *aid, ek))
            .collect()
    };

    if candidates.is_empty() {
        return 0;
    }

    // Pass 1: Skip episodes with inbuilt MKV Japanese text subs, and link existing `.ja` sidecars on disk
    let mut synced_total = 0usize;
    let mut after_pass1: Vec<(i64, String, String)> = Vec::new();
    for (aid, ep_key, vpath) in candidates {
        let vp = Path::new(&vpath);
        if !vp.is_file() {
            continue;
        }
        let vp_check = vp.to_path_buf();
        let has_inbuilt = tokio::task::spawn_blocking(move || has_embedded_ja_text_sub(&vp_check))
            .await
            .unwrap_or(false);
        if has_inbuilt {
            continue;
        }
        if let Some(existing_sc) = discover_existing_ja_sidecar(vp) {
            let p_str = existing_sc.to_string_lossy().to_string();
            let cc = detect_cc_tag(&p_str);
            let conn = st.db();
            let _ = upsert_linked_subtitle(&conn, aid, &ep_key, &p_str, "ja", cc, "sidecar", false, None);
            synced_total += 1;
        } else {
            after_pass1.push((aid, ep_key, vpath));
        }
    }

    if synced_total > 0 {
        let _ = tauri::Emitter::emit(app, "library-changed", ());
    }
    if after_pass1.is_empty() {
        return synced_total;
    }

    // Pass 2: Resolve remaining episodes from user-configured Local Subtitle Folders (read-only + auto-retime)
    let has_local_folders = !get_local_subtitle_folders(&st.db_read()).is_empty();
    let mut still_missing: Vec<(i64, String, String)> = Vec::new();
    if has_local_folders {
        let total_local = after_pass1.len();
        let mut local_synced_here = 0usize;
        for (idx, (aid, ep_key, vpath)) in after_pass1.into_iter().enumerate() {
            let Ok(ep_num) = ep_key.parse::<i64>() else {
                still_missing.push((aid, ep_key, vpath));
                continue;
            };
            if ep_num <= 0 {
                still_missing.push((aid, ep_key, vpath));
                continue;
            }
            if idx % 10 == 0 {
                let _ = tauri::Emitter::emit(
                    app,
                    "scan-progress",
                    crate::scan::ScanProgress {
                        phase: "subtitles".into(),
                        current: idx + 1,
                        total: total_local,
                        message: "Checking local subtitle folders…".into(),
                    },
                );
            }
            let st_local = st.clone();
            let ek_clone = ep_key.clone();
            let vp_clone = PathBuf::from(&vpath);
            let ok = tokio::task::spawn_blocking(move || {
                try_sync_episode_from_local_folders(&st_local, aid, &ek_clone, ep_num, &vp_clone)
                    .is_some()
            })
            .await
            .unwrap_or(false);
            if ok {
                synced_total += 1;
                local_synced_here += 1;
            } else {
                still_missing.push((aid, ep_key, vpath));
            }
        }
        if local_synced_here > 0 {
            let _ = tauri::Emitter::emit(app, "library-changed", ());
        }
        if still_missing.is_empty() {
            let _ = tauri::Emitter::emit(
                app,
                "scan-progress",
                crate::scan::ScanProgress {
                    phase: "done".into(),
                    current: total_local,
                    total: total_local,
                    message: "Local subtitle sync complete".into(),
                },
            );
            return synced_total;
        }
    } else {
        still_missing = after_pass1;
    }

    // Pass 3: Jimaku API fallback for anything still missing
    let (auto_sync_on, has_key) = {
        let conn = st.db_read();
        let auto_on = db::get_setting(&conn, "pref.jimaku_auto_sync")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let key_ok = get_jimaku_api_key(&conn).is_some();
        (auto_on, key_ok)
    };

    if (!auto_sync_on && !force_manual) || !has_key {
        if has_local_folders {
            let _ = tauri::Emitter::emit(
                app,
                "scan-progress",
                crate::scan::ScanProgress {
                    phase: "done".into(),
                    current: 1,
                    total: 1,
                    message: "Local subtitle sync complete".into(),
                },
            );
        }
        return synced_total;
    }

    // Group remaining episodes by show (`anilist_id`) so each show only queries Jimaku once
    let mut by_show: Vec<(i64, Vec<(String, String)>)> = Vec::new();
    for (aid, ek, vp) in still_missing {
        if let Some(last) = by_show.last_mut().filter(|(id, _)| *id == aid) {
            last.1.push((ek, vp));
        } else {
            by_show.push((aid, vec![(ek, vp)]));
        }
    }

    let total_shows = by_show.len();
    let mut synced_shows = 0usize;

    for (idx, (aid, eps)) in by_show.into_iter().enumerate() {
        let show_title: String = st
            .db_read()
            .query_row(
                "SELECT COALESCE(title_english, title_romaji, title_native, 'Anime') FROM media WHERE anilist_id = ?1",
                [aid],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| format!("Show #{aid}"));

        let _ = tauri::Emitter::emit(
            app,
            "scan-progress",
            crate::scan::ScanProgress {
                phase: "subtitles".into(),
                current: idx + 1,
                total: total_shows,
                message: format!("Syncing Jimaku subtitles: {show_title}…"),
            },
        );

        // Probe Jimaku entry & file list once per show (cached in `jimaku_cache`)
        let Ok(probe) = jimaku_search_files(st, aid, None).await else {
            tokio::time::sleep(Duration::from_millis(300)).await;
            continue;
        };
        if probe.entry.is_none() || probe.files.is_empty() {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        }

        let mut show_synced_any = false;
        for (ep_key, _vpath) in eps {
            let Ok(ep_num) = ep_key.parse::<i64>() else {
                continue;
            };
            if ep_num <= 0 {
                continue;
            }
            if has_saved_subtitle(&st.db_read(), aid, &ep_key) {
                continue;
            }
            if check_and_prefetch_jimaku_episode(st, aid, ep_num).await {
                synced_total += 1;
                show_synced_any = true;
                let _ = st.db().execute(
                    "DELETE FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
                    params![aid, ep_key],
                );
                // Polite pacing between file downloads
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }

        if show_synced_any {
            synced_shows += 1;
            let _ = tauri::Emitter::emit(app, "library-changed", ());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let _ = tauri::Emitter::emit(
        app,
        "scan-progress",
        crate::scan::ScanProgress {
            phase: "done".into(),
            current: total_shows,
            total: total_shows,
            message: if synced_total > 0 {
                format!("Synced {synced_total} Japanese subtitle sidecar(s) across {synced_shows} show(s)")
            } else {
                "Jimaku subtitle check complete".into()
            },
        },
    );
    let _ = tauri::Emitter::emit(app, "scan-finished", ());

    if synced_total > 0 {
        let _ = tauri::Emitter::emit(
            app,
            "airing-notification",
            serde_json::json!({
                "anilistId": 0,
                "title": "Jimaku Sidecars Synced",
                "episode": "",
                "kind": "jimaku_sub",
                "message": format!("Synced & retimed {synced_total} Japanese .ja sidecar(s) across {synced_shows} show(s).")
            }),
        );
    }

    synced_total
}
