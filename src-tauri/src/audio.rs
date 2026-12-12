//! Japanese pronunciation audio proxy and local disk cache (`$APPDATA/audio_cache/`).
//!
//! Resolves clear Japanese pronunciation MP3s for words, single kana, and full anime sentences:
//! 1. Local disk cache hit (`ja_<hash>.mp3`) -> instant offline playback
//! 2. Native Japanese word audio (JapanesePod101 dictionary endpoint, filtering out the
//!    well-known 52,288-byte "audio unavailable" placeholder MP3)
//! 3. Japanese neural TTS fallback (Google Translate `tl=ja` TTS, chunked cleanly for long
//!    anime context sentences)
//!
//! Shared by Kyomi Desktop's `🔊` buttons (Vocabulary Bank, Self-Test, Kana Practice,
//! Kotoba Rush, Quick Dictionary) and Anki card word-audio uploads.

use anyhow::{anyhow, bail, Result};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

const JPOD101_PLACEHOLDER_LEN: usize = 52_288;
const MIN_VALID_MP3_BYTES: usize = 400;
const MAX_AUDIO_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioResult {
    pub path: String,
    pub source: String,
}

pub fn audio_cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("audio_cache")
}

/// Deterministic, filesystem-safe 64-bit FNV-1a cache key for `(text, reading)`.
pub fn cache_key(text: &str, reading: Option<&str>) -> String {
    let clean_text = text.trim();
    let clean_reading = reading.map(|s| s.trim()).unwrap_or("");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in clean_text.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash ^= 0x7c; // '|'
    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    for b in clean_reading.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("ja_{hash:016x}.mp3")
}

/// Returns true if bytes look like an MPEG/MP3 stream (ID3v2 header or MPEG frame sync)
/// and are not HTML/error text.
pub fn is_valid_mp3_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < MIN_VALID_MP3_BYTES || bytes.len() > MAX_AUDIO_BYTES {
        return false;
    }
    if bytes.starts_with(b"ID3") {
        return true;
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        return true;
    }
    false
}

/// JapanesePod101 returns a fixed 52,288-byte "the audio for this word is not available"
/// MP3 clip when an entry is missing. Reject it so we fall through to neural TTS.
pub fn is_jpod101_unavailable_placeholder(bytes: &[u8]) -> bool {
    bytes.len() == JPOD101_PLACEHOLDER_LEN
}

/// Whether the text looks like a short dictionary headword suitable for native word-audio lookup
/// rather than a full sentence or single isolated kana.
pub fn is_word_suitable_for_native_audio(text: &str) -> bool {
    let trimmed = text.trim();
    let char_count = trimmed.chars().count();
    if char_count == 0 || char_count > 14 {
        return false;
    }
    !trimmed.chars().any(|c| {
        matches!(
            c,
            '。' | '！' | '？' | '!' | '?' | '「' | '」' | '『' | '』' | '\n' | '\r' | '…' | '、' | ','
        )
    })
}

/// Split long Japanese sentences into <= `max_chars` chunks along natural punctuation boundaries.
pub fn split_tts_chunks(text: &str, max_chars: usize) -> Vec<String> {
    let clean = text
        .replace(['\r', '\n'], " ")
        .trim()
        .to_string();
    if clean.is_empty() {
        return Vec::new();
    }
    let limit = max_chars.max(20);
    if clean.chars().count() <= limit {
        return vec![clean];
    }

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;

    for ch in clean.chars() {
        current.push(ch);
        current_len += 1;
        let is_break = matches!(ch, '。' | '！' | '？' | '!' | '?' | '、' | ',' | ' ' | '　');
        if (is_break && current_len >= limit / 2) || current_len >= limit {
            let trimmed = current.trim().to_string();
            if !trimmed.is_empty() {
                chunks.push(trimmed);
            }
            current.clear();
            current_len = 0;
        }
    }
    let rem = current.trim().to_string();
    if !rem.is_empty() {
        chunks.push(rem);
    }
    chunks
}

fn write_cache_atomically(dest: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        "{}.{}.tmp",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("audio"),
        crate::db::random_hex_token(4)
    );
    let tmp_path = dest.with_file_name(tmp_name);
    std::fs::write(&tmp_path, bytes)?;
    if let Err(e) = std::fs::rename(&tmp_path, dest) {
        // If another concurrent request just finished writing `dest`, clean up our temp file.
        let _ = std::fs::remove_file(&tmp_path);
        if dest.is_file() {
            return Ok(());
        }
        return Err(e.into());
    }
    Ok(())
}

async fn try_fetch_jpod101(
    http: &reqwest::Client,
    expression: &str,
    reading: Option<&str>,
) -> Option<Vec<u8>> {
    let kana = reading
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(expression);
    let kanji_enc = utf8_percent_encode(expression, NON_ALPHANUMERIC).to_string();
    let kana_enc = utf8_percent_encode(kana, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://assets.languagepod101.com/dictionary/japanese/audiomp3.php?kanji={kanji_enc}&kana={kana_enc}"
    );
    let resp = http
        .get(&url)
        .header(reqwest::header::USER_AGENT, "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if !is_valid_mp3_bytes(&bytes) || is_jpod101_unavailable_placeholder(&bytes) {
        return None;
    }
    Some(bytes.to_vec())
}

