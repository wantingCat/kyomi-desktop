//! AnkiConnect v6 client, 1-click Animecards template builder, `ffmpeg` auto-detector &
//! streaming installer, scene screenshot/dialogue audio extractor, and full mining pipeline.
//!
//! Zero temp media files are left on disk: extracted scene screenshots & dialogue MP3 clips
//! are uploaded directly into Anki's media collection via `storeMediaFile` and immediately
//! removed by a `TempFileGuard` drop guard. Post-session recap previews fetch media on-demand
//! from local AnkiConnect (`retrieveMediaFile`, <2ms loopback).

use crate::db::{self, now};
use crate::dictionary::{FuriganaSegment, PitchAccent};
use crate::service::AppState;
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::DeflateDecoder;
use futures_util::StreamExt;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

mod config;
pub use config::*;
mod templates;
pub use templates::*;
mod client;
pub use client::*;
mod ffmpeg;
pub use ffmpeg::*;
mod mining;
pub use mining::*;
mod recap;
pub use recap::*;
#[cfg(test)]
mod tests;

pub const KYOMI_DEFAULT_DECK: &str = "Kyomi Mining";
pub const KYOMI_DEFAULT_MODEL: &str = "Kyomi Anime Card";

pub const KYOMI_MODEL_FIELDS: &[&str] = &[
    "Expression",
    "Reading",
    "Furigana",
    "Meaning",
    "Sentence",
    "SentenceAudio",
    "WordAudio",
    "Screenshot",
    "PitchAccent",
    "PitchType",
    "Frequency",
    "Source",
    "SentenceCard",
];

const FFMPEG_PRIMARY_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const FFMPEG_FALLBACK_URL: &str =
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";

