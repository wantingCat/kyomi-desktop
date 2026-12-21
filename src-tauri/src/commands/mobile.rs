//! Tauri commands for 1-click "Send to Kyomi Mobile" (iOS & Android, `mobile_sync.rs`).

use crate::commands::{err, CmdResult, St};
use crate::mobile_sync::{
    self, MobileEpisodeTransferItem, MobileStatus, MobileSyncStateReport, MobileTransferReport,
};
use tauri::AppHandle;

#[tauri::command]
pub async fn mobile_discover(
    st: St<'_>,
    manual_hint: Option<String>,
) -> CmdResult<Option<MobileStatus>> {
    mobile_sync::discover_mobile(&st, manual_hint)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn mobile_discover_all(
    st: St<'_>,
    manual_hint: Option<String>,
    on_devices: tauri::ipc::Channel<Vec<MobileStatus>>,
) -> CmdResult<Vec<MobileStatus>> {
    mobile_sync::discover_mobile_devices(&st, manual_hint, &|devices| {
        let _ = on_devices.send(devices.to_vec());
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn mobile_status(
    st: St<'_>,
    override_url: Option<String>,
) -> CmdResult<Option<MobileStatus>> {
    Ok(mobile_sync::check_mobile_status(&st, override_url).await)
}

#[tauri::command]
pub async fn mobile_transfer_episodes(
    app: AppHandle,
    st: St<'_>,
    base_url: String,
    anilist_id: Option<i64>,
    series_title: String,
    items: Vec<MobileEpisodeTransferItem>,
    skip_existing: Option<bool>,
) -> CmdResult<MobileTransferReport> {
    mobile_sync::transfer_episodes(
        &app,
        st.inner(),
        &base_url,
        anilist_id,
        &series_title,
        items,
        skip_existing.unwrap_or(true),
    )
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn mobile_transfer_dictionaries(
    app: AppHandle,
    st: St<'_>,
    base_url: String,
) -> CmdResult<usize> {
    mobile_sync::transfer_dictionaries(&app, &st, &base_url)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn mobile_sync_state(
    app: AppHandle,
    st: St<'_>,
    base_url: String,
) -> CmdResult<MobileSyncStateReport> {
    mobile_sync::sync_mobile_state(&app, st.inner(), &base_url)
        .await
        .map_err(err)
}

#[tauri::command]
pub fn mobile_cancel_transfer(st: St<'_>) -> CmdResult<()> {
    mobile_sync::cancel_mobile_transfer(&st);
    Ok(())
}
