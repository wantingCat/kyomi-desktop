use super::*;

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
