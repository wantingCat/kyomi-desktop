//! Tauri command layer for AnkiConnect mining, `ffmpeg` auto-installer, and Post-Session Recap.

use crate::anki::{
    self, AnkiClient, AnkiMinedCardItem, AnkiStatus, CreateTemplateResult, FfmpegInfo,
    MineCardRequest, MineCardResult, UpdateMinedCardInput,
};
use crate::commands::{err, CmdResult, St};
use std::collections::HashMap;
use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn anki_status(st: St<'_>) -> CmdResult<AnkiStatus> {
    Ok(anki::get_status(&st).await)
}

#[tauri::command]
pub async fn anki_install_ffmpeg(app: AppHandle, st: St<'_>) -> CmdResult<FfmpegInfo> {
    anki::install_ffmpeg(&app, &st.data_dir).await.map_err(err)
}

#[tauri::command]
pub async fn anki_create_kyomi_template(
    app: AppHandle,
    st: St<'_>,
    card_style: Option<String>,
) -> CmdResult<CreateTemplateResult> {
    let res = anki::create_kyomi_template(&st, card_style.as_deref())
        .await
        .map_err(err)?;
    let _ = app.emit("prefs-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn anki_get_model_fields(
    st: St<'_>,
    model_name: String,
) -> CmdResult<(Vec<String>, HashMap<String, String>)> {
    let cfg = anki::load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg).map_err(err)?;
    let fields = client.model_field_names(&model_name).await.map_err(err)?;
    let guessed = anki::guess_field_map(&fields);
    Ok((fields, guessed))
}

#[tauri::command]
pub async fn anki_mine_word(
    app: AppHandle,
    st: St<'_>,
    req: MineCardRequest,
) -> CmdResult<MineCardResult> {
    let res = anki::mine_card_pipeline(&st, req).await.map_err(err)?;
    let _ = app.emit("immersion-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn anki_get_session_recap(
    st: St<'_>,
    session_id: i64,
) -> CmdResult<Vec<AnkiMinedCardItem>> {
    anki::list_session_recap_cards(&st.db_read(), session_id).map_err(err)
}

#[tauri::command]
pub async fn anki_get_recent_mined(
    st: St<'_>,
    limit: Option<i64>,
) -> CmdResult<Vec<AnkiMinedCardItem>> {
    anki::list_recent_mined_cards(&st.db_read(), limit.unwrap_or(25)).map_err(err)
}

#[tauri::command]
pub async fn anki_get_media_data_url(st: St<'_>, filename: String) -> CmdResult<Option<String>> {
    anki::get_media_data_url(&st, &filename).await.map_err(err)
}

#[tauri::command]
pub async fn anki_update_mined_card(
    app: AppHandle,
    st: St<'_>,
    input: UpdateMinedCardInput,
) -> CmdResult<AnkiMinedCardItem> {
    let updated = anki::update_mined_card(&st, input).await.map_err(err)?;
    let _ = app.emit("immersion-changed", ());
    Ok(updated)
}

#[tauri::command]
pub async fn anki_delete_mined_card(app: AppHandle, st: St<'_>, card_id: i64) -> CmdResult<()> {
    anki::delete_mined_card(&st, card_id).await.map_err(err)?;
    let _ = app.emit("immersion-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn anki_mark_recap_reviewed(st: St<'_>, session_id: i64) -> CmdResult<()> {
    st.db()
        .execute(
            "UPDATE anki_mined_cards SET reviewed = 1 WHERE session_id = ?1",
            [session_id],
        )
        .map_err(err)?;
    Ok(())
}

#[tauri::command]
pub async fn anki_open_in_browser(st: St<'_>, query: String) -> CmdResult<()> {
    let cfg = anki::load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg).map_err(err)?;
    client.gui_browse(&query).await.map_err(err)
}