// ---------------------------------------------------------------------------
// Public Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiConfig {
    pub enabled: bool,
    pub url: String,
    pub api_key: String,
    pub deck: String,
    pub model: String,
    pub card_style: String, // "vocab" | "sentence"
    pub field_map: HashMap<String, String>,
    pub tags: String,
    pub allow_duplicates: bool,
    pub include_screenshot: bool,
    pub include_sentence_audio: bool,
    pub include_word_audio: bool,
    pub audio_pad_ms: i64,
    pub screenshot_width: i64,
    pub ffmpeg_path: String,
    pub recap_after_session: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegInfo {
    pub path: Option<String>,
    pub source: String, // "custom" | "managed" | "system" | "missing"
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegProgressPayload {
    pub percent: f64,
    pub downloaded_mb: f64,
    pub total_mb: f64,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiStatus {
    pub connected: bool,
    pub version: Option<i64>,
    pub error: Option<String>,
    pub decks: Vec<String>,
    pub models: Vec<String>,
    pub model_fields: Vec<String>,
    pub has_kyomi_model: bool,
    pub ffmpeg: FfmpegInfo,
    pub config: AnkiConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MineCardRequest {
    pub word_id: Option<i64>,
    pub session_id: Option<i64>,
    pub expression: String,
    pub reading: String,
    #[serde(default)]
    pub matched_surface: Option<String>,
    #[serde(default)]
    pub furigana: Vec<FuriganaSegment>,
    #[serde(default)]
    pub glossaries: Vec<String>,
    #[serde(default)]
    pub pitches: Vec<PitchAccent>,
    #[serde(default)]
    pub frequencies: Vec<String>,
    #[serde(default)]
    pub sentence: Option<String>,
    #[serde(default)]
    pub anilist_id: Option<i64>,
    #[serde(default)]
    pub ep_key: Option<String>,
    #[serde(default)]
    pub show_title: Option<String>,
    #[serde(default)]
    pub video_path: Option<String>,
    #[serde(default)]
    pub position_sec: Option<f64>,
    #[serde(default)]
    pub sub_start_sec: Option<f64>,
    #[serde(default)]
    pub sub_end_sec: Option<f64>,
    #[serde(default)]
    pub audio_track_idx: Option<i64>,
    #[serde(default)]
    pub card_style_override: Option<String>,
    #[serde(default)]
    pub is_test_card: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MineCardResult {
    pub note_id: i64,
    pub card_id: i64,
    pub duplicate: bool,
    pub card_style: String,
    pub deck_name: String,
    pub model_name: String,
    pub has_screenshot: bool,
    pub has_sentence_audio: bool,
    pub has_word_audio: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiMinedCardItem {
    pub id: i64,
    pub session_id: i64,
    pub word_id: Option<i64>,
    pub anki_note_id: i64,
    pub deck_name: String,
    pub model_name: String,
    pub card_style: String,
    pub expression: String,
    pub reading: String,
    pub sentence: String,
    pub meaning: String,
    pub anilist_id: Option<i64>,
    pub ep_key: Option<String>,
    pub show_title: String,
    pub screenshot_file: Option<String>,
    pub sentence_audio_file: Option<String>,
    pub word_audio_file: Option<String>,
    pub reviewed: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMinedCardInput {
    pub card_id: i64,
    pub expression: String,
    pub reading: String,
    pub sentence: String,
    pub meaning: String,
    pub card_style: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTemplateResult {
    pub deck: String,
    pub model: String,
    pub created_model: bool,
    pub field_map: HashMap<String, String>,
}

// ---------------------------------------------------------------------------
// Zero-dependency RFC 4648 Base64 Encoder
// ---------------------------------------------------------------------------

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Temp File RAII Cleanup Guard
// ---------------------------------------------------------------------------

struct TempFileGuard(PathBuf);

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Full Status & Template Setup Helpers
// ---------------------------------------------------------------------------

pub async fn get_status(st: &AppState) -> AnkiStatus {
    let cfg = load_config(&st.db_read());
    let ffmpeg = detect_ffmpeg(&st.data_dir, &cfg.ffmpeg_path);
    let Ok(client) = AnkiClient::from_config(&cfg) else {
        return AnkiStatus {
            connected: false,
            version: None,
            error: Some("Invalid AnkiConnect URL".into()),
            decks: Vec::new(),
            models: Vec::new(),
            model_fields: Vec::new(),
            has_kyomi_model: false,
            ffmpeg,
            config: cfg,
        };
    };

    match client.version().await {
        Ok(ver) => {
            let decks = client.deck_names().await.unwrap_or_default();
            let models = client.model_names().await.unwrap_or_default();
            let has_kyomi_model = models.iter().any(|m| m == KYOMI_DEFAULT_MODEL);
            let model_fields = if models.iter().any(|m| m == &cfg.model) {
                client.model_field_names(&cfg.model).await.unwrap_or_default()
            } else {
                Vec::new()
            };
            AnkiStatus {
                connected: true,
                version: Some(ver),
                error: None,
                decks,
                models,
                model_fields,
                has_kyomi_model,
                ffmpeg,
                config: cfg,
            }
        }
        Err(e) => AnkiStatus {
            connected: false,
            version: None,
            error: Some(e.to_string()),
            decks: Vec::new(),
            models: Vec::new(),
            model_fields: Vec::new(),
            has_kyomi_model: false,
            ffmpeg,
            config: cfg,
        },
    }
}

pub async fn create_kyomi_template(st: &AppState, card_style: Option<&str>) -> Result<CreateTemplateResult> {
    let cfg = load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg)?;
    let _ = client.version().await?;

    let _ = client.create_deck(KYOMI_DEFAULT_DECK).await?;
    let models = client.model_names().await?;
    let created_model = if models.iter().any(|m| m == KYOMI_DEFAULT_MODEL) {
        let _ = client.refresh_kyomi_model_styling().await;
        false
    } else {
        client.create_kyomi_model().await?;
        true
    };

    let field_map = default_kyomi_field_map();
    let field_map_json = serde_json::to_string(&field_map)?;

    {
        let conn = st.db();
        db::set_setting(&conn, "pref.anki_enabled", "1")?;
        db::set_setting(&conn, "pref.anki_deck", KYOMI_DEFAULT_DECK)?;
        db::set_setting(&conn, "pref.anki_model", KYOMI_DEFAULT_MODEL)?;
        db::set_setting(&conn, "pref.anki_field_map", &field_map_json)?;
        if let Some(style) = card_style {
            let norm = if style == "sentence" { "sentence" } else { "vocab" };
            db::set_setting(&conn, "pref.anki_card_style", norm)?;
        }
    }
    crate::backup::mark_dirty();
    crate::player_bridge::push_player_settings_live(st);

    Ok(CreateTemplateResult {
        deck: KYOMI_DEFAULT_DECK.into(),
        model: KYOMI_DEFAULT_MODEL.into(),
        created_model,
        field_map,
    })
}
