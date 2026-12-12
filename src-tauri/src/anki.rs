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
// Config Loading & Field Map Guessing
// ---------------------------------------------------------------------------

pub fn load_config(conn: &Connection) -> AnkiConfig {
    let get = |k: &str, def: &str| -> String {
        db::get_setting(conn, &format!("pref.{k}"))
            .ok()
            .flatten()
            .unwrap_or_else(|| def.to_string())
    };
    let get_bool = |k: &str, def: bool| -> bool {
        let s = get(k, if def { "1" } else { "0" });
        s != "0" && !s.eq_ignore_ascii_case("false")
    };
    let get_i64 = |k: &str, def: i64| -> i64 { get(k, &def.to_string()).parse().unwrap_or(def) };

    let raw_map = get("anki_field_map", "{}");
    let field_map: HashMap<String, String> = serde_json::from_str(&raw_map).unwrap_or_default();
    let card_style_raw = get("anki_card_style", "vocab");
    let card_style = if card_style_raw == "sentence" {
        "sentence".to_string()
    } else {
        "vocab".to_string()
    };

    AnkiConfig {
        enabled: get_bool("anki_enabled", false),
        url: get("anki_url", "http://127.0.0.1:8765").trim().to_string(),
        api_key: get("anki_api_key", "").trim().to_string(),
        deck: get("anki_deck", KYOMI_DEFAULT_DECK),
        model: get("anki_model", KYOMI_DEFAULT_MODEL),
        card_style,
        field_map,
        tags: get("anki_tags", "kyomi anime"),
        allow_duplicates: get_bool("anki_allow_duplicates", false),
        include_screenshot: get_bool("anki_include_screenshot", true),
        include_sentence_audio: get_bool("anki_include_sentence_audio", true),
        include_word_audio: get_bool("anki_include_word_audio", true),
        audio_pad_ms: get_i64("anki_audio_pad_ms", 200).clamp(0, 1000),
        screenshot_width: get_i64("anki_screenshot_width", 1280).clamp(480, 1920),
        ffmpeg_path: get("anki_ffmpeg_path", "").trim().to_string(),
        recap_after_session: get_bool("anki_recap_after_session", true),
    }
}

pub fn default_kyomi_field_map() -> HashMap<String, String> {
    let mut m = HashMap::new();
    m.insert("expression".into(), "Expression".into());
    m.insert("reading".into(), "Reading".into());
    m.insert("furigana".into(), "Furigana".into());
    m.insert("meaning".into(), "Meaning".into());
    m.insert("sentence".into(), "Sentence".into());
    m.insert("sentenceAudio".into(), "SentenceAudio".into());
    m.insert("wordAudio".into(), "WordAudio".into());
    m.insert("screenshot".into(), "Screenshot".into());
    m.insert("pitchAccent".into(), "PitchAccent".into());
    m.insert("pitchType".into(), "PitchType".into());
    m.insert("frequency".into(), "Frequency".into());
    m.insert("source".into(), "Source".into());
    m.insert("sentenceCard".into(), "SentenceCard".into());
    m
}

/// Auto-guess sensible field mappings for Kyomi Anime Card and popular Japanese mining
/// note types (Lapis, Kaishi 1.5k, JP Mining Note, Senren, Animecards, Yomitan defaults).
pub fn guess_field_map(model_fields: &[String]) -> HashMap<String, String> {
    let find_first = |candidates: &[&str]| -> Option<String> {
        for cand in candidates {
            if let Some(f) = model_fields.iter().find(|f| f.eq_ignore_ascii_case(cand)) {
                return Some(f.clone());
            }
        }
        for cand in candidates {
            let low = cand.to_ascii_lowercase();
            if let Some(f) = model_fields
                .iter()
                .find(|f| f.to_ascii_lowercase().contains(&low))
            {
                return Some(f.clone());
            }
        }
        None
    };

    let rules: &[(&str, &[&str])] = &[
        ("expression", &["Expression", "Word", "TargetWord", "Vocab", "Term", "Front", "Kanji"]),
        ("reading", &["Reading", "WordReading", "ExpressionReading", "Kana", "Hiragana"]),
        ("furigana", &["Furigana", "WordFurigana", "ExpressionFurigana", "WordWithReading"]),
        (
            "meaning",
            &[
                "Meaning",
                "Glossary",
                "MainDefinition",
                "Definition",
                "Definitions",
                "SelectionText",
                "English",
                "Back",
            ],
        ),
        ("sentence", &["Sentence", "ExampleSentence", "Context"]),
        ("sentenceAudio", &["SentenceAudio", "AudioSentence", "ContextAudio"]),
        ("wordAudio", &["WordAudio", "ExpressionAudio", "VocabAudio", "Audio"]),
        ("screenshot", &["Screenshot", "Picture", "Image", "Snapshot"]),
        ("pitchAccent", &["PitchAccent", "PitchPosition", "PitchGraph", "Pitch", "Accent"]),
        ("pitchType", &["PitchType", "PitchCategories", "PitchCategory"]),
        ("frequency", &["Frequency", "Frequencies", "FreqSort", "Freq"]),
        ("source", &["Source", "MiscInfo", "Anime", "Notes"]),
        ("sentenceCard", &["SentenceCard", "IsSentenceCard"]),
    ];

    let mut map = HashMap::new();
    let mut used = std::collections::HashSet::new();
    for (logical, candidates) in rules {
        if let Some(field) = find_first(candidates) {
            if used.insert(field.clone()) {
                map.insert((*logical).to_string(), field);
            }
        }
    }
    map
}

// ---------------------------------------------------------------------------
// Gold-Standard Animecards (TheMoeWay) Card Templates & Tokyo Night Styling
// ---------------------------------------------------------------------------

