//! Two-way Immersion RPC bridge (`\\.\pipe\kyomi-rpc-<session_id>`) between Kyomi Desktop
//! and the bundled `kyomi-player` (Tokyo Night Memento fork).
//!
//! Protocol: Newline-delimited JSON messages over Named Pipe (Windows) or Unix Domain Socket.
//! - Server → Player (`session_init`): sends `anilistId`, `epKey`, `hasNextEpisode`, `trackedForms`
//! - Player → Server (`word_lookup`): hovered word lookup in `kyomi-player` -> increments `lookup_count`
//!   in `immersion_words`, records `immersion_contexts`, replies with `{"type": "word_status", ...}`
//! - Player → Server (`set_word_status`): `Track / Known / Ignore` pill click -> updates `immersion_words`
//!   immediately and replies with updated `word_status` + `trackedForms`.

use crate::commands::immersion::{
    get_tracked_surface_forms_conn, record_word_lookup_conn, set_word_status_conn,
    RecordWordLookupInput, SetWordStatusInput,
};
use crate::service::AppState;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

pub fn rpc_address(tag: &str) -> String {
    if cfg!(windows) {
        format!(r"\\.\pipe\kyomi-rpc-{tag}")
    } else {
        std::env::temp_dir()
            .join(format!("kyomi-rpc-{tag}.sock"))
            .to_string_lossy()
            .to_string()
    }
}

/// Locate the bundled `kyomi-player` binary (staged in `bin/kyomi-player/` or dev `kyomi-player/build/`).
pub fn resolve_kyomi_player_exe() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "kyomi-player.exe"
    } else {
        "kyomi-player"
    };

    let mut candidates = Vec::new();
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            candidates.push(dir.join("bin").join("kyomi-player").join(bin_name));
            candidates.push(dir.join("resources").join("bin").join("kyomi-player").join(bin_name));
            candidates.push(dir.join(bin_name));
            // Dev workspace paths relative to target/debug/
            if let Some(ws_root) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                candidates.push(ws_root.join("src-tauri").join("bin").join("kyomi-player").join(bin_name));
                candidates.push(ws_root.join("kyomi-player").join("build").join(bin_name));
                candidates.push(ws_root.join("kyomi-player").join("build").join("Release").join(bin_name));
            }
        }
    }

    // Check relative to CARGO_MANIFEST_DIR in dev/test builds
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest_dir.join("bin").join("kyomi-player").join(bin_name));
    if let Some(repo_root) = manifest_dir.parent() {
        candidates.push(repo_root.join("kyomi-player").join("build").join(bin_name));
    }

    candidates.into_iter().find(|p| p.is_file())
}

pub fn build_session_init_json(
    conn: &rusqlite::Connection,
    anilist_id: i64,
    ep_key: &str,
    has_next_episode: bool,
) -> Value {
    build_session_init_json_opts(conn, anilist_id, ep_key, has_next_episode, false)
}

