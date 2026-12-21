//! Tauri commands for subtitle matching, lossless MKV Alass sidecar retiming, and Jimaku downloads.

use crate::commands::{err, CmdResult, St};
use rusqlite::params;
use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn preview_subtitle_matches(
    st: St<'_>,
    anilist_id: i64,
    default_lang: Option<String>,
) -> CmdResult<crate::subtitles::SubtitleMatchPreview> {
    let lang = default_lang.unwrap_or_else(|| "ja".to_string());
    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || {
        crate::subtitles::preview_subtitle_matches(&st_arc.db_read(), anilist_id, None, &lang)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn apply_subtitle_matches(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    mode: String,
    items: Vec<crate::subtitles::SubtitleMatchItem>,
    auto_retime: bool,
) -> CmdResult<crate::subtitles::SubtitleApplyReport> {
    let st_arc = st.inner().clone();
    let res = tokio::task::spawn_blocking(move || {
        crate::subtitles::apply_subtitle_matches(&st_arc, anilist_id, &mode, items, auto_retime)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn retime_episode_subtitle(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    ep_key: String,
    subtitle_path: String,
) -> CmdResult<crate::subtitles::RetimeReport> {
    let video_path: String = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT path FROM local_files WHERE anilist_id = ?1 AND ep_key = ?2 ORDER BY id LIMIT 1",
            params![anilist_id, ep_key],
            |r| r.get(0),
        )
        .map_err(|_| "No local video file found for this episode to align against.".to_string())?
    };

    let sub_pb = std::path::PathBuf::from(&subtitle_path);
    if !sub_pb.is_file() {
        return Err("Subtitle file does not exist on disk.".into());
    }
    let ext = sub_pb
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt") {
        return Err("Unsupported subtitle extension.".into());
    }
    let stem = sub_pb
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("sub");
    let cc = crate::subtitles::detect_cc_tag(stem);
    let lang = crate::subtitles::detect_sub_language(stem).unwrap_or_else(|| "ja".into());
    let safe_ep: String = ep_key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();

    let orig_dir = crate::subtitles::sub_originals_dir(&st.data_dir, anilist_id);
    let _ = std::fs::create_dir_all(&orig_dir);
    let orig_backup = orig_dir.join(format!("ep{safe_ep}.orig.{ext}"));

    // Preserve untouched original in `<AppData>/sub_originals/<anilist_id>/` before writing sidecar
    if !orig_backup.is_file() {
        let _ = std::fs::copy(&sub_pb, &orig_backup);
    }
    let source_for_align = if orig_backup.is_file() {
        orig_backup.clone()
    } else {
        sub_pb.clone()
    };

    let vid_pb = std::path::PathBuf::from(&video_path);
    let out_pb = crate::subtitles::build_target_sub_path(&vid_pb, &lang, cc, &ext);
    let out_clone = out_pb.clone();

    let mut report = tokio::task::spawn_blocking(move || {
        crate::subtitles::retime_subtitle_file(&source_for_align, &vid_pb, &out_clone)
    })
    .await
    .map_err(err)?
    .map_err(err)?;

    {
        let conn = st.db();
        if subtitle_path != report.output_path {
            let _ = conn.execute(
                "DELETE FROM linked_subtitles WHERE anilist_id = ?1 AND ep_key = ?2 AND path = ?3",
                params![anilist_id, ep_key, subtitle_path],
            );
        }
        let _ = crate::subtitles::upsert_linked_subtitle(
            &conn,
            anilist_id,
            &ep_key,
            &report.output_path,
            &lang,
            cc,
            "retimed",
            true,
            Some(report.offset_ms),
        );
    }

    report.loaded_into_mpv =
        crate::player::try_hotload_subtitle_in_mpv(&st, anilist_id, &ep_key, &report.output_path)
            .await;
    let _ = app.emit("library-changed", ());
    Ok(report)
}

#[tauri::command]
pub async fn remove_linked_subtitle(app: AppHandle, st: St<'_>, id: i64) -> CmdResult<()> {
    crate::subtitles::remove_linked_subtitle(&st.db(), id).map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn jimaku_search(
    st: St<'_>,
    anilist_id: i64,
    episode: Option<i64>,
    force_refresh: Option<bool>,
) -> CmdResult<crate::subtitles::JimakuSearchResponse> {
    crate::subtitles::jimaku_search_files_opts(
        &st,
        anilist_id,
        episode,
        force_refresh.unwrap_or(false),
    )
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn jimaku_download(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    ep_key: String,
    file_name: String,
    file_url: String,
    auto_retime: bool,
    strip_bilingual: Option<bool>,
) -> CmdResult<crate::subtitles::JimakuDownloadResult> {
    let res = crate::subtitles::jimaku_download_and_process_opts(
        &st,
        anilist_id,
        &ep_key,
        &file_name,
        &file_url,
        auto_retime,
        strip_bilingual.unwrap_or(true),
    )
    .await;
    // Pack entries commit independently, even if a later entry fails.
    let _ = app.emit("library-changed", ());
    res.map_err(err)
}

#[tauri::command]
pub async fn inspect_local_subtitle_folder(
    path: String,
) -> CmdResult<crate::subtitles::LocalSubtitleFolderStats> {
    let pb = std::path::PathBuf::from(path);
    tokio::task::spawn_blocking(move || crate::subtitles::inspect_local_subtitle_folder(&pb))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn sync_library_subtitles(app: AppHandle, st: St<'_>) -> CmdResult<usize> {
    let (has_key, has_local) = {
        let conn = st.db_read();
        (
            crate::subtitles::get_jimaku_api_key(&conn).is_some(),
            !crate::subtitles::get_local_subtitle_folders(&conn).is_empty(),
        )
    };
    if !has_key && !has_local {
        return Err(
            "Add a Local Subtitle Folder or save your Jimaku.cc API key first.".into(),
        );
    }
    if has_key {
        let _ = st.db().execute("DELETE FROM jimaku_cache", []);
    }
    let synced = crate::subtitles::backfill_missing_library_subtitles(&app, st.inner(), true).await;
    Ok(synced)
}