pub fn kyomi_card_front_html() -> &'static str {
    r#"<div class="ac-card ac-front">
  {{#SentenceCard}}
    {{#Sentence}}
      <div class="ac-mode-tag">SENTENCE</div>
      <div class="ac-sentence ac-front-sentence">{{Sentence}}</div>
    {{/Sentence}}
    {{^Sentence}}
      <div class="ac-mode-tag">VOCAB</div>
      <div class="ac-expression">{{Expression}}</div>
    {{/Sentence}}
  {{/SentenceCard}}
  {{^SentenceCard}}
    <div class="ac-expression">{{Expression}}</div>
    {{#Sentence}}
      <details class="ac-hint">
        <summary>Show context sentence</summary>
        <div class="ac-sentence ac-hint-sentence">{{Sentence}}</div>
      </details>
    {{/Sentence}}
  {{/SentenceCard}}
</div>"#
}

pub fn kyomi_card_back_html() -> &'static str {
    r#"<div class="ac-card ac-back">
  <div class="ac-top">
    <div class="ac-headword">
      {{#Furigana}}<div class="ac-furigana">{{Furigana}}</div>{{/Furigana}}
      {{^Furigana}}
        <div class="ac-furigana">{{Expression}}</div>
        {{#Reading}}<div class="ac-reading">{{Reading}}</div>{{/Reading}}
      {{/Furigana}}
      {{#PitchAccent}}
        <div class="ac-pitch ac-pitch-{{PitchType}}">{{PitchAccent}}</div>
      {{/PitchAccent}}
    </div>
    <div class="ac-audio-bar">
      {{#WordAudio}}<span class="ac-audio-pill" title="Word Audio">{{WordAudio}}</span>{{/WordAudio}}
      {{#SentenceAudio}}<span class="ac-audio-pill" title="Dialogue Clip">{{SentenceAudio}}</span>{{/SentenceAudio}}
    </div>
  </div>

  {{#Sentence}}
    <div class="ac-sentence ac-back-sentence">{{Sentence}}</div>
  {{/Sentence}}

  {{#Screenshot}}
    <div class="ac-shot" onclick="this.classList.toggle('zoomed')" title="Click to zoom">{{Screenshot}}</div>
  {{/Screenshot}}

  {{#Meaning}}
    <div class="ac-meaning">{{Meaning}}</div>
  {{/Meaning}}

  <div class="ac-footer">
    {{#Source}}<span class="ac-source">{{Source}}</span>{{/Source}}
    {{#Frequency}}<span class="ac-freq">{{Frequency}}</span>{{/Frequency}}
  </div>
</div>"#
}

pub fn kyomi_card_css() -> &'static str {
    r#".card {
  font-family: "Noto Sans JP", "Hiragino Kaku Gothic ProN", "Yu Gothic UI", "Meiryo", system-ui, sans-serif;
  font-size: 18px;
  line-height: 1.55;
  color: #edf0f7;
  background: #0b0d14;
  margin: 0;
  padding: 18px 14px;
  text-align: center;
}
.ac-card {
  max-width: 680px;
  margin: 0 auto;
  background: #121626;
  border: 1px solid rgba(148, 163, 184, 0.16);
  border-radius: 18px;
  padding: 24px 26px;
  box-shadow: 0 12px 36px rgba(0, 0, 0, 0.42);
}
.ac-front {
  min-height: 180px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 14px;
}
.ac-mode-tag {
  font-size: 10px;
  font-weight: 800;
  letter-spacing: 0.16em;
  color: #a78bfa;
  opacity: 0.85;
}
.ac-expression {
  font-size: clamp(38px, 7vw, 56px);
  font-weight: 700;
  color: #ffffff;
  letter-spacing: 0.03em;
  line-height: 1.2;
}
.ac-hint {
  margin-top: 4px;
  max-width: 100%;
}
.ac-hint summary {
  font-size: 12px;
  color: #94a3b8;
  cursor: pointer;
  list-style: none;
  padding: 4px 12px;
  border-radius: 99px;
  border: 1px solid rgba(148, 163, 184, 0.22);
  display: inline-block;
}
.ac-hint summary::-webkit-details-marker { display: none; }
.ac-hint-sentence { margin-top: 12px; }
.ac-top {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding-bottom: 14px;
  border-bottom: 1px solid rgba(148, 163, 184, 0.14);
  text-align: left;
}
.ac-headword { display: flex; flex-direction: column; gap: 6px; }
.ac-furigana {
  font-size: clamp(30px, 5.5vw, 42px);
  font-weight: 700;
  color: #ffffff;
  line-height: 1.35;
}
.ac-furigana ruby rt {
  font-size: 0.44em;
  color: #c4b5fd;
  font-weight: 600;
}
.ac-reading { font-size: 16px; color: #c4b5fd; }
.ac-pitch {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 700;
  padding: 3px 10px;
  border-radius: 99px;
  width: fit-content;
  background: rgba(148, 163, 184, 0.12);
  color: #e2e8f0;
}
.ac-pitch-heiban { background: rgba(56, 189, 248, 0.16); color: #7dd3fc; }
.ac-pitch-atamadaka { background: rgba(248, 113, 113, 0.16); color: #fca5a5; }
.ac-pitch-nakadaka { background: rgba(251, 146, 60, 0.16); color: #fdba74; }
.ac-pitch-odaka { background: rgba(52, 211, 153, 0.16); color: #6ee7b7; }
.ac-pitch-kifuku { background: rgba(192, 132, 252, 0.18); color: #d8b4fe; }
.ac-mora-hi { border-top: 2px solid currentColor; padding-top: 1px; }
.ac-mora-drop { border-top: 2px solid currentColor; border-right: 2px solid currentColor; padding-top: 1px; padding-right: 2px; margin-right: 1px; }
.ac-audio-bar {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}
.ac-sentence {
  font-size: clamp(20px, 3.2vw, 25px);
  line-height: 1.6;
  color: #e2e8f0;
}
.ac-back-sentence {
  margin: 16px 0 14px;
  padding: 12px 16px;
  border-radius: 12px;
  background: rgba(15, 23, 42, 0.65);
  border-left: 3px solid #a855f7;
  text-align: left;
}
.kyomi-target {
  color: #f472b6;
  font-weight: 800;
  text-shadow: 0 0 12px rgba(244, 114, 182, 0.35);
}
.ac-shot {
  margin: 14px 0;
  cursor: zoom-in;
}
.ac-shot img {
  width: 100%;
  max-height: 290px;
  object-fit: cover;
  border-radius: 12px;
  border: 1px solid rgba(148, 163, 184, 0.18);
  transition: max-height 180ms ease;
}
.ac-shot.zoomed { cursor: zoom-out; }
.ac-shot.zoomed img { max-height: 760px; object-fit: contain; }
.ac-meaning {
  text-align: left;
  margin-top: 14px;
  font-size: 16px;
  color: #dbe4f3;
}
.ac-meaning ul {
  margin: 0;
  padding-left: 20px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.ac-footer {
  margin-top: 18px;
  padding-top: 12px;
  border-top: 1px solid rgba(148, 163, 184, 0.12);
  display: flex;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
  font-size: 12px;
  color: #94a3b8;
}
.ac-freq {
  padding: 1px 8px;
  border-radius: 99px;
  background: rgba(168, 85, 247, 0.16);
  color: #d8b4fe;
  font-weight: 700;
}
@media (max-width: 520px) {
  .card { padding: 10px 8px; }
  .ac-card { padding: 16px; border-radius: 14px; }
  .ac-top { flex-direction: column; }
}"#
}

// ---------------------------------------------------------------------------
// HTML Formatting Helpers (Furigana, Pitch Accent, Sentence Highlight, Glossary)
// ---------------------------------------------------------------------------

pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn build_furigana_html(
    expression: &str,
    reading: &str,
    segments: &[FuriganaSegment],
) -> String {
    if !segments.is_empty() {
        let mut html = String::new();
        for seg in segments {
            let txt = escape_html(&seg.text);
            if let Some(r) = seg.reading.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                html.push_str(&format!("<ruby>{txt}<rt>{}</rt></ruby>", escape_html(r)));
            } else {
                html.push_str(&txt);
            }
        }
        return html;
    }
    let expr = expression.trim();
    let read = reading.trim();
    if !read.is_empty() && read != expr {
        format!("<ruby>{}<rt>{}</rt></ruby>", escape_html(expr), escape_html(read))
    } else {
        escape_html(expr)
    }
}

fn split_morae(kana: &str) -> Vec<String> {
    let mut morae: Vec<String> = Vec::new();
    for ch in kana.chars() {
        let is_small_combo = matches!(
            ch,
            'ゃ' | 'ゅ' | 'ょ' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'ャ' | 'ュ' | 'ョ' | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ'
        );
        if is_small_combo {
            if let Some(last) = morae.last_mut() {
                last.push(ch);
                continue;
            }
        }
        morae.push(ch.to_string());
    }
    morae
}

pub fn classify_pitch(reading: &str, downstep: i64) -> (&'static str, &'static str) {
    let mora_count = split_morae(reading).len() as i64;
    if downstep <= 0 {
        ("heiban", "平板")
    } else if downstep == 1 {
        ("atamadaka", "頭高")
    } else if mora_count > 0 && downstep >= mora_count {
        ("odaka", "尾高")
    } else {
        ("nakadaka", "中高")
    }
}

pub fn build_pitch_html(pitches: &[PitchAccent], fallback_reading: &str) -> (String, String) {
    let Some(first) = pitches.first() else {
        return (String::new(), String::new());
    };
    let read = if first.reading.trim().is_empty() {
        fallback_reading.trim()
    } else {
        first.reading.trim()
    };
    let morae = split_morae(read);
    if morae.is_empty() {
        return (String::new(), String::new());
    }
    let d = first.downstep.max(0) as usize;
    let (pitch_type, ja_label) = classify_pitch(read, first.downstep);

    let mut contour = String::new();
    for (idx, m) in morae.iter().enumerate() {
        let pos = idx + 1; // 1-based mora index
        let is_high = if d == 0 {
            pos >= 2
        } else if d == 1 {
            pos == 1
        } else {
            pos >= 2 && pos <= d
        };
        let is_drop = d > 0 && pos == d;
        let escaped = escape_html(m);
        if is_drop {
            contour.push_str(&format!("<span class=\"ac-mora-drop\">{escaped}</span>"));
        } else if is_high {
            contour.push_str(&format!("<span class=\"ac-mora-hi\">{escaped}</span>"));
        } else {
            contour.push_str(&escaped);
        }
    }
    let html = format!("{contour} <span>[{d}] {ja_label}</span>");
    (html, pitch_type.to_string())
}

pub fn highlight_sentence_html(sentence: &str, matched_surface: Option<&str>, expression: &str) -> String {
    let trimmed = sentence.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let target = matched_surface
        .map(str::trim)
        .filter(|s| !s.is_empty() && trimmed.contains(*s))
        .or_else(|| {
            let e = expression.trim();
            (!e.is_empty() && trimmed.contains(e)).then_some(e)
        });
    let Some(needle) = target else {
        return escape_html(trimmed);
    };
    if let Some(pos) = trimmed.find(needle) {
        let before = escape_html(&trimmed[..pos]);
        let hit = escape_html(&trimmed[pos..pos + needle.len()]);
        let after = escape_html(&trimmed[pos + needle.len()..]);
        format!("{before}<b class=\"kyomi-target\">{hit}</b>{after}")
    } else {
        escape_html(trimmed)
    }
}

pub fn format_glossary_html(glossaries: &[String]) -> String {
    let cleaned: Vec<String> = glossaries
        .iter()
        .map(|g| g.trim().to_string())
        .filter(|g| !g.is_empty())
        .collect();
    if cleaned.is_empty() {
        return String::new();
    }
    if cleaned.len() == 1 {
        return escape_html(&cleaned[0]).replace('\n', "<br>");
    }
    let mut html = String::from("<ul>");
    for item in cleaned.iter().take(8) {
        html.push_str("<li>");
        html.push_str(&escape_html(item).replace('\n', "<br>"));
        html.push_str("</li>");
    }
    html.push_str("</ul>");
    html
}

// ---------------------------------------------------------------------------
// AnkiConnect v6 Loopback HTTP Client
// ---------------------------------------------------------------------------

pub struct AnkiClient {
    http: reqwest::Client,
    url: String,
    api_key: String,
}

impl AnkiClient {
    pub fn new(url: &str, api_key: &str) -> Result<Self> {
        let clean_url = if url.trim().is_empty() {
            "http://127.0.0.1:8765".to_string()
        } else {
            url.trim().to_string()
        };
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .build()?;
        Ok(Self {
            http,
            url: clean_url,
            api_key: api_key.trim().to_string(),
        })
    }

    pub fn from_config(cfg: &AnkiConfig) -> Result<Self> {
        Self::new(&cfg.url, &cfg.api_key)
    }

    async fn invoke(&self, action: &str, params: Value, timeout_secs: u64) -> Result<Value> {
        let mut body = json!({
            "action": action,
            "version": 6,
            "params": params,
        });
        if !self.api_key.is_empty() {
            body["key"] = Value::String(self.api_key.clone());
        }
        let resp = self
            .http
            .post(&self.url)
            .json(&body)
            .timeout(Duration::from_secs(timeout_secs))
            .send()
            .await
            .map_err(|e| {
                if e.is_connect() || e.is_timeout() {
                    anyhow!(
                        "Could not reach AnkiConnect at {}. Make sure Anki is open with the AnkiConnect add-on (code 2055492159).",
                        self.url
                    )
                } else {
                    anyhow!("AnkiConnect request failed: {e}")
                }
            })?;

        if !resp.status().is_success() {
            bail!("AnkiConnect HTTP {}", resp.status());
        }
        let parsed: Value = resp
            .json()
            .await
            .context("Invalid JSON reply from AnkiConnect")?;
        if let Some(err_val) = parsed.get("error").filter(|v| !v.is_null()) {
            let msg = err_val
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| err_val.to_string());
            bail!("AnkiConnect error ({action}): {msg}");
        }
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    }

    pub async fn version(&self) -> Result<i64> {
        let v = self.invoke("version", json!({}), 4).await?;
        v.as_i64().ok_or_else(|| anyhow!("Unexpected AnkiConnect version reply"))
    }

    pub async fn deck_names(&self) -> Result<Vec<String>> {
        let v = self.invoke("deckNames", json!({}), 5).await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn model_names(&self) -> Result<Vec<String>> {
        let v = self.invoke("modelNames", json!({}), 5).await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn model_field_names(&self, model_name: &str) -> Result<Vec<String>> {
        let v = self
            .invoke("modelFieldNames", json!({ "modelName": model_name }), 5)
            .await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn create_deck(&self, deck: &str) -> Result<i64> {
        let v = self
            .invoke("createDeck", json!({ "deck": deck }), 5)
            .await?;
        Ok(v.as_i64().unwrap_or(0))
    }

    pub async fn create_kyomi_model(&self) -> Result<()> {
        let _ = self
            .invoke(
                "createModel",
                json!({
                    "modelName": KYOMI_DEFAULT_MODEL,
                    "inOrderFields": KYOMI_MODEL_FIELDS,
                    "css": kyomi_card_css(),
                    "isCloze": false,
                    "cardTemplates": [
                        {
                            "Name": "Kyomi Card",
                            "Front": kyomi_card_front_html(),
                            "Back": kyomi_card_back_html(),
                        }
                    ]
                }),
                10,
            )
            .await?;
        Ok(())
    }

    pub async fn refresh_kyomi_model_styling(&self) -> Result<()> {
        let _ = self
            .invoke(
                "updateModelStyling",
                json!({
                    "model": {
                        "name": KYOMI_DEFAULT_MODEL,
                        "css": kyomi_card_css(),
                    }
                }),
                8,
            )
            .await;
        let _ = self
            .invoke(
                "updateModelTemplates",
                json!({
                    "model": {
                        "name": KYOMI_DEFAULT_MODEL,
                        "templates": {
                            "Kyomi Card": {
                                "Front": kyomi_card_front_html(),
                                "Back": kyomi_card_back_html(),
                            }
                        }
                    }
                }),
                8,
            )
            .await;
        Ok(())
    }

    pub async fn find_notes(&self, query: &str) -> Result<Vec<i64>> {
        let v = self
            .invoke("findNotes", json!({ "query": query }), 6)
            .await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn store_media_file(&self, filename: &str, bytes: &[u8]) -> Result<String> {
        let b64 = encode_base64(bytes);
        let v = self
            .invoke(
                "storeMediaFile",
                json!({
                    "filename": filename,
                    "data": b64,
                }),
                20,
            )
            .await?;
        Ok(v.as_str().unwrap_or(filename).to_string())
    }

    pub async fn retrieve_media_file(&self, filename: &str) -> Result<Option<String>> {
        let v = self
            .invoke("retrieveMediaFile", json!({ "filename": filename }), 10)
            .await?;
        if v.is_boolean() || v.is_null() {
            return Ok(None);
        }
        Ok(v.as_str().map(String::from))
    }

    pub async fn add_note(
        &self,
        deck_name: &str,
        model_name: &str,
        fields: &HashMap<String, String>,
        tags: &[String],
        allow_duplicate: bool,
    ) -> Result<i64> {
        let v = self
            .invoke(
                "addNote",
                json!({
                    "note": {
                        "deckName": deck_name,
                        "modelName": model_name,
                        "fields": fields,
                        "options": {
                            "allowDuplicate": allow_duplicate,
                            "duplicateScope": "deck",
                        },
                        "tags": tags,
                    }
                }),
                15,
            )
            .await?;
        v.as_i64()
            .ok_or_else(|| anyhow!("AnkiConnect did not return a note ID"))
    }

    pub async fn update_note_fields(
        &self,
        note_id: i64,
        fields: &HashMap<String, String>,
    ) -> Result<()> {
        let _ = self
            .invoke(
                "updateNoteFields",
                json!({
                    "note": {
                        "id": note_id,
                        "fields": fields,
                    }
                }),
                10,
            )
            .await?;
        Ok(())
    }

    pub async fn delete_notes(&self, note_ids: &[i64]) -> Result<()> {
        let _ = self
            .invoke("deleteNotes", json!({ "notes": note_ids }), 10)
            .await?;
        Ok(())
    }

    pub async fn gui_browse(&self, query: &str) -> Result<()> {
        let _ = self
            .invoke("guiBrowse", json!({ "query": query }), 6)
            .await?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// `ffmpeg` Auto-Detection & 1-Click Streaming Installer
// ---------------------------------------------------------------------------

pub fn managed_ffmpeg_path(data_dir: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    data_dir.join("bin").join(exe)
}

fn find_system_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        for reg_val in [
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey("Environment")
                .and_then(|k| k.get_value::<String, _>("Path"))
                .ok(),
            RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
                .and_then(|k| k.get_value::<String, _>("Path"))
                .ok(),
        ]
        .into_iter()
        .flatten()
        {
            for part in reg_val.split(';') {
                let t = part.trim();
                if !t.is_empty() {
                    let p = PathBuf::from(t);
                    if !dirs.contains(&p) {
                        dirs.push(p);
                    }
                }
            }
        }
        if let Some(la) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&la).join(r"Microsoft\WinGet\Links"));
        }
        if let Some(home) = std::env::var_os("USERPROFILE") {
            dirs.push(PathBuf::from(home).join(r"scoop\shims"));
        }
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));
    }

    #[cfg(not(windows))]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/usr/bin"));
    }

    for d in dirs {
        let cand = d.join(exe);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn probe_ffmpeg_version(path: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new(path);
    cmd.arg("-version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout.lines().next().map(|l| l.trim().to_string())
}

pub fn detect_ffmpeg(data_dir: &Path, custom_path: &str) -> FfmpegInfo {
    let custom = custom_path.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return FfmpegInfo {
                version: probe_ffmpeg_version(&p),
                path: Some(p.to_string_lossy().to_string()),
                source: "custom".into(),
            };
        }
    }
    let managed = managed_ffmpeg_path(data_dir);
    if managed.is_file() {
        return FfmpegInfo {
            version: probe_ffmpeg_version(&managed),
            path: Some(managed.to_string_lossy().to_string()),
            source: "managed".into(),
        };
    }
    if let Some(sys) = find_system_ffmpeg() {
        return FfmpegInfo {
            version: probe_ffmpeg_version(&sys),
            path: Some(sys.to_string_lossy().to_string()),
            source: "system".into(),
        };
    }
    FfmpegInfo {
        path: None,
        source: "missing".into(),
        version: None,
    }
}

/// Streaming single-entry ZIP extractor for `ffmpeg.exe` using Central Directory + `flate2`.
/// Uses <64KB RAM even on ~80MB archives and avoids adding any new Cargo crates.
pub fn extract_file_from_zip(
    zip_path: &Path,
    target_basename_lower: &str,
    dest_path: &Path,
) -> Result<()> {
    let mut file = std::fs::File::open(zip_path)?;
    let file_len = file.metadata()?.len();
    if file_len < 22 {
        bail!("Archive too small to be a valid ZIP");
    }

    // Locate End of Central Directory (EOCD) signature 0x06054b50 in the trailing <= 66KB
    let tail_len = file_len.min(65_557) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)?;

    let eocd_pos = tail
        .windows(4)
        .rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| anyhow!("Could not locate ZIP End of Central Directory"))?;

    let eocd = &tail[eocd_pos..];
    if eocd.len() < 22 {
        bail!("Truncated ZIP EOCD record");
    }
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as usize;
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;

    if cd_offset + cd_size as u64 > file_len || cd_size > 32 * 1024 * 1024 {
        bail!("Invalid ZIP Central Directory bounds");
    }

    file.seek(SeekFrom::Start(cd_offset))?;
    let mut cd = vec![0u8; cd_size];
    file.read_exact(&mut cd)?;

    let mut cursor = 0usize;
    let mut found: Option<(u16, u64, u64)> = None; // (method, comp_size, local_header_offset)
    for _ in 0..total_entries {
        if cursor + 46 > cd.len() || &cd[cursor..cursor + 4] != b"PK\x01\x02" {
            break;
        }
        let method = u16::from_le_bytes([cd[cursor + 10], cd[cursor + 11]]);
        let comp_size = u32::from_le_bytes([
            cd[cursor + 20],
            cd[cursor + 21],
            cd[cursor + 22],
            cd[cursor + 23],
        ]) as u64;
        let name_len = u16::from_le_bytes([cd[cursor + 28], cd[cursor + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[cursor + 30], cd[cursor + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[cursor + 32], cd[cursor + 33]]) as usize;
        let local_offset = u32::from_le_bytes([
            cd[cursor + 42],
            cd[cursor + 43],
            cd[cursor + 44],
            cd[cursor + 45],
        ]) as u64;

        let name_start = cursor + 46;
        let name_end = (name_start + name_len).min(cd.len());
        let entry_name = String::from_utf8_lossy(&cd[name_start..name_end]);
        let base = entry_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&entry_name)
            .to_ascii_lowercase();

        if base == target_basename_lower {
            found = Some((method, comp_size, local_offset));
            break;
        }
        cursor = name_end + extra_len + comment_len;
    }

    let (method, comp_size, local_offset) =
        found.ok_or_else(|| anyhow!("ZIP archive did not contain {target_basename_lower}"))?;

    file.seek(SeekFrom::Start(local_offset))?;
    let mut lfh = [0u8; 30];
    file.read_exact(&mut lfh)?;
    if &lfh[0..4] != b"PK\x03\x04" {
        bail!("Invalid ZIP local file header");
    }
    let lfh_name_len = u16::from_le_bytes([lfh[26], lfh[27]]) as u64;
    let lfh_extra_len = u16::from_le_bytes([lfh[28], lfh[29]]) as u64;
    let data_start = local_offset + 30 + lfh_name_len + lfh_extra_len;
    file.seek(SeekFrom::Start(data_start))?;

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_dest = dest_path.with_extension("tmp");
    let _tmp_guard = TempFileGuard::new(tmp_dest.clone());

    let mut out = std::fs::File::create(&tmp_dest)?;
    let limited = file.take(comp_size);
    match method {
        0 => {
            let mut r = limited;
            std::io::copy(&mut r, &mut out)?;
        }
        8 => {
            let mut dec = DeflateDecoder::new(limited);
            std::io::copy(&mut dec, &mut out)?;
        }
        other => bail!("Unsupported ZIP compression method {other}"),
    }
    out.flush()?;
    drop(out);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_dest, std::fs::Permissions::from_mode(0o755));
    }

    if dest_path.exists() {
        let _ = std::fs::remove_file(dest_path);
    }
    std::fs::rename(&tmp_dest, dest_path)?;
    Ok(())
}

pub async fn install_ffmpeg(app: &AppHandle, data_dir: &Path) -> Result<FfmpegInfo> {
    if !cfg!(windows) {
        bail!(
            "Automatic ffmpeg download is currently built for Windows. On macOS/Linux install ffmpeg with your package manager (e.g. `brew install ffmpeg`) and click Refresh."
        );
    }

    let dest = managed_ffmpeg_path(data_dir);
    let tmp_zip = data_dir
        .join("bin")
        .join(format!("ffmpeg_dl_{}.zip", db::random_hex_token(4)));
    if let Some(parent) = tmp_zip.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let zip_guard = TempFileGuard::new(tmp_zip.clone());

    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(600))
        .build()?;

    let mut last_err = String::new();
    let mut downloaded = false;

    for url in [FFMPEG_PRIMARY_URL, FFMPEG_FALLBACK_URL] {
        let _ = app.emit(
            "anki-ffmpeg-progress",
            FfmpegProgressPayload {
                percent: 0.0,
                downloaded_mb: 0.0,
                total_mb: 0.0,
                stage: "Connecting…".into(),
            },
        );
        match http
            .get(url)
            .header(reqwest::header::USER_AGENT, "KyomiDesktop/1.2")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                let total = resp.content_length().unwrap_or(0);
                let mut stream = resp.bytes_stream();
                let mut file = std::fs::File::create(zip_guard.path())?;
                let mut got: u64 = 0;
                let mut last_emit = std::time::Instant::now();

                while let Some(chunk_res) = stream.next().await {
                    let chunk = chunk_res.context("Interrupted while downloading ffmpeg")?;
                    file.write_all(&chunk)?;
                    got += chunk.len() as u64;

                    if last_emit.elapsed() >= Duration::from_millis(120) {
                        last_emit = std::time::Instant::now();
                        let pct = if total > 0 {
                            ((got as f64 / total as f64) * 90.0).min(90.0)
                        } else {
                            0.0
                        };
                        let _ = app.emit(
                            "anki-ffmpeg-progress",
                            FfmpegProgressPayload {
                                percent: pct,
                                downloaded_mb: (got as f64) / (1024.0 * 1024.0),
                                total_mb: (total as f64) / (1024.0 * 1024.0),
                                stage: "Downloading ffmpeg…".into(),
                            },
                        );
                    }
                }
                file.flush()?;
                downloaded = true;
                break;
            }
            Ok(resp) => {
                last_err = format!("HTTP {} from {url}", resp.status());
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    if !downloaded {
        bail!("Failed to download ffmpeg: {last_err}");
    }

    let _ = app.emit(
        "anki-ffmpeg-progress",
        FfmpegProgressPayload {
            percent: 94.0,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            stage: "Extracting ffmpeg.exe…".into(),
        },
    );

    let zip_path_owned = zip_guard.path().to_path_buf();
    let dest_owned = dest.clone();
    tokio::task::spawn_blocking(move || extract_file_from_zip(&zip_path_owned, "ffmpeg.exe", &dest_owned))
        .await
        .map_err(|e| anyhow!("Extraction task failed: {e}"))??;

    // Temp zip deleted automatically when `zip_guard` drops here!
    drop(zip_guard);

    let _ = app.emit(
        "anki-ffmpeg-progress",
        FfmpegProgressPayload {
            percent: 100.0,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            stage: "Installed!".into(),
        },
    );

    let version = probe_ffmpeg_version(&dest);
    if version.is_none() {
        bail!("Extracted ffmpeg.exe did not respond to -version");
    }
    Ok(FfmpegInfo {
        path: Some(dest.to_string_lossy().to_string()),
        source: "managed".into(),
        version,
    })
}

// ---------------------------------------------------------------------------
// Scene Media Extraction (`ffmpeg` -> temp -> base64 -> immediate Drop delete)
// ---------------------------------------------------------------------------

pub fn build_screenshot_args(
    video_path: &str,
    pos_sec: f64,
    max_width: i64,
    out_path: &str,
) -> Vec<String> {
    let clamped_pos = pos_sec.max(0.0);
    let w = max_width.clamp(480, 1920);
    vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format!("{clamped_pos:.3}"),
        "-i".into(),
        video_path.into(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        format!("scale='min({w},iw)':-2"),
        "-q:v".into(),
        "3".into(),
        out_path.into(),
    ]
}

pub fn build_dialogue_audio_args(
    video_path: &str,
    start_sec: f64,
    end_sec: f64,
    pad_ms: i64,
    audio_track_idx: Option<i64>,
    out_path: &str,
) -> Vec<String> {
    let pad = (pad_ms.clamp(0, 1000) as f64) / 1000.0;
    let clip_start = (start_sec - pad).max(0.0);
    let raw_dur = (end_sec + pad) - clip_start;
    let clip_dur = raw_dur.clamp(0.4, 15.0);
    // mpv `aid` is 1-based; ffmpeg `-map 0:a:<idx>` is 0-based
    let stream_idx = audio_track_idx.map(|a| (a - 1).max(0)).unwrap_or(0);
    vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format!("{clip_start:.3}"),
        "-t".into(),
        format!("{clip_dur:.3}"),
        "-i".into(),
        video_path.into(),
        "-map".into(),
        format!("0:a:{stream_idx}?"),
        "-vn".into(),
        "-acodec".into(),
        "libmp3lame".into(),
        "-b:a".into(),
        "128k".into(),
        out_path.into(),
    ]
}

async fn run_ffmpeg_cmd(ffmpeg_exe: &str, args: &[String]) -> Result<()> {
    let mut cmd = tokio::process::Command::new(ffmpeg_exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| anyhow!("ffmpeg timed out while extracting scene media"))??;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("ffmpeg exited with error: {}", stderr.trim());
    }
    Ok(())
}

async fn extract_screenshot_bytes(
    ffmpeg_exe: &str,
    video_path: &str,
    pos_sec: f64,
    max_width: i64,
) -> Result<Vec<u8>> {
    let tmp = std::env::temp_dir().join(format!("kyomi_shot_{}.jpg", db::random_hex_token(6)));
    let guard = TempFileGuard::new(tmp);
    let out_str = guard.path().to_string_lossy().to_string();
    let args = build_screenshot_args(video_path, pos_sec, max_width, &out_str);
    run_ffmpeg_cmd(ffmpeg_exe, &args).await?;
    let bytes = std::fs::read(guard.path())?;
    if bytes.len() < 100 {
        bail!("ffmpeg produced an empty screenshot");
    }
    Ok(bytes)
}

async fn extract_dialogue_audio_bytes(
    ffmpeg_exe: &str,
    video_path: &str,
    start_sec: f64,
    end_sec: f64,
    pad_ms: i64,
    audio_track_idx: Option<i64>,
) -> Result<Vec<u8>> {
    let tmp = std::env::temp_dir().join(format!("kyomi_clip_{}.mp3", db::random_hex_token(6)));
    let guard = TempFileGuard::new(tmp);
    let out_str = guard.path().to_string_lossy().to_string();
    let args = build_dialogue_audio_args(
        video_path,
        start_sec,
        end_sec,
        pad_ms,
        audio_track_idx,
        &out_str,
    );
    if run_ffmpeg_cmd(ffmpeg_exe, &args).await.is_err() && audio_track_idx.unwrap_or(1) != 1 {
        // Fallback cleanly to primary audio stream 0:a:0 if requested track index wasn't present
        let fallback_args =
            build_dialogue_audio_args(video_path, start_sec, end_sec, pad_ms, Some(1), &out_str);
        run_ffmpeg_cmd(ffmpeg_exe, &fallback_args).await?;
    }
    let bytes = std::fs::read(guard.path())?;
    if bytes.len() < 200 {
        bail!("ffmpeg produced an empty dialogue clip");
    }
    Ok(bytes)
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

// ---------------------------------------------------------------------------
// Full Card Mining Pipeline (Used by Desktop UI, Quick Dict, and Live Player RPC)
// ---------------------------------------------------------------------------

fn resolve_effective_field_map(cfg: &AnkiConfig, model_fields: &[String]) -> HashMap<String, String> {
    if !cfg.field_map.is_empty() {
        let valid: HashMap<String, String> = cfg
            .field_map
            .iter()
            .filter(|(_, target)| !target.trim().is_empty() && model_fields.iter().any(|f| f == *target))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !valid.is_empty() {
            return valid;
        }
    }
    guess_field_map(model_fields)
}

fn resolve_show_title(conn: &Connection, anilist_id: Option<i64>, ep_key: Option<&str>) -> String {
    let Some(aid) = anilist_id else {
        return String::new();
    };
    let title: String = conn
        .query_row(
            "SELECT COALESCE(title_english, title_romaji, title_native, '') FROM media WHERE anilist_id = ?1",
            [aid],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if title.is_empty() {
        return String::new();
    }
    match ep_key.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ek) => format!("{title} · Ep {ek}"),
        None => title,
    }
}

fn resolve_video_path_from_db(conn: &Connection, anilist_id: Option<i64>, ep_key: Option<&str>) -> Option<String> {
    let (Some(aid), Some(ek)) = (anilist_id, ep_key) else {
        return None;
    };
    let path: Option<String> = conn
        .query_row(
            "SELECT path FROM local_files WHERE anilist_id = ?1 AND ep_key = ?2 LIMIT 1",
            params![aid, ek],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    path.filter(|p| Path::new(p).is_file())
}

pub async fn mine_card_pipeline(st: &AppState, mut req: MineCardRequest) -> Result<MineCardResult> {
    let expr = req.expression.trim().to_string();
    if expr.is_empty() {
        bail!("Cannot mine an empty Japanese expression");
    }
    let reading = req.reading.trim().to_string();

    let cfg = load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg)?;
    let _ = client.version().await?;

    // Ensure deck & model exist (auto-create Kyomi defaults if selected and missing)
    let decks = client.deck_names().await?;
    if !decks.iter().any(|d| d == &cfg.deck) {
        let _ = client.create_deck(&cfg.deck).await?;
    }
    let models = client.model_names().await?;
    if !models.iter().any(|m| m == &cfg.model) {
        if cfg.model == KYOMI_DEFAULT_MODEL {
            client.create_kyomi_model().await?;
        } else {
            bail!(
                "Anki note type '{}' does not exist. Choose a note type in Settings → Anki Mining or click Create Ready-to-Use Template.",
                cfg.model
            );
        }
    }

    let model_fields = client.model_field_names(&cfg.model).await?;
    let fmap = resolve_effective_field_map(&cfg, &model_fields);
    if fmap.is_empty() {
        bail!("No Anki fields are mapped for note type '{}'. Configure field mapping in Settings → Anki Mining.", cfg.model);
    }

    let expr_field = fmap
        .get("expression")
        .cloned()
        .or_else(|| model_fields.first().cloned())
        .ok_or_else(|| anyhow!("Target Anki note type has no fields"))?;

    // Check duplicate before wasting ffmpeg work when duplicates are disallowed
    if !cfg.allow_duplicates && !req.is_test_card {
        let escaped_deck = cfg.deck.replace('"', "\\\"");
        let escaped_expr = expr.replace('"', "\\\"");
        let query = format!("deck:\"{escaped_deck}\" {expr_field}:\"{escaped_expr}\"");
        if let Ok(existing_ids) = client.find_notes(&query).await {
            if let Some(&existing_note_id) = existing_ids.first() {
                let ts = now();
                let conn = st.db();
                if let Some(wid) = req.word_id {
                    let _ = conn.execute(
                        "UPDATE immersion_words SET anki_note_id = ?1, anki_mined_at = COALESCE(anki_mined_at, ?2) WHERE id = ?3",
                        params![existing_note_id, ts, wid],
                    );
                } else {
                    let _ = conn.execute(
                        "UPDATE immersion_words SET anki_note_id = ?1, anki_mined_at = COALESCE(anki_mined_at, ?2)
                         WHERE expression = ?3 AND reading = ?4",
                        params![existing_note_id, ts, expr, reading],
                    );
                }
                let card_style = req
                    .card_style_override
                    .clone()
                    .unwrap_or_else(|| cfg.card_style.clone());
                return Ok(MineCardResult {
                    note_id: existing_note_id,
                    card_id: 0,
                    duplicate: true,
                    card_style,
                    deck_name: cfg.deck,
                    model_name: cfg.model,
                    has_screenshot: false,
                    has_sentence_audio: false,
                    has_word_audio: false,
                    warning: Some("Already exists in Anki deck".into()),
                });
            }
        }
    }

    // Hydrate video path & show title from SQLite if not explicitly passed
    let (resolved_video, resolved_source) = {
        let conn = st.db_read();
        let vp = req
            .video_path
            .clone()
            .filter(|p| Path::new(p).is_file())
            .or_else(|| resolve_video_path_from_db(&conn, req.anilist_id, req.ep_key.as_deref()));
        let src = req
            .show_title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| resolve_show_title(&conn, req.anilist_id, req.ep_key.as_deref()));
        (vp, src)
    };
    req.video_path = resolved_video.clone();

    let mut warnings: Vec<String> = Vec::new();
    let ffmpeg = detect_ffmpeg(&st.data_dir, &cfg.ffmpeg_path);
    let ts = now();
    let nonce = db::random_hex_token(4);

    // 1. Extract & upload scene screenshot + dialogue audio clip if video exists
    let mut screenshot_file: Option<String> = None;
    let mut sentence_audio_file: Option<String> = None;
    let mut word_audio_file: Option<String> = None;

    if let Some(ref video_path) = resolved_video {
        if let Some(ref ffmpeg_exe) = ffmpeg.path {
            if cfg.include_screenshot && fmap.contains_key("screenshot") {
                let shot_pos = req
                    .position_sec
                    .or_else(|| match (req.sub_start_sec, req.sub_end_sec) {
                        (Some(s), Some(e)) => Some((s + e) * 0.5),
                        (Some(s), None) => Some(s + 0.5),
                        _ => None,
                    });
                if let Some(pos) = shot_pos {
                    match extract_screenshot_bytes(ffmpeg_exe, video_path, pos, cfg.screenshot_width).await {
                        Ok(jpg) => {
                            let fname = format!("kyomi_img_{ts}_{nonce}.jpg");
                            match client.store_media_file(&fname, &jpg).await {
                                Ok(stored) => screenshot_file = Some(stored),
                                Err(e) => warnings.push(format!("Screenshot upload failed: {e}")),
                            }
                        }
                        Err(e) => warnings.push(format!("Screenshot skipped: {e}")),
                    }
                }
            }

            if cfg.include_sentence_audio && fmap.contains_key("sentenceAudio") {
                let bounds = match (req.sub_start_sec, req.sub_end_sec, req.position_sec) {
                    (Some(s), Some(e), _) if e > s => Some((s, e)),
                    (_, _, Some(pos)) => Some(((pos - 2.0).max(0.0), pos + 2.5)),
                    _ => None,
                };
                if let Some((start_s, end_s)) = bounds {
                    match extract_dialogue_audio_bytes(
                        ffmpeg_exe,
                        video_path,
                        start_s,
                        end_s,
                        cfg.audio_pad_ms,
                        req.audio_track_idx,
                    )
                    .await
                    {
                        Ok(mp3) => {
                            let fname = format!("kyomi_snt_{ts}_{nonce}.mp3");
                            match client.store_media_file(&fname, &mp3).await {
                                Ok(stored) => sentence_audio_file = Some(stored),
                                Err(e) => warnings.push(format!("Dialogue audio upload failed: {e}")),
                            }
                        }
                        Err(e) => warnings.push(format!("Dialogue audio skipped: {e}")),
                    }
                }
            }
        } else if cfg.include_screenshot || cfg.include_sentence_audio {
            warnings.push("Install ffmpeg in Settings → Anki Mining to attach screenshots & dialogue audio.".into());
        }
    }

    // 2. Fetch & upload crisp Japanese word pronunciation audio via shared audio cache
    if cfg.include_word_audio && fmap.contains_key("wordAudio") {
        let reading_opt = (!reading.is_empty()).then_some(reading.as_str());
        if let Ok(audio_res) = crate::audio::fetch_or_cache_japanese_audio(
            &st.data_dir,
            &st.providers.http,
            &expr,
            reading_opt,
        )
        .await
        {
            if let Ok(mp3_bytes) = std::fs::read(&audio_res.path) {
                let fname = format!("kyomi_wrd_{ts}_{nonce}.mp3");
                if let Ok(stored) = client.store_media_file(&fname, &mp3_bytes).await {
                    word_audio_file = Some(stored);
                }
            }
        }
    }

    // 3. Build note fields respecting mapped field names & chosen Vocab vs Sentence style
    let card_style = match req.card_style_override.as_deref() {
        Some("sentence") => "sentence".to_string(),
        Some("vocab") => "vocab".to_string(),
        _ => cfg.card_style.clone(),
    };
    let sentence_plain = req.sentence.clone().unwrap_or_default().trim().to_string();
    let furigana_html = build_furigana_html(&expr, &reading, &req.furigana);
    let sentence_html = highlight_sentence_html(
        &sentence_plain,
        req.matched_surface.as_deref(),
        &expr,
    );
    let meaning_html = format_glossary_html(&req.glossaries);
    let (pitch_html, pitch_type) = build_pitch_html(&req.pitches, &reading);
    let freq_str = req.frequencies.join(" · ");

    let mut logical_vals: HashMap<&str, String> = HashMap::new();
    logical_vals.insert("expression", escape_html(&expr));
    logical_vals.insert("reading", escape_html(&reading));
    logical_vals.insert("furigana", furigana_html);
    logical_vals.insert("meaning", meaning_html);
    logical_vals.insert("sentence", sentence_html);
    logical_vals.insert(
        "sentenceAudio",
        sentence_audio_file
            .as_ref()
            .map(|f| format!("[sound:{f}]"))
            .unwrap_or_default(),
    );
    logical_vals.insert(
        "wordAudio",
        word_audio_file
            .as_ref()
            .map(|f| format!("[sound:{f}]"))
            .unwrap_or_default(),
    );
    logical_vals.insert(
        "screenshot",
        screenshot_file
            .as_ref()
            .map(|f| format!("<img src=\"{f}\">"))
            .unwrap_or_default(),
    );
    logical_vals.insert("pitchAccent", pitch_html);
    logical_vals.insert("pitchType", pitch_type);
    logical_vals.insert("frequency", escape_html(&freq_str));
    logical_vals.insert("source", escape_html(&resolved_source));
    logical_vals.insert(
        "sentenceCard",
        if card_style == "sentence" && !sentence_plain.is_empty() {
            "1".into()
        } else {
            String::new()
        },
    );

    let mut anki_fields: HashMap<String, String> = HashMap::new();
    for (logical, target_field) in &fmap {
        if let Some(val) = logical_vals.get(logical.as_str()) {
            anki_fields.insert(target_field.clone(), val.clone());
        }
    }
    if !anki_fields.contains_key(&expr_field) {
        anki_fields.insert(expr_field, escape_html(&expr));
    }

    let mut tags: Vec<String> = cfg
        .tags
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if req.is_test_card && !tags.iter().any(|t| t == "kyomi-test") {
        tags.push("kyomi-test".into());
    }

    let note_id = client
        .add_note(
            &cfg.deck,
            &cfg.model,
            &anki_fields,
            &tags,
            cfg.allow_duplicates || req.is_test_card,
        )
        .await?;

    // 4. Persist link & recap record in SQLite (skip DB pollution for Settings "Test Card")
    let mut card_id = 0i64;
    if !req.is_test_card {
        let meaning_plain = req
            .glossaries
            .iter()
            .map(|g| g.trim())
            .filter(|g| !g.is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join("\n");
        let conn = st.db();
        let resolved_word_id = req.word_id.or_else(|| {
            conn.query_row(
                "SELECT id FROM immersion_words WHERE expression = ?1 AND reading = ?2",
                params![expr, reading],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
        });

        if let Some(wid) = resolved_word_id {
            let _ = conn.execute(
                "UPDATE immersion_words SET anki_note_id = ?1, anki_mined_at = ?2 WHERE id = ?3",
                params![note_id, ts, wid],
            );
        }

        let _ = conn.execute(
            "INSERT OR REPLACE INTO anki_mined_cards (
                session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 0, ?17)",
            params![
                req.session_id.unwrap_or(0),
                resolved_word_id,
                note_id,
                cfg.deck,
                cfg.model,
                card_style,
                expr,
                reading,
                sentence_plain,
                meaning_plain,
                req.anilist_id,
                req.ep_key,
                resolved_source,
                screenshot_file,
                sentence_audio_file,
                word_audio_file,
                ts
            ],
        );
        card_id = conn.last_insert_rowid();
    }

    Ok(MineCardResult {
        note_id,
        card_id,
        duplicate: false,
        card_style,
        deck_name: cfg.deck,
        model_name: cfg.model,
        has_screenshot: screenshot_file.is_some(),
        has_sentence_audio: sentence_audio_file.is_some(),
        has_word_audio: word_audio_file.is_some(),
        warning: (!warnings.is_empty()).then(|| warnings.join(" · ")),
    })
}

// ---------------------------------------------------------------------------
// Post-Session Recap Queries, Media Preview, Edit & Delete Sync
// ---------------------------------------------------------------------------

fn row_to_mined_card(r: &rusqlite::Row<'_>) -> rusqlite::Result<AnkiMinedCardItem> {
    Ok(AnkiMinedCardItem {
        id: r.get(0)?,
        session_id: r.get(1)?,
        word_id: r.get(2)?,
        anki_note_id: r.get(3)?,
        deck_name: r.get(4)?,
        model_name: r.get(5)?,
        card_style: r.get(6)?,
        expression: r.get(7)?,
        reading: r.get(8)?,
        sentence: r.get(9)?,
        meaning: r.get(10)?,
        anilist_id: r.get(11)?,
        ep_key: r.get(12)?,
        show_title: r.get(13)?,
        screenshot_file: r.get(14)?,
        sentence_audio_file: r.get(15)?,
        word_audio_file: r.get(16)?,
        reviewed: r.get::<_, i64>(17)? != 0,
        created_at: r.get(18)?,
    })
}

pub fn list_session_recap_cards(conn: &Connection, session_id: i64) -> Result<Vec<AnkiMinedCardItem>> {
    let mut stmt = conn.prepare(
        "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
         FROM anki_mined_cards
         WHERE session_id = ?1
         ORDER BY created_at ASC",
    )?;
    let rows = stmt
        .query_map([session_id], row_to_mined_card)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_recent_mined_cards(conn: &Connection, limit: i64) -> Result<Vec<AnkiMinedCardItem>> {
    let cap = limit.clamp(1, 100);
    let mut stmt = conn.prepare(
        "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
         FROM anki_mined_cards
         ORDER BY created_at DESC
         LIMIT ?1",
    )?;
    let rows = stmt
        .query_map([cap], row_to_mined_card)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn count_unreviewed_session_cards(conn: &Connection, session_id: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM anki_mined_cards WHERE session_id = ?1 AND reviewed = 0",
        [session_id],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

pub async fn get_media_data_url(st: &AppState, filename: &str) -> Result<Option<String>> {
    let clean = filename.trim();
    if clean.is_empty() {
        return Ok(None);
    }
    let cfg = load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg)?;
    let Some(b64) = client.retrieve_media_file(clean).await? else {
        return Ok(None);
    };
    let lower = clean.to_ascii_lowercase();
    let mime = if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else if lower.ends_with(".ogg") || lower.ends_with(".opus") {
        "audio/ogg"
    } else {
        "application/octet-stream"
    };
    Ok(Some(format!("data:{mime};base64,{b64}")))
}

pub async fn update_mined_card(st: &AppState, input: UpdateMinedCardInput) -> Result<AnkiMinedCardItem> {
    let existing: AnkiMinedCardItem = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                    expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                    screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
             FROM anki_mined_cards WHERE id = ?1",
            [input.card_id],
            row_to_mined_card,
        )
        .optional()?
        .ok_or_else(|| anyhow!("Mined card #{} not found", input.card_id))?
    };

    let cfg = load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg)?;
    let model_fields = client.model_field_names(&existing.model_name).await?;
    let fmap = resolve_effective_field_map(&cfg, &model_fields);

    let expr = input.expression.trim().to_string();
    let reading = input.reading.trim().to_string();
    let sentence = input.sentence.trim().to_string();
    let meaning = input.meaning.trim().to_string();
    let card_style = if input.card_style == "sentence" {
        "sentence".to_string()
    } else {
        "vocab".to_string()
    };

    let gloss_lines: Vec<String> = meaning
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();

    let mut patch: HashMap<String, String> = HashMap::new();
    if let Some(f) = fmap.get("expression") {
        patch.insert(f.clone(), escape_html(&expr));
    }
    if let Some(f) = fmap.get("reading") {
        patch.insert(f.clone(), escape_html(&reading));
    }
    if let Some(f) = fmap.get("furigana") {
        patch.insert(f.clone(), build_furigana_html(&expr, &reading, &[]));
    }
    if let Some(f) = fmap.get("sentence") {
        patch.insert(f.clone(), highlight_sentence_html(&sentence, None, &expr));
    }
    if let Some(f) = fmap.get("meaning") {
        patch.insert(f.clone(), format_glossary_html(&gloss_lines));
    }
    if let Some(f) = fmap.get("sentenceCard") {
        patch.insert(
            f.clone(),
            if card_style == "sentence" && !sentence.is_empty() {
                "1".into()
            } else {
                String::new()
            },
        );
    }

    if !patch.is_empty() {
        client.update_note_fields(existing.anki_note_id, &patch).await?;
    }

    let conn = st.db();
    conn.execute(
        "UPDATE anki_mined_cards
         SET expression = ?1, reading = ?2, sentence = ?3, meaning = ?4, card_style = ?5
         WHERE id = ?6",
        params![expr, reading, sentence, meaning, card_style, input.card_id],
    )?;

    let updated = conn.query_row(
        "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
         FROM anki_mined_cards WHERE id = ?1",
        [input.card_id],
        row_to_mined_card,
    )?;
    Ok(updated)
}

pub async fn delete_mined_card(st: &AppState, card_id: i64) -> Result<()> {
    let row: Option<(i64, Option<i64>)> = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT anki_note_id, word_id FROM anki_mined_cards WHERE id = ?1",
            [card_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
    };
    let Some((anki_note_id, word_id)) = row else {
        return Ok(());
    };

    let cfg = load_config(&st.db_read());
    if let Ok(client) = AnkiClient::from_config(&cfg) {
        let _ = client.delete_notes(&[anki_note_id]).await;
    }

    let conn = st.db();
    conn.execute("DELETE FROM anki_mined_cards WHERE id = ?1", [card_id])?;
    if let Some(wid) = word_id {
        let _ = conn.execute(
            "UPDATE immersion_words SET anki_note_id = NULL, anki_mined_at = NULL WHERE id = ?1 AND anki_note_id = ?2",
            params![wid, anki_note_id],
        );
    } else {
        let _ = conn.execute(
            "UPDATE immersion_words SET anki_note_id = NULL, anki_mined_at = NULL WHERE anki_note_id = ?1",
            [anki_note_id],
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(&[0xff, 0xd8, 0xff, 0xe0]), "/9j/4A==");
    }

    #[test]
    fn field_map_guesser_matches_kyomi_and_community_note_types() {
        let kyomi_fields: Vec<String> = KYOMI_MODEL_FIELDS.iter().map(|s| s.to_string()).collect();
        let km = guess_field_map(&kyomi_fields);
        assert_eq!(km.get("expression").map(String::as_str), Some("Expression"));
        assert_eq!(km.get("sentenceAudio").map(String::as_str), Some("SentenceAudio"));
        assert_eq!(km.get("sentenceCard").map(String::as_str), Some("SentenceCard"));

        // Lapis / JP Mining Note style fields
        let lapis: Vec<String> = [
            "Expression",
            "ExpressionReading",
            "ExpressionFurigana",
            "MainDefinition",
            "Sentence",
            "SentenceAudio",
            "ExpressionAudio",
            "Picture",
            "PitchPosition",
            "PitchCategories",
            "FreqSort",
            "MiscInfo",
            "IsSentenceCard",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let lm = guess_field_map(&lapis);
        assert_eq!(lm.get("expression").map(String::as_str), Some("Expression"));
        assert_eq!(lm.get("meaning").map(String::as_str), Some("MainDefinition"));
        assert_eq!(lm.get("screenshot").map(String::as_str), Some("Picture"));
        assert_eq!(lm.get("wordAudio").map(String::as_str), Some("ExpressionAudio"));
        assert_eq!(lm.get("sentenceCard").map(String::as_str), Some("IsSentenceCard"));
    }

    #[test]
    fn html_formatters_escape_and_render_furigana_pitch_and_sentence() {
        let furigana = build_furigana_html(
            "昼寝",
            "ひるね",
            &[FuriganaSegment {
                text: "昼寝".into(),
                reading: Some("ひるね".into()),
            }],
        );
        assert_eq!(furigana, "<ruby>昼寝<rt>ひるね</rt></ruby>");

        let (pitch_html, pitch_type) = build_pitch_html(
            &[PitchAccent {
                reading: "ひるね".into(),
                downstep: 0,
            }],
            "ひるね",
        );
        assert_eq!(pitch_type, "heiban");
        assert!(pitch_html.contains("ac-mora-hi"));
        assert!(pitch_html.contains("[0] 平板"));

        let (_, atama) = classify_pitch("きょう", 1);
        assert_eq!(atama, "頭高");
        let (odaka_kind, _) = classify_pitch("はな", 2);
        assert_eq!(odaka_kind, "odaka");

        let sent = highlight_sentence_html("今日は<昼寝>をする。", Some("昼寝"), "昼寝");
        assert!(sent.contains("&lt;<b class=\"kyomi-target\">昼寝</b>&gt;"));
    }

    #[test]
    fn ffmpeg_args_clamp_bounds_and_map_audio_stream_correctly() {
        let shot = build_screenshot_args("ep01.mkv", -5.0, 1280, "out.jpg");
        assert!(shot.contains(&"0.000".to_string()));
        assert!(shot.contains(&"scale='min(1280,iw)':-2".to_string()));

        let clip = build_dialogue_audio_args("ep01.mkv", 10.0, 13.0, 200, Some(2), "out.mp3");
        assert!(clip.contains(&"9.800".to_string()));
        assert!(clip.contains(&"3.400".to_string()));
        assert!(clip.contains(&"0:a:1?".to_string()));

        // Ultra-long subtitle clamped to 15.000s
        let long_clip = build_dialogue_audio_args("ep01.mkv", 10.0, 90.0, 200, None, "out.mp3");
        assert!(long_clip.contains(&"15.000".to_string()));
        assert!(long_clip.contains(&"0:a:0?".to_string()));
    }

    #[test]
    fn animecards_template_supports_both_vocab_and_sentence_cards() {
        let front = kyomi_card_front_html();
        let back = kyomi_card_back_html();
        let css = kyomi_card_css();
        assert!(front.contains("{{#SentenceCard}}"));
        assert!(front.contains("{{^SentenceCard}}"));
        assert!(front.contains("{{^Sentence}}"));
        assert!(front.contains("{{Expression}}"));
        assert!(back.contains("{{Screenshot}}"));
        assert!(back.contains("{{SentenceAudio}}"));
        assert!(back.contains("{{WordAudio}}"));
        assert!(css.contains(".ac-pitch-heiban"));
        assert!(css.contains(".kyomi-target"));
    }
}
