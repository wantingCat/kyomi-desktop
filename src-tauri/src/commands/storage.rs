//! Tauri commands for Kyomi Desktop Storage Management (`容量`).

use crate::commands::{err, CmdResult, St};
use crate::storage::{
    self, ArtworkCacheClearReport, DeletePreview, DeleteReport, DeleteScope, ShowStorageDetail,
    StorageOverview,
};
use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn get_storage_overview(st: St<'_>) -> CmdResult<StorageOverview> {
    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || {
        let conn = st_arc.db_read();
        storage::get_storage_overview(&conn, &st_arc.data_dir).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn get_show_storage(st: St<'_>, anilist_id: i64) -> CmdResult<ShowStorageDetail> {
    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || {
        let conn = st_arc.db_read();
        storage::get_show_storage(&conn, anilist_id).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn preview_storage_delete(st: St<'_>, scope: DeleteScope) -> CmdResult<DeletePreview> {
    storage::preview_delete(&st, scope).await.map_err(err)
}

#[tauri::command]
pub async fn execute_storage_delete(
    app: AppHandle,
    st: St<'_>,
    scope: DeleteScope,
    handle_qbit: bool,
) -> CmdResult<DeleteReport> {
    let st_arc = st.inner().clone();
    storage::execute_delete(&app, &st_arc, scope, handle_qbit, None)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn set_media_protected(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    protected: bool,
) -> CmdResult<()> {
    storage::set_media_protected(&st.db(), anilist_id, protected).map_err(err)?;
    crate::backup::mark_dirty();
    let _ = app.emit("library-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn cancel_pending_auto_delete(
    app: AppHandle,
    st: St<'_>,
    file_id: Option<i64>,
) -> CmdResult<usize> {
    let removed = storage::cancel_pending_auto_delete(&st.db(), file_id).map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(removed)
}

#[tauri::command]
pub async fn clear_artwork_cache(
    app: AppHandle,
    st: St<'_>,
) -> CmdResult<ArtworkCacheClearReport> {
    let st_arc = st.inner().clone();
    storage::clear_artwork_cache(&app, &st_arc)
        .await
        .map_err(err)
}