async fn try_fetch_google_tts(http: &reqwest::Client, text: &str) -> Result<Vec<u8>> {
    let chunks = split_tts_chunks(text, 160);
    if chunks.is_empty() {
        bail!("Empty text for Japanese audio");
    }
    let mut combined: Vec<u8> = Vec::new();
    for chunk in chunks.into_iter().take(4) {
        let q = utf8_percent_encode(&chunk, NON_ALPHANUMERIC).to_string();
        let url = format!(
            "https://translate.google.com/translate_tts?ie=UTF-8&tl=ja&client=tw-ob&q={q}"
        );
        let resp = http
            .get(&url)
            .header(reqwest::header::USER_AGENT, "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .map_err(|e| anyhow!("Japanese TTS request failed: {e}"))?;
        if !resp.status().is_success() {
            bail!("Japanese TTS returned HTTP {}", resp.status());
        }
        let bytes = resp.bytes().await?;
        if !is_valid_mp3_bytes(&bytes) {
            bail!("Japanese TTS returned non-audio response");
        }
        combined.extend_from_slice(&bytes);
    }
    if !is_valid_mp3_bytes(&combined) {
        bail!("Combined TTS audio was empty or invalid");
    }
    Ok(combined)
}

/// Fetch (or return from disk cache) an MP3 pronunciation clip for a Japanese word, kana, or sentence.
pub async fn fetch_or_cache_japanese_audio(
    data_dir: &Path,
    http: &reqwest::Client,
    text: &str,
    reading: Option<&str>,
) -> Result<AudioResult> {
    let clean_text = text.trim();
    if clean_text.is_empty() {
        bail!("Empty Japanese text");
    }
    let clean_reading = reading.map(|s| s.trim()).filter(|s| !s.is_empty());

    let dir = audio_cache_dir(data_dir);
    let file_path = dir.join(cache_key(clean_text, clean_reading));

    if let Ok(meta) = std::fs::metadata(&file_path) {
        if meta.is_file() && meta.len() >= MIN_VALID_MP3_BYTES as u64 {
            return Ok(AudioResult {
                path: file_path.to_string_lossy().to_string(),
                source: "cache".to_string(),
            });
        }
    }

    if is_word_suitable_for_native_audio(clean_text) {
        if let Some(native_bytes) = try_fetch_jpod101(http, clean_text, clean_reading).await {
            write_cache_atomically(&file_path, &native_bytes)?;
            return Ok(AudioResult {
                path: file_path.to_string_lossy().to_string(),
                source: "native".to_string(),
            });
        }
    }

    // Prefer reading for single-word TTS if kanji can be ambiguous; use full text for sentences.
    let tts_input = if is_word_suitable_for_native_audio(clean_text) {
        clean_reading.unwrap_or(clean_text)
    } else {
        clean_text
    };
    let tts_bytes = try_fetch_google_tts(http, tts_input).await?;
    write_cache_atomically(&file_path, &tts_bytes)?;
    Ok(AudioResult {
        path: file_path.to_string_lossy().to_string(),
        source: "tts".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_is_deterministic_and_filesystem_safe() {
        let k1 = cache_key("昼寝", Some("ひるね"));
        let k2 = cache_key(" 昼寝 ", Some(" ひるね "));
        let k3 = cache_key("昼寝", None);
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
        assert!(k1.starts_with("ja_"));
        assert!(k1.ends_with(".mp3"));
        assert!(k1.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.'));
    }

    #[test]
    fn validates_mp3_headers_and_rejects_jpod101_placeholder() {
        let mut fake_id3 = vec![0u8; 2048];
        fake_id3[0..3].copy_from_slice(b"ID3");
        assert!(is_valid_mp3_bytes(&fake_id3));
        assert!(!is_jpod101_unavailable_placeholder(&fake_id3));

        let mut fake_sync = vec![0u8; 1024];
        fake_sync[0] = 0xFF;
        fake_sync[1] = 0xFB;
        assert!(is_valid_mp3_bytes(&fake_sync));

        let html = b"<!DOCTYPE html><html><body>Not found</body></html>".repeat(20);
        assert!(!is_valid_mp3_bytes(&html));

        let mut placeholder = vec![0u8; JPOD101_PLACEHOLDER_LEN];
        placeholder[0..3].copy_from_slice(b"ID3");
        assert!(is_jpod101_unavailable_placeholder(&placeholder));
    }

    #[test]
    fn distinguishes_headwords_from_sentences_for_native_lookup() {
        assert!(is_word_suitable_for_native_audio("昼寝"));
        assert!(is_word_suitable_for_native_audio("ひるね"));
        assert!(!is_word_suitable_for_native_audio("昼寝をしていた。"));
        assert!(!is_word_suitable_for_native_audio("「本当？」"));
        assert!(!is_word_suitable_for_native_audio(""));
    }

    #[test]
    fn splits_long_japanese_sentences_into_tts_chunks() {
        let short = "今日はいい天気ですね。";
        assert_eq!(split_tts_chunks(short, 160), vec![short.to_string()]);

        let long = "これはとても長い日本語の文章です。途中で句読点があるので、きれいに分割されるはずです！テストを続けましょう。";
        let chunks = split_tts_chunks(long, 30);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|c| c.chars().count() <= 30));
    }
}