pub fn build_player_settings_json(conn: &rusqlite::Connection) -> Value {
    let get = |k: &str, default_val: &str| -> String {
        crate::db::get_setting(conn, &format!("pref.{k}"))
            .ok()
            .flatten()
            .unwrap_or_else(|| default_val.to_string())
    };
    let get_bool = |k: &str, default_val: bool| -> bool {
        let s = get(k, if default_val { "1" } else { "0" });
        s != "0" && !s.eq_ignore_ascii_case("false")
    };
    let get_f64 = |k: &str, default_val: f64| -> f64 {
        get(k, &default_val.to_string())
            .parse::<f64>()
            .unwrap_or(default_val)
    };
    let get_i64 = |k: &str, default_val: i64| -> i64 {
        get(k, &default_val.to_string())
            .parse::<i64>()
            .unwrap_or(default_val)
    };

    json!({
        "subFont": get("player_sub_font", ""),
        "subScale": get_f64("player_sub_scale", 0.05).clamp(0.02, 0.12),
        "subOffset": get_f64("player_sub_offset", 0.025).clamp(0.0, 0.25),
        "subStroke": get_f64("player_sub_stroke", 11.0).clamp(0.0, 25.0),
        "subBgAlpha": get_i64("player_sub_bg_alpha", 0).clamp(0, 220),
        "furigana": get_bool("player_furigana", false),
        "furiganaRatio": get_f64("player_furigana_ratio", 0.42).clamp(0.25, 0.65),
        "subAutoPause": get_bool("player_sub_auto_pause", false),
        "subCursorShow": get_bool("player_sub_cursor_show", false),
        "lookupMethod": get("player_lookup_method", "hover"),
        "lookupDelay": get_i64("player_lookup_delay", 250).clamp(0, 1000),
        "pauseOnHover": get_bool("player_pause_on_hover", true),
        "popupWidth": get_i64("player_popup_width", 440).clamp(300, 700),
        "popupHeight": get_i64("player_popup_height", 320).clamp(220, 600),
        "glossaryStyle": get("player_glossary_style", "bullet"),
        "skipOpedButton": get_bool("player_skip_oped_button", true),
        "autoSkipOped": get_bool("player_auto_skip_oped", false),
        "previewThumbs": get_bool("player_preview_thumbs", true),
        "oscDuration": get_i64("player_osc_duration", 2000).clamp(750, 6000),
        "autoFit": get_bool("player_auto_fit", false),
        "watchedThreshold": (get_f64("watched_threshold", 85.0) / 100.0).clamp(0.5, 1.0),
        "ankiEnabled": get_bool("anki_enabled", false),
    })
}

fn get_anki_mined_map_conn(conn: &rusqlite::Connection) -> serde_json::Map<String, Value> {
    let mut map = serde_json::Map::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT expression, reading, anki_note_id FROM immersion_words WHERE anki_note_id IS NOT NULL",
    ) else {
        return map;
    };
    if let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    }) {
        for (expr, read, note_id) in rows.flatten() {
            map.insert(format!("{expr}|{read}"), Value::from(note_id));
        }
    }
    map
}

pub fn push_player_settings_live(st: &AppState) -> bool {
    let settings = build_player_settings_json(&st.db_read());
    st.push_rpc_json(&json!({
        "type": "update_settings",
        "playerSettings": settings,
    }))
}

pub fn push_skip_times_live(
    st: &AppState,
    op: Option<(f64, f64)>,
    ed: Option<(f64, f64)>,
    source: &str,
) -> bool {
    st.push_rpc_json(&json!({
        "type": "skip_times",
        "opStart": op.map(|(s, _)| s).unwrap_or(-1.0),
        "opEnd": op.map(|(_, e)| e).unwrap_or(-1.0),
        "edStart": ed.map(|(s, _)| s).unwrap_or(-1.0),
        "edEnd": ed.map(|(_, e)| e).unwrap_or(-1.0),
        "source": source,
    }))
}

pub fn build_session_init_json_opts(
    conn: &rusqlite::Connection,
    anilist_id: i64,
    ep_key: &str,
    has_next_episode: bool,
    activate_window: bool,
) -> Value {
    let tracked = get_tracked_surface_forms_conn(conn).unwrap_or_default();
    let anki_mined = get_anki_mined_map_conn(conn);
    let show_title: String = conn
        .query_row(
            "SELECT COALESCE(title_english, title_romaji, title_native, '') FROM media WHERE anilist_id = ?1",
            [anilist_id],
            |r| r.get(0),
        )
        .unwrap_or_default();
    let player_settings = build_player_settings_json(conn);
    json!({
        "type": "session_init",
        "anilistId": anilist_id,
        "epKey": ep_key,
        "showTitle": show_title,
        "hasNextEpisode": has_next_episode,
        "activateWindow": activate_window,
        "trackedForms": tracked,
        "ankiMinedMap": anki_mined,
        "playerSettings": player_settings,
    })
}

