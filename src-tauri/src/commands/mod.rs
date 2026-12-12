//! Modular Tauri command layer for Kyomi Desktop (`興味`).

pub mod anki;
pub mod catalog;
pub mod downloader;
pub mod immersion;
pub mod library;
pub mod mobile;
pub mod settings;
pub mod storage;
pub mod study;
pub mod subtitles;

use crate::service::AppState;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

pub(crate) type St<'a> = State<'a, Arc<AppState>>;
pub(crate) type CmdResult<T> = Result<T, String>;

pub(crate) fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub(crate) fn json_list(s: Option<String>) -> Vec<String> {
    s.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn allow_artwork_file_in_asset_scope(app: &AppHandle, path: &std::path::Path) {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return;
    };
    if matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" | "bmp"
    ) {
        let _ = app.asset_protocol_scope().allow_file(path);
    }
}

pub(crate) fn allow_all_library_folders_in_scope(
    app: &AppHandle,
    conn: &rusqlite::Connection,
) {
    if let Ok(mut stmt) = conn.prepare(
        "SELECT cover_path, banner_path, logo_path FROM media
         WHERE cover_path IS NOT NULL OR banner_path IS NOT NULL OR logo_path IS NOT NULL",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        }) {
            for (cp, bp, lp) in rows.flatten() {
                for candidate in [cp, bp, lp].into_iter().flatten() {
                    let trimmed = candidate.trim();
                    if !trimmed.is_empty()
                        && !trimmed.starts_with("http://")
                        && !trimmed.starts_with("https://")
                    {
                        allow_artwork_file_in_asset_scope(app, std::path::Path::new(trimmed));
                    }
                }
            }
        }
    }
}
