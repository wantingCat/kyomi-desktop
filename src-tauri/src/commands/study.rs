//! Study Hub commands: Japanese pronunciation audio cache, 3-button Zero-Config SRS reviews,
//! and Kana Practice / Kotoba Rush highscore leaderboards.

use crate::commands::{err, CmdResult, St};

#[tauri::command]
pub async fn get_japanese_audio(
    st: St<'_>,
    text: String,
    reading: Option<String>,
) -> CmdResult<crate::audio::AudioResult> {
    crate::audio::fetch_or_cache_japanese_audio(
        &st.data_dir,
        &st.providers.http,
        &text,
        reading.as_deref(),
    )
    .await
    .map_err(err)
}