/// Process a single JSON RPC message from `kyomi-player` against SQLite and return the JSON reply.
pub fn handle_rpc_message(
    conn: &rusqlite::Connection,
    default_anilist_id: i64,
    default_ep_key: &str,
    msg: &Value,
) -> Option<Value> {
    let event = msg.get("event").and_then(|v| v.as_str()).unwrap_or("");
    let request_id = msg.get("requestId").cloned().unwrap_or(Value::Null);

    match event {
        "word_lookup" => {
            let expression = msg.get("expression").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let reading = msg.get("reading").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let matched_text = msg
                .get("matched")
                .or_else(|| msg.get("matchedText"))
                .and_then(|v| v.as_str())
                .unwrap_or(&expression)
                .to_string();
            let sentence = msg.get("sentence").and_then(|v| v.as_str()).map(String::from);
            let position_sec = msg
                .get("posSec")
                .or_else(|| msg.get("positionSec"))
                .and_then(|v| v.as_f64());
            let anilist_id = msg
                .get("anilistId")
                .and_then(|v| v.as_i64())
                .or(if default_anilist_id > 0 { Some(default_anilist_id) } else { None });
            let ep_key = msg
                .get("epKey")
                .and_then(|v| v.as_str())
                .map(String::from)
                .or_else(|| {
                    if !default_ep_key.is_empty() {
                        Some(default_ep_key.to_string())
                    } else {
                        None
                    }
                });

            let furigana = msg
                .get("furigana")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let glossaries = msg
                .get("glossaries")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let pitches = msg
                .get("pitches")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let frequencies = msg
                .get("frequencies")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let pos_tags = msg
                .get("posTags")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let input = RecordWordLookupInput {
                expression,
                reading,
                matched_text,
                furigana,
                glossaries,
                pitches,
                frequencies,
                pos_tags,
                anilist_id,
                ep_key,
                sentence,
                position_sec,
                sub_start_sec: msg.get("subStartSec").and_then(|v| v.as_f64()).filter(|&v| v >= 0.0),
                sub_end_sec: msg.get("subEndSec").and_then(|v| v.as_f64()).filter(|&v| v > 0.0),
                audio_track_idx: msg.get("audioTrackIdx").and_then(|v| v.as_i64()).filter(|&v| v > 0),
            };

            match record_word_lookup_conn(conn, input, false) {
                Ok(res) => Some(json!({
                    "type": "word_status",
                    "requestId": request_id,
                    "id": res.id,
                    "expression": res.expression,
                    "reading": res.reading,
                    "status": res.status,
                    "lookupCount": res.lookup_count,
                })),
                Err(e) => Some(json!({
                    "type": "error",
                    "requestId": request_id,
                    "message": e,
                })),
            }
        }
        "set_word_status" => {
            let expression = msg.get("expression").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let reading = msg.get("reading").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let status = msg.get("status").and_then(|v| v.as_str()).unwrap_or("learning").to_string();
            let matched_text = msg
                .get("matched")
                .or_else(|| msg.get("matchedText"))
                .and_then(|v| v.as_str())
                .map(String::from);
            let sentence = msg.get("sentence").and_then(|v| v.as_str()).map(String::from);
            let position_sec = msg
                .get("posSec")
                .or_else(|| msg.get("positionSec"))
                .and_then(|v| v.as_f64());
            let anilist_id = msg
                .get("anilistId")
                .and_then(|v| v.as_i64())
                .or(if default_anilist_id > 0 { Some(default_anilist_id) } else { None });
            let ep_key = msg
                .get("epKey")
                .and_then(|v| v.as_str())
                .map(String::from)
                .or_else(|| {
                    if !default_ep_key.is_empty() {
                        Some(default_ep_key.to_string())
                    } else {
                        None
                    }
                });

            let input = SetWordStatusInput {
                expression,
                reading,
                status,
                matched_text,
                furigana: msg.get("furigana").and_then(|v| serde_json::from_value(v.clone()).ok()),
                glossaries: msg.get("glossaries").and_then(|v| serde_json::from_value(v.clone()).ok()),
                pitches: msg.get("pitches").and_then(|v| serde_json::from_value(v.clone()).ok()),
                frequencies: msg.get("frequencies").and_then(|v| serde_json::from_value(v.clone()).ok()),
                pos_tags: msg.get("posTags").and_then(|v| v.as_str()).map(String::from),
                anilist_id,
                ep_key,
                sentence,
                position_sec,
                sub_start_sec: msg.get("subStartSec").and_then(|v| v.as_f64()).filter(|&v| v >= 0.0),
                sub_end_sec: msg.get("subEndSec").and_then(|v| v.as_f64()).filter(|&v| v > 0.0),
                audio_track_idx: msg.get("audioTrackIdx").and_then(|v| v.as_i64()).filter(|&v| v > 0),
            };

            match set_word_status_conn(conn, input) {
                Ok(res) => {
                    let tracked = get_tracked_surface_forms_conn(conn).unwrap_or_default();
                    Some(json!({
                        "type": "word_status",
                        "requestId": request_id,
                        "id": res.id,
                        "expression": res.expression,
                        "reading": res.reading,
                        "status": res.status,
                        "lookupCount": res.lookup_count,
                        "trackedForms": tracked,
                    }))
                }
                Err(e) => Some(json!({
                    "type": "error",
                    "requestId": request_id,
                    "message": e,
                })),
            }
        }
        "get_tracked_forms" => {
            let tracked = get_tracked_surface_forms_conn(conn).unwrap_or_default();
            Some(json!({
                "type": "tracked_forms",
                "requestId": request_id,
                "trackedForms": tracked,
            }))
        }
        _ => None,
    }
}

