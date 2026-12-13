pub mod anilist_sync;
pub mod anki;
pub mod audio;
pub mod backup;
pub mod commands;
pub mod db;
pub mod dictionary;
pub mod discord;
pub mod franchise;
pub mod indexers;
pub mod logging;
pub mod matcher;
pub mod mobile_sync;
pub mod net_util;
pub mod parser;
pub mod player;
pub mod player_bridge;
pub mod providers;
pub mod qbit;
pub mod quick_dict;
pub mod scan;
pub mod service;
pub mod storage;
pub mod store;
pub mod subtitles;
pub mod watcher;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::Manager;

const SINGLE_INSTANCE_ADDR: ([u8; 4], u16) = ([127, 0, 0, 1], 45879);

fn restore_main_window(app_handle: &tauri::AppHandle) {
    if let Some(st) = app_handle.try_state::<Arc<service::AppState>>() {
        let st_arc = st.inner().clone();
        st_arc
            .window_hidden_to_tray
            .store(false, std::sync::atomic::Ordering::SeqCst);
        player::warm_standby_delayed(app_handle.clone(), st_arc, 1500);
    }
    if let Some(w) = app_handle.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_always_on_top(true);
        let _ = w.set_focus();
        let _ = w.set_always_on_top(false);
    }
}

fn resolve_instance_lock_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|p| PathBuf::from(p).join("io.github.kyomi.desktop").join(".instance_lock"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|p| {
            PathBuf::from(p)
                .join("Library")
                .join("Application Support")
                .join("io.github.kyomi.desktop")
                .join(".instance_lock")
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
            })
            .map(|p| p.join("io.github.kyomi.desktop").join(".instance_lock"))
    }
}

fn write_instance_lock_secret(path: &std::path::Path, secret: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
        {
            let _ = f.write_all(secret.as_bytes());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = std::fs::write(path, secret.as_bytes());
    }
}

