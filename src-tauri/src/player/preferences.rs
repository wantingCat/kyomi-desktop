use super::*;

// ---------------------------------------------------------------------------
// Preferences
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Prefs {
    pub kind: Kind,
    pub path: Option<String>,
    /// 0.5 ..= 1.0
    pub threshold: f64,
    pub resume: bool,
    pub autoplay: bool,
    pub mpc_port: u16,
}

pub fn prefs(conn: &Connection) -> Prefs {
    let get = |k: &str| db::get_setting(conn, &format!("pref.{k}")).ok().flatten();
    Prefs {
        kind: Kind::Kyomi,
        path: None,
        threshold: get("watched_threshold").and_then(|s| s.parse::<f64>().ok()).map(|v| (v / 100.0).clamp(0.5, 1.0)).unwrap_or(0.85),
        resume: get("resume").as_deref() != Some("0"),
        autoplay: get("autoplay").as_deref() != Some("0"),
        mpc_port: 13579,
    }
}

#[derive(Debug, Clone, Default)]
pub struct EffectiveTrackPrefs {
    pub audio: Option<String>,
    pub sub: Option<String>,
    pub sub_fallback: Option<String>,
}

pub fn effective_track_prefs(conn: &Connection, anilist_id: i64) -> EffectiveTrackPrefs {
    let show = db::get_media_track_pref(conn, anilist_id).ok().flatten();
    let get_global = |k: &str| db::get_setting(conn, &format!("pref.{k}")).ok().flatten().filter(|s| !s.trim().is_empty());

    let audio = show
        .as_ref()
        .and_then(|s| s.audio_pref.clone())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| get_global("audio_lang"))
        .unwrap_or_else(|| "jpn".into());

    let sub = show
        .as_ref()
        .and_then(|s| s.sub_pref.clone())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| get_global("sub_lang"))
        .unwrap_or_else(|| "jpn".into());

    let sub_fallback = show
        .as_ref()
        .and_then(|s| s.sub_fallback.clone())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| get_global("sub_fallback"))
        .unwrap_or_else(|| "eng".into());

    EffectiveTrackPrefs {
        audio: Some(audio),
        sub: Some(sub),
        sub_fallback: Some(sub_fallback),
    }
}

pub fn lang_aliases(code: &str) -> Vec<&'static str> {
    match code.trim().to_ascii_lowercase().as_str() {
        "jpn" | "ja" | "japanese" => vec!["jpn", "ja", "Japanese", "jp"],
        "eng" | "en" | "english" => vec!["eng", "en", "English"],
        "ger" | "de" | "deu" | "german" => vec!["ger", "deu", "de", "German"],
        "spa" | "es" | "spanish" => vec!["spa", "es", "Spanish", "Castilian"],
        "fre" | "fr" | "fra" | "french" => vec!["fre", "fra", "fr", "French"],
        "ita" | "it" | "italian" => vec!["ita", "it", "Italian"],
        "por" | "pt" | "portuguese" => vec!["por", "pt", "Portuguese", "Brazilian"],
        "chi" | "zho" | "zh" | "chinese" => vec!["chi", "zho", "zh", "Chinese"],
        "kor" | "ko" | "korean" => vec!["kor", "ko", "Korean"],
        "rus" | "ru" | "russian" => vec!["rus", "ru", "Russian"],
        "ara" | "ar" | "arabic" => vec!["ara", "ar", "Arabic"],
        _ => vec![],
    }
}

pub fn expand_lang_list(code: &str) -> Vec<String> {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("any") || trimmed.eq_ignore_ascii_case("default") {
        return vec![];
    }
    let aliases = lang_aliases(trimmed);
    if aliases.is_empty() {
        vec![trimmed.to_string()]
    } else {
        aliases.into_iter().map(String::from).collect()
    }
}

pub fn lang_matches_code(track_lang: &str, track_title: Option<&str>, target_code: &str) -> bool {
    let target = target_code.trim().to_ascii_lowercase();
    if target.is_empty() || target == "off" || target == "none" {
        return false;
    }
    if target == "any" || target == "default" {
        return true;
    }
    let aliases = lang_aliases(&target);
    let tl = track_lang.trim().to_ascii_lowercase();
    if !aliases.is_empty() {
        for a in &aliases {
            let al = a.to_ascii_lowercase();
            if tl == al || tl.starts_with(&format!("{al}-")) || tl.starts_with(&format!("{al}_")) {
                return true;
            }
        }
        if let Some(title) = track_title {
            let t_low = title.to_ascii_lowercase();
            for a in &aliases {
                let al = a.to_ascii_lowercase();
                if al.len() >= 3 && t_low.contains(&al) {
                    return true;
                }
            }
        }
        false
    } else {
        tl == target
    }
}

pub fn is_signs_or_songs_title(title: Option<&str>) -> bool {
    let Some(t) = title else { return false };
    let low = t.to_ascii_lowercase();
    low.contains("signs") || low.contains("songs") || low.contains("forced")
}

pub fn wants_japanese_subs(prefs: &EffectiveTrackPrefs) -> bool {
    matches!(
        prefs.sub.as_deref().map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("jpn" | "ja" | "japanese" | "jp")
    )
}