async fn serve_rpc_stream<S>(
    stream: S,
    app: Option<AppHandle>,
    st: Arc<AppState>,
    session: u64,
    anilist_id: i64,
    ep_key: String,
    has_next_ep: Option<bool>,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let resolved_next = has_next_ep
        .unwrap_or_else(|| crate::player::has_next_episode_for(&st.db_read(), anilist_id, &ep_key));
    serve_rpc_stream_opts(stream, app, st, session, anilist_id, ep_key, resolved_next, false).await
}

async fn serve_rpc_stream_opts<S>(
    stream: S,
    app: Option<AppHandle>,
    st: Arc<AppState>,
    session: u64,
    anilist_id: i64,
    ep_key: String,
    has_next_ep: bool,
    activate_window: bool,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (rx, mut tx) = tokio::io::split(stream);
    let (push_tx, mut push_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    {
        let mut guard = st
            .active_rpc_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(push_tx);
    }

    // 1. Send initial `session_init` greeting with tracked surface forms & unified player settings
    let init_line = {
        let conn = st.db_read();
        let val = build_session_init_json_opts(&conn, anilist_id, &ep_key, has_next_ep, activate_window);
        format!("{}\n", serde_json::to_string(&val)?)
    };
    tx.write_all(init_line.as_bytes()).await?;
    tx.flush().await?;

    let mut lines = BufReader::new(rx).lines();
    loop {
        if st.play_session.load(Ordering::SeqCst) != session {
            break;
        }
        tokio::select! {
            push = push_rx.recv() => {
                match push {
                    Some(payload) => {
                        if tx.write_all(payload.as_bytes()).await.is_err() {
                            break;
                        }
                        let _ = tx.flush().await;
                    }
                    None => break,
                }
            }
            incoming = lines.next_line() => {
                let Ok(Some(line)) = incoming else {
                    break;
                };
                if st.play_session.load(Ordering::SeqCst) != session {
                    break;
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };

                // Always read the latest active episode if autoplay/next-ep rolled over in the same window
                let (cur_anilist_id, cur_ep_key) = st
                    .active_mpv_ipc
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .map(|(aid, ek, _)| (*aid, ek.clone()))
                    .unwrap_or_else(|| (anilist_id, ep_key.clone()));

                let event_name = msg.get("event").and_then(|v| v.as_str()).unwrap_or("");
                if event_name == "next_episode" {
                    st.next_episode_requested.store(true, Ordering::SeqCst);
                    let mut next_aid = cur_anilist_id;
                    let mut next_ek = cur_ep_key.clone();
                    for _ in 0..16 {
                        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                        if let Some((aid, ek, _)) = st
                            .active_mpv_ipc
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone()
                        {
                            if aid != cur_anilist_id || ek != cur_ep_key {
                                next_aid = aid;
                                next_ek = ek;
                                break;
                            }
                        }
                    }
                    let init_reply = {
                        let conn = st.db_read();
                        let still_has_next = crate::player::has_next_episode_for(&conn, next_aid, &next_ek);
                        build_session_init_json(&conn, next_aid, &next_ek, still_has_next)
                    };
                    let out = format!("{}\n", serde_json::to_string(&init_reply)?);
                    let _ = tx.write_all(out.as_bytes()).await;
                    let _ = tx.flush().await;
                    continue;
                }

                if event_name == "update_player_setting" {
                    let key = msg.get("key").and_then(|v| v.as_str()).unwrap_or("").trim();
                    let val = msg.get("value").and_then(|v| v.as_str()).unwrap_or("");
                    if key.starts_with("player_") && key.len() <= 48 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        let _ = crate::db::set_setting(&st.db(), &format!("pref.{key}"), val);
                        crate::backup::mark_dirty();
                        if let Some(ref app_h) = app {
                            let _ = app_h.emit("prefs-changed", ());
                        }
                    }
                    continue;
                }

                if event_name == "open_kyomi_settings" {
                    let tab = msg.get("tab").and_then(|v| v.as_str()).unwrap_or("player");
                    if let Some(ref app_h) = app {
                        if let Some(win) = app_h.get_webview_window("main") {
                            st.window_hidden_to_tray.store(false, Ordering::SeqCst);
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                        let _ = app_h.emit("open-settings", tab.to_string());
                    }
                    continue;
                }

                if event_name == "mine_to_anki" {
                    let request_id = msg.get("requestId").cloned().unwrap_or(Value::Null);
                    let expression = msg.get("expression").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let reading = msg.get("reading").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let matched_surface = msg
                        .get("matched")
                        .or_else(|| msg.get("matchedText"))
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    let sentence = msg.get("sentence").and_then(|v| v.as_str()).map(String::from);
                    let video_path = msg
                        .get("videoPath")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(String::from);
                    let pos_sec = msg
                        .get("posSec")
                        .or_else(|| msg.get("positionSec"))
                        .and_then(|v| v.as_f64());
                    let sub_start_sec = msg
                        .get("subStartSec")
                        .and_then(|v| v.as_f64())
                        .filter(|&v| v >= 0.0);
                    let sub_end_sec = msg
                        .get("subEndSec")
                        .and_then(|v| v.as_f64())
                        .filter(|&v| v > 0.0);
                    let audio_track_idx = msg
                        .get("audioTrackIdx")
                        .and_then(|v| v.as_i64())
                        .filter(|&v| v > 0);
                    let furigana = msg
                        .get("furigana")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    let glossaries = msg
                        .get("glossaries")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    let pitches = msg
                        .get("pitches")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    let frequencies = msg
                        .get("frequencies")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();

                    let req = crate::anki::MineCardRequest {
                        word_id: None,
                        session_id: Some(session as i64),
                        expression: expression.clone(),
                        reading: reading.clone(),
                        matched_surface,
                        furigana,
                        glossaries,
                        pitches,
                        frequencies,
                        sentence,
                        anilist_id: (cur_anilist_id > 0).then_some(cur_anilist_id),
                        ep_key: (!cur_ep_key.is_empty()).then_some(cur_ep_key.clone()),
                        show_title: None,
                        video_path,
                        position_sec: pos_sec,
                        sub_start_sec,
                        sub_end_sec,
                        audio_track_idx,
                        card_style_override: None,
                        is_test_card: false,
                    };

                    let st_bg = st.clone();
                    let app_bg = app.clone();
                    tokio::spawn(async move {
                        match crate::anki::mine_card_pipeline(&st_bg, req).await {
                            Ok(res) => {
                                let toast = if res.duplicate {
                                    format!("Kyomi · {expression} is already in Anki")
                                } else {
                                    format!("Kyomi · Added {expression} to Anki ✓")
                                };
                                st_bg.push_rpc_json(&json!({
                                    "type": "anki_mine_result",
                                    "ok": true,
                                    "requestId": request_id,
                                    "expression": expression,
                                    "reading": reading,
                                    "noteId": res.note_id,
                                    "duplicate": res.duplicate,
                                    "toast": toast,
                                }));
                                if let Some(ref app_h) = app_bg {
                                    let _ = app_h.emit("immersion-changed", ());
                                }
                            }
                            Err(e) => {
                                st_bg.push_rpc_json(&json!({
                                    "type": "anki_mine_result",
                                    "ok": false,
                                    "requestId": request_id,
                                    "expression": expression,
                                    "reading": reading,
                                    "error": e.to_string(),
                                    "toast": format!("Kyomi · Anki mining failed: {e}"),
                                }));
                            }
                        }
                    });
                    continue;
                }

                let reply = {
                    let conn = st.db();
                    handle_rpc_message(&conn, cur_anilist_id, &cur_ep_key, &msg)
                };

                if let Some(ref app_h) = app {
                    let _ = app_h.emit("immersion-changed", ());
                }

                if let Some(rep) = reply {
                    let out = format!("{}\n", serde_json::to_string(&rep)?);
                    if tx.write_all(out.as_bytes()).await.is_err() {
                        break;
                    }
                    let _ = tx.flush().await;
                }
            }
        }
    }

    {
        let mut guard = st
            .active_rpc_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
    Ok(())
}

pub fn spawn_rpc_server(
    app: Option<AppHandle>,
    st: Arc<AppState>,
    rpc_addr: String,
    session: u64,
    anilist_id: i64,
    ep_key: String,
    has_next_ep: Option<bool>,
) {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;
        let Ok(server) = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&rpc_addr)
        else {
            crate::klog!("[kyomi-rpc] failed to create named pipe {rpc_addr}");
            return;
        };
        tokio::spawn(async move {
            let connect_res = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                server.connect(),
            )
            .await;
            if let Ok(Ok(())) = connect_res {
                let _ = serve_rpc_stream(server, app, st, session, anilist_id, ep_key, has_next_ep).await;
            }
        });
    }

    #[cfg(unix)]
    {
        let _ = std::fs::remove_file(&rpc_addr);
        let Ok(listener) = tokio::net::UnixListener::bind(&rpc_addr) else {
            return;
        };
        let addr_cleanup = rpc_addr.clone();
        tokio::spawn(async move {
            let accept_res = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                listener.accept(),
            )
            .await;
            if let Ok(Ok((stream, _))) = accept_res {
                let _ = serve_rpc_stream(stream, app, st, session, anilist_id, ep_key, has_next_ep).await;
            }
            let _ = std::fs::remove_file(addr_cleanup);
        });
    }
}