fn perform_graceful_shutdown(app_handle: &tauri::AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
    if SHUTTING_DOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(st) = app_handle.try_state::<Arc<service::AppState>>() {
        let st_arc = st.inner().clone();
        player::shutdown_standby(&st_arc);
        crate::backup::write_safety_copy(&st_arc);
        let conn = st_arc.db();
        let _ = subtitles::cleanup_watched_subtitles(&conn, &st_arc.data_dir);
    }
    quick_dict::close_popup(app_handle);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let single_instance_listener: Option<(TcpListener, String)> =
        if std::env::var_os("KYOMI_DATA_DIR").is_none() {
            let addr = SocketAddr::from(SINGLE_INSTANCE_ADDR);
            let lock_path = resolve_instance_lock_path();
            match TcpListener::bind(addr) {
                Ok(listener) => {
                    let secret = db::random_hex_token(16);
                    if let Some(ref lp) = lock_path {
                        write_instance_lock_secret(lp, &secret);
                    }
                    Some((listener, secret))
                }
                Err(_) => {
                    let existing_secret = lock_path
                        .as_deref()
                        .and_then(|lp| std::fs::read_to_string(lp).ok())
                        .map(|s| s.trim().to_string())
                        .filter(|s| s.len() >= 16);
                    if let Some(secret) = existing_secret {
                        if let Ok(mut stream) =
                            TcpStream::connect_timeout(&addr, Duration::from_millis(400))
                        {
                            let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                            let req = format!("KYOMI_SHOW {secret}\n");
                            let expected_ack = format!("KYOMI_OK {secret}");
                            if stream.write_all(req.as_bytes()).is_ok() && stream.flush().is_ok() {
                                let mut ack = [0u8; 128];
                                let n = stream.read(&mut ack).unwrap_or(0);
                                let ack_str = std::str::from_utf8(&ack[..n]).unwrap_or("").trim();
                                if ack_str == expected_ack {
                                    return;
                                }
                            }
                        }
                    }
                    None
                }
            }
        } else {
            None
        };

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init());
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    builder
        .setup(move |app| {
            #[cfg_attr(not(debug_assertions), allow(unused_mut))]
            let mut data_dir = app.path().app_data_dir()?;
            #[cfg(debug_assertions)]
            if let Ok(dir) = std::env::var("KYOMI_DATA_DIR") {
                data_dir = PathBuf::from(dir);
            }
            std::fs::create_dir_all(&data_dir)?;

            if let Some((listener, secret)) = single_instance_listener {
                write_instance_lock_secret(&data_dir.join(".instance_lock"), &secret);
                let app_handle = app.handle().clone();
                std::thread::spawn(move || {
                    let expected_req = format!("KYOMI_SHOW {secret}");
                    let ok_reply = format!("KYOMI_OK {secret}\n");
                    for stream in listener.incoming().flatten() {
                        let mut stream = stream;
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
                        let mut buf = [0u8; 128];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let msg = std::str::from_utf8(&buf[..n]).unwrap_or("").trim();
                        if msg == expected_req {
                            let _ = stream.write_all(ok_reply.as_bytes());
                            let _ = stream.flush();
                            restore_main_window(&app_handle);
                        }
                    }
                });
            }

            logging::init(&data_dir);
            klog!(
                "[kyomi] Kyomi {} starting on {} {}",
                app.package_info().version,
                std::env::consts::OS,
                std::env::consts::ARCH
            );

            let images_dir = data_dir.join("images");
            let _ = std::fs::create_dir_all(&images_dir);
            let _ = app.asset_protocol_scope().allow_directory(&images_dir, true);

            let audio_cache_dir = audio::audio_cache_dir(&data_dir);
            let _ = std::fs::create_dir_all(&audio_cache_dir);
            let _ = app.asset_protocol_scope().allow_directory(&audio_cache_dir, true);

            let conn = db::open(&data_dir.join("kyomi.db"))?;
            let _ = subtitles::cleanup_watched_subtitles(&conn, &data_dir);
            let (watcher, reload_rx) = watcher::WatcherHandle::new();
            let state = Arc::new(service::AppState::new(conn, data_dir.clone(), watcher));
            app.manage(state.clone());

            // Seed starter Japanese Yomitan dictionary in background
            let dict_dir = data_dir.clone();
            std::thread::spawn(move || {
                let _ = dictionary::open_dict_db(&dict_dir);
            });

            commands::allow_all_library_folders_in_scope(app.handle(), &state.db_read());

            let has_folders: bool = state
                .db_read()
                .query_row("SELECT EXISTS(SELECT 1 FROM library_folders)", [], |r| r.get(0))
                .unwrap_or(false);
            if has_folders {
                scan::spawn_scan(app.handle().clone(), state.clone(), None);
            }

            // Background workers: folder watcher, safety backup, AniList sync, Jimaku retry, qBit progress, RSS poller
            watcher::start(app.handle().clone(), state.clone(), reload_rx);
            backup::start_auto(state.clone());
            anilist_sync::start_worker(app.handle().clone(), state.clone());
            subtitles::start_retry_worker(app.handle().clone(), state.clone());
            qbit::start_progress_poller(app.handle().clone(), state.clone());
            indexers::start_rss_poller(app.handle().clone(), state.clone());
            storage::start_worker(app.handle().clone(), state.clone());
            player::warm_standby_delayed(app.handle().clone(), state.clone(), 2500);
            quick_dict::init_from_db(app.handle(), &state);

            #[cfg(desktop)]
            {
                use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
                use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

                let show_item = MenuItem::with_id(app, "show", "Open Kyomi · 興味", true, None::<&str>)?;
                let dict_item = MenuItem::with_id(app, "quick_dict", "Quick Dictionary Lookup", true, None::<&str>)?;
                let check_item = MenuItem::with_id(
                    app,
                    "check_updates",
                    "Check Airing RSS, AniList & Jimaku Now",
                    true,
                    None::<&str>,
                )?;
                let sep = PredefinedMenuItem::separator(app)?;
                let quit_item = MenuItem::with_id(app, "quit", "Quit Kyomi", true, None::<&str>)?;
                let menu = Menu::with_items(app, &[&show_item, &dict_item, &check_item, &sep, &quit_item])?;

                let mut tray_builder = TrayIconBuilder::with_id("kyomi-tray")
                    .tooltip("Kyomi · 興味 — Anime Immersion Suite")
                    .menu(&menu)
                    .show_menu_on_left_click(false)
                    .on_menu_event(|app_handle, event| match event.id.as_ref() {
                        "show" => {
                            restore_main_window(app_handle);
                        }
                        "quick_dict" => {
                            quick_dict::toggle_popup(app_handle);
                        }
                        "check_updates" => {
                            if let Some(st) = app_handle.try_state::<Arc<service::AppState>>() {
                                let st_clone = st.inner().clone();
                                let app_clone = app_handle.clone();
                                tauri::async_runtime::spawn(async move {
                                    let _ = indexers::poll_subscriptions_once(&app_clone, &st_clone).await;
                                    let _ = anilist_sync::sync_now(&app_clone, &st_clone).await;
                                    anilist_sync::check_airing_notifications(&app_clone, &st_clone).await;
                                });
                            }
                        }
                        "quit" => {
                            perform_graceful_shutdown(app_handle);
                            app_handle.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                        | TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        } = event
                        {
                            restore_main_window(tray.app_handle());
                        }
                    });

                if let Some(icon) = app.default_window_icon().cloned() {
                    tray_builder = tray_builder.icon(icon);
                }
                let _ = tray_builder.build(app);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Library & Playback
            commands::library::list_libraries,
            commands::library::create_library,
            commands::library::rename_library,
            commands::library::delete_library,
            commands::library::add_folder,
            commands::library::remove_folder,
            commands::library::start_scan,
            commands::library::is_scanning,
            commands::library::get_library,
            commands::library::get_unmatched,
            commands::library::get_media_detail,
            commands::library::set_watched,
            commands::library::search_anilist,
            commands::library::fix_match,
            commands::library::refresh_media,
            commands::library::open_file,
            commands::library::reveal_file,
            commands::library::detect_players,
            commands::library::play_episode,
            commands::library::get_up_next,
            commands::library::get_new_episodes,
            // Catalog, Calendar & People
            commands::catalog::get_seasonal_calendar,
            commands::catalog::get_person_works,
            commands::catalog::browse_catalog,
            commands::catalog::search_people,
            // Settings, AniList, Backups & Diagnostics
            commands::settings::get_prefs,
            commands::settings::set_pref,
            commands::settings::set_media_track_pref,
            commands::settings::rebuild_metadata,
            commands::settings::export_backup,
            commands::settings::preview_backup,
            commands::settings::import_backup,
            commands::settings::backup_status,
            commands::settings::get_diagnostics,
            commands::settings::get_anilist_account,
            commands::settings::anilist_update_entry,
            commands::settings::anilist_start_oauth,
            commands::settings::anilist_disconnect,
            commands::settings::anilist_sync_now,
            commands::settings::set_quick_dict_shortcut,
            commands::settings::toggle_quick_dict,
            commands::settings::hide_quick_dict,
            // Subtitles & Jimaku Sidecars
            commands::subtitles::preview_subtitle_matches,
            commands::subtitles::apply_subtitle_matches,
            commands::subtitles::retime_episode_subtitle,
            commands::subtitles::remove_linked_subtitle,
            commands::subtitles::jimaku_search,
            commands::subtitles::jimaku_download,
            commands::subtitles::inspect_local_subtitle_folder,
            commands::subtitles::sync_library_subtitles,
            // Immersion Hub & Shared Yomitan Dictionaries
            commands::immersion::lookup_japanese_at,
            commands::immersion::list_dictionaries,
            commands::immersion::import_yomitan_dictionary,
            commands::immersion::download_recommended_dictionaries,
            commands::immersion::remove_dictionary,
            commands::immersion::record_word_lookup,
            commands::immersion::set_word_status,
            commands::immersion::delete_immersion_word,
            commands::immersion::get_tracked_surface_forms,
            commands::immersion::set_immersion_daily_goal,
            commands::immersion::log_manual_immersion,
            commands::immersion::get_immersion_overview,
            commands::immersion::get_anilist_immersion_lists,
            commands::immersion::set_anilist_immersion_list,
            // qBittorrent & RSS/Torznab Downloader
            commands::downloader::qbit_status,
            commands::downloader::qbit_auto_configure,
            commands::downloader::qbit_launch,
            commands::downloader::qbit_add_download,
            commands::downloader::qbit_list_downloads,
            commands::downloader::qbit_expand_batch,
            commands::downloader::qbit_dismiss_tracking,
            commands::downloader::list_indexers,
            commands::downloader::save_indexer,
            commands::downloader::toggle_indexer,
            commands::downloader::delete_indexer,
            commands::downloader::test_indexer,
            commands::downloader::search_releases,
            commands::downloader::list_rss_subscriptions,
            commands::downloader::upsert_rss_subscription,
            commands::downloader::delete_rss_subscription,
            commands::downloader::poll_rss_subscriptions_now,
            // 1-Click Send & Two-Way Sync with Kyomi Mobile (iOS & Android)
            commands::mobile::mobile_discover,
            commands::mobile::mobile_discover_all,
            commands::mobile::mobile_status,
            commands::mobile::mobile_transfer_episodes,
            commands::mobile::mobile_transfer_dictionaries,
            commands::mobile::mobile_sync_state,
            commands::mobile::mobile_cancel_transfer,
            // Study Hub & Japanese Pronunciation Audio
            commands::study::get_japanese_audio,
            commands::study::record_word_review,
            commands::study::submit_study_score,
            commands::study::get_study_leaderboard,
            commands::study::get_study_personal_bests,
            // AnkiConnect Mining & Post-Session Recap
            commands::anki::anki_status,
            commands::anki::anki_install_ffmpeg,
            commands::anki::anki_create_kyomi_template,
            commands::anki::anki_get_model_fields,
            commands::anki::anki_mine_word,
            commands::anki::anki_get_session_recap,
            commands::anki::anki_get_recent_mined,
            commands::anki::anki_get_media_data_url,
            commands::anki::anki_update_mined_card,
            commands::anki::anki_delete_mined_card,
            commands::anki::anki_mark_recap_reviewed,
            commands::anki::anki_open_in_browser,
            // Storage Management
            commands::storage::get_storage_overview,
            commands::storage::get_show_storage,
            commands::storage::preview_storage_delete,
            commands::storage::execute_storage_delete,
            commands::storage::set_media_protected,
            commands::storage::cancel_pending_auto_delete,
            commands::storage::clear_artwork_cache,
        ])
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                if window.label() == quick_dict::WINDOW_LABEL {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                let mut minimize_to_tray = true;
                if let Some(st) = window.try_state::<Arc<service::AppState>>() {
                    let st_arc = st.inner().clone();
                    let setting = db::get_setting(&st_arc.db_read(), "pref.minimize_to_tray");
                    if let Ok(Some(val)) = setting {
                        if val == "0" || val.eq_ignore_ascii_case("false") {
                            minimize_to_tray = false;
                        }
                    }
                }
                if minimize_to_tray && window.label() == "main" {
                    api.prevent_close();
                    if let Some(st) = window.try_state::<Arc<service::AppState>>() {
                        let st_arc = st.inner().clone();
                        st_arc
                            .window_hidden_to_tray
                            .store(true, std::sync::atomic::Ordering::SeqCst);
                        player::shutdown_standby(&st_arc);
                    }
                    let _ = window.hide();
                } else if window.label() == "main" {
                    perform_graceful_shutdown(window.app_handle());
                }
            }
            tauri::WindowEvent::Focused(false) => {
                if window.label() == quick_dict::WINDOW_LABEL {
                    use tauri::Emitter;
                    let _ = window.emit("quick-dict-blur", ());
                }
            }
            tauri::WindowEvent::Destroyed => {
                if window.label() == "main" {
                    perform_graceful_shutdown(window.app_handle());
                }
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running Kyomi application");
}