/// Spawn an RPC pipe for a hidden standby `kyomi-player` worker that pre-syncs tracked words immediately
/// and activates into a live episode session the instant `(session, anilist_id, ep_key, has_next_ep)` arrives!
pub fn spawn_standby_rpc_server(
    app: Option<AppHandle>,
    st: Arc<AppState>,
    rpc_addr: String,
    activate_rx: tokio::sync::oneshot::Receiver<(u64, i64, String, bool)>,
) {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;
        let Ok(server) = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&rpc_addr)
        else {
            return;
        };
        tokio::spawn(async move {
            let connect_res = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                server.connect(),
            )
            .await;
            if let Ok(Ok(())) = connect_res {
                if let Ok((session, anilist_id, ep_key, has_next_ep)) = activate_rx.await {
                    let _ = serve_rpc_stream_opts(
                        server, app, st, session, anilist_id, ep_key, has_next_ep, true,
                    )
                    .await;
                }
            }
        });
    }

    #[cfg(unix)]
    {
        let _ = std::fs::remove_file(&rpc_addr);
        let Ok(listener) = tokio::net::UnixListener::bind(&rpc_addr) else {
            return;
        };
        let addr_cleanup = rpc_addr.clone();
        tokio::spawn(async move {
            let accept_res = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                listener.accept(),
            )
            .await;
            if let Ok(Ok((stream, _))) = accept_res {
                if let Ok((session, anilist_id, ep_key, has_next_ep)) = activate_rx.await {
                    let _ = serve_rpc_stream_opts(
                        stream, app, st, session, anilist_id, ep_key, has_next_ep, true,
                    )
                    .await;
                }
            }
            let _ = std::fs::remove_file(addr_cleanup);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[tokio::test]
    async fn named_pipe_rpc_roundtrip_increments_lookups_and_updates_word_status() {
        let temp_dir = std::env::temp_dir().join(format!("kyomi_rpc_test_{}", db::random_hex_token(6)));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let conn = db::open(&temp_dir.join("kyomi.db")).unwrap();
        conn.execute(
            "INSERT INTO media (anilist_id, title_english, fetched_at) VALUES (154587, 'Frieren', 1)",
            [],
        )
        .unwrap();

        let (watcher, _rx) = crate::watcher::WatcherHandle::new();
        let st = Arc::new(AppState::new(conn, temp_dir.clone(), watcher));
        st.play_session.store(1, Ordering::SeqCst);

        let tag = db::random_hex_token(8);
        let addr = rpc_address(&tag);
        spawn_rpc_server(None, st.clone(), addr.clone(), 1, 154587, "1".into(), Some(true));

        #[cfg(windows)]
        let stream = {
            let mut client = None;
            for _ in 0..20 {
                if let Ok(c) = tokio::net::windows::named_pipe::ClientOptions::new().open(&addr) {
                    client = Some(c);
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            client.expect("connect to named pipe")
        };

        #[cfg(unix)]
        let stream = tokio::net::UnixStream::connect(&addr).await.unwrap();

        let (rx, mut tx) = tokio::io::split(stream);
        let mut reader = BufReader::new(rx).lines();

        // 1. Read session_init
        let init_str = reader.next_line().await.unwrap().unwrap();
        let init_json: Value = serde_json::from_str(&init_str).unwrap();
        assert_eq!(init_json["type"], "session_init");
        assert_eq!(init_json["anilistId"], 154587);
        assert_eq!(init_json["hasNextEpisode"], true);
        assert!((init_json["playerSettings"]["watchedThreshold"].as_f64().unwrap() - 0.85).abs() < 1e-6);
        assert_eq!(init_json["playerSettings"]["ankiEnabled"], false);
        assert!(init_json["ankiMinedMap"].is_object());

        // 2. Send two hovered `word_lookup` events -> lookupCount goes 1 -> 2 and subtitle timing persists
        let lookup1 = json!({
            "event": "word_lookup",
            "requestId": 101,
            "expression": "魔法",
            "reading": "まほう",
            "matched": "魔法",
            "sentence": "新しい魔法を探す旅。",
            "posSec": 142.5,
            "subStartSec": 141.2,
            "subEndSec": 144.8,
            "audioTrackIdx": 2,
            "glossaries": ["magic", "sorcery"]
        });
        tx.write_all(format!("{lookup1}\n").as_bytes()).await.unwrap();
        tx.flush().await.unwrap();
        let rep1: Value = serde_json::from_str(&reader.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(rep1["status"], "learning");
        assert_eq!(rep1["lookupCount"], 1);
        let (s_start, s_end, s_aid): (Option<f64>, Option<f64>, Option<i64>) = st
            .db_read()
            .query_row(
                "SELECT sub_start_sec, sub_end_sec, audio_track_idx FROM immersion_contexts LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(s_start, Some(141.2));
        assert_eq!(s_end, Some(144.8));
        assert_eq!(s_aid, Some(2));

        let lookup2 = json!({
            "event": "word_lookup",
            "requestId": 102,
            "expression": "魔法",
            "reading": "まほう",
            "matched": "魔法使い",
            "sentence": "魔法使いフリーレン。",
            "posSec": 210.0,
            "glossaries": ["magic", "sorcery"]
        });
        tx.write_all(format!("{lookup2}\n").as_bytes()).await.unwrap();
        tx.flush().await.unwrap();
        let rep2: Value = serde_json::from_str(&reader.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(rep2["lookupCount"], 2);

        // Verify tracked surface forms include both 魔法 and 魔法使い
        let tracked = get_tracked_surface_forms_conn(&st.db_read()).unwrap();
        assert!(tracked.contains(&"魔法".to_string()));
        assert!(tracked.contains(&"魔法使い".to_string()));

        // 3. Click `Known` pill -> `set_word_status` marks word `known` and removes from tracked surface forms
        let set_known = json!({
            "event": "set_word_status",
            "requestId": 103,
            "expression": "魔法",
            "reading": "まほう",
            "status": "known"
        });
        tx.write_all(format!("{set_known}\n").as_bytes()).await.unwrap();
        tx.flush().await.unwrap();
        let rep3: Value = serde_json::from_str(&reader.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(rep3["status"], "known");
        assert_eq!(rep3["lookupCount"], 2);
        let tracked_after: Vec<String> = serde_json::from_value(rep3["trackedForms"].clone()).unwrap();
        assert!(!tracked_after.contains(&"魔法".to_string()));

        st.play_session.store(2, Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
