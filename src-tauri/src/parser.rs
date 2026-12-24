//! Anime release filename parser.
//!
//! Turns names like `[ReleaseGroup] Sousou no Frieren - 05 (1080p) [ABCD1234].mkv`
//! into structured data (title, season, episode, special kind, ...).
//! Release groups, resolutions, codecs, CRCs etc. are stripped from the title.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "avi", "webm", "m4v", "mov", "wmv", "flv", "ts", "m2ts", "ogm", "mpg", "mpeg",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpecialKind {
    Ova,
    Ona,
    Special,
    Movie,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Parsed {
    /// Cleaned title without season / part markers.
    pub title: String,
    /// Title including season markers (useful as an alternative search query).
    pub title_full: String,
    pub season: Option<u32>,
    pub part: Option<u32>,
    pub episode: Option<u32>,
    pub episode_end: Option<u32>,
    /// e.g. episode "12.5" or "12.25" — usually a recap/special.
    pub episode_fraction: bool,
    /// Single-digit fraction (`1..=9`) kept for compatibility with cached DB rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction_digit: Option<u8>,
    /// Canonical decimal fractional part without leading dot or trailing zeros (e.g. `"5"`, `"25"`, `"05"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_fraction_part: Option<String>,
    pub special: Option<SpecialKind>,
    pub special_number: Option<u32>,
    /// Openings, endings, PVs, menus, ... — not real content.
    pub extra: bool,
    pub year: Option<u32>,
    pub group: Option<String>,
    pub version: Option<u32>,
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

re!(RE_GROUP, r"^\s*[\[【]([^\]】]+)[\]】]");
re!(RE_BRACKETS, r"[\[\(\{【（]([^\]\)\}】）]*)[\]\)\}】）]");
re!(RE_YEAR, r"^\s*((?:19|20)\d{2})\s*$");
re!(RE_EXTRA, r"(?i)(?:\b(?:NC\s?OP|NC\s?ED|NCOP\d*|NCED\d*|creditless|textless\s*(?:op|ed|opening|ending)|clean\s*(?:op|ed|opening|ending)|PV\s?\d*|CM\s?\d*|menu\s?\d*|trailer|teaser|preview|sample|bonus|making|featurette)\b|(?:^|\s)-\s*(?:opening|ending)(?:\s*\d+|\s*\([^)]*\))?\s*$)");
re!(
    RE_FPS,
    r"(?i)(?:^|[\s.\-])(?:(?:23\.9(?:76?|8)|29\.970?|59\.940?|47\.952?|119\.880?|(?:24|25|30|48|50|60|120)\.0{1,3})|\d{2,3})[\s.]?fps\b"
);
re!(RE_AUDIO_CH, r"(?:^|[\s.])(2\.0|5\.1|7\.1)");
re!(RE_TECH, r"(?i)\b(\d{3,4}p|\d{3,4}x\d{3,4}|4k|uhd|x[\s.]?26[45]|h[\s.]?26[45]|hevc|avc|av1|aac(?:[\s.]?\d[\s.]\d(?:ch)?)?|flac(?:[\s.]?\d[\s.]\d(?:ch)?)?|opus(?:[\s.]?\d[\s.]\d(?:ch)?)?|e?-?ac-?3(?:[\s.]?\d[\s.]\d(?:ch)?)?|dts(?:-?hd)?(?:[\s.]?\d[\s.]\d(?:ch)?)?|ddp?[\s.]?\d(?:[\s.]\d)?(?:ch)?|truehd(?:[\s.]?\d[\s.]\d(?:ch)?)?|lpcm(?:[\s.]?\d[\s.]\d(?:ch)?)?|(?:2\.0|5\.1|7\.1)ch|web(?:[-.\s]?(?:dl|rip))?|bd(?:rip)?|blu[-.\s]?ray|dvd(?:rip)?|hdtv|tv(?:rip)?|10[-.\s]?bits?|8[-.\s]?bits?|hi10p?|hdr(?:10)?|dual[-.\s]audio|multi[-.\s]?subs?|eng(?:lish)?[-.\s]?(?:subs?|dub)|subbed|dubbed|uncensored|uncut|remux|batch|complete|crunchyroll|amzn|dsnp|hidive|b-global|v\d)\b");
re!(RE_CRC, r"(?i)\b[0-9a-f]{8}\b");
re!(RE_SCENE_GROUP, r"-([A-Za-z0-9]+)\s*$");
re!(
    RE_SCENE_EP_FRAC,
    r"(?ix)
    (?:
        \bS\d{1,2}\.?E\d{1,4}
        | \b\d{1,2}x\d{1,4}
        | \b(?:episode|episodio|ep|e)\.?\d{1,4}
        | (?:^|[.\s])[-\u{2013}\u{2014}]\.?\d{1,4}
        | \b(?:stage|turn)\.\d{1,3}
        | 第\d{1,4}
        | \b(?:ova|oad|ona|sp|specials?)\.?\d{1,3}
        | \#\d{1,4}
    )
    (\.)(\d{1,2})(?:v\d)?
    "
);

// Episode patterns, in priority order.
re!(RE_SXXEYY, r"(?i)\bS(\d{1,2})\s?E(\d{1,4})(?:\.(\d{1,2}))?(?:v(\d))?(?:\s?-\s?E?(\d{1,4}))?\b");
re!(RE_NXNN, r"(?i)\b(\d{1,2})x(\d{1,4})(?:\.(\d{1,2}))?(?:v(\d))?\b");
re!(RE_S_DASH_EP, r"(?i)\bS(\d{1,2})\s+[-\u{2013}\u{2014}]\s+(\d{1,4})(?:\.(\d{1,2}))?(?:v(\d))?\b");
re!(RE_DASH_EP, r"(?:^|\s)[-\u{2013}\u{2014}]\s+(\d{1,4})(?:\.(\d{1,2}))?(?:v(\d))?(?:\s*-\s*(\d{1,4}))?(?:\s|\.(?:\s|$)|$)");
re!(RE_WORD_EP, r"(?i)\b(?:episode|episodio|ep\.?|e)\s?(\d{1,4})(?:\.(\d{1,2}))?(?:v(\d))?\b");
re!(RE_HASH_EP, r"(?i)(?:^|\s)#\s?(\d{1,4})(?:\.(\d{1,2}))?(?:v(\d))?\b");
re!(RE_STAGE_EP, r"(?i)(?:^|\s-\s)(?:stage|turn)\s+(\d{1,3})(?:\.(\d{1,2}))?(?:v(\d))?\b");
re!(RE_JP_EP, r"第\s?(\d{1,4})(?:\.(\d{1,2}))?\s?[話话集]");
re!(RE_SPECIAL, r"(?i)\b(OVA|OAD|ONA|SP|specials?|movie|gekijouban|film)(?:\s?(\d{1,3})(?:\.(\d{1,2}))?(?:v(\d))?)?\b");
re!(RE_MOVIE_LABEL, r"(?i)\b(?:movie|film|gekijouban)\s*\d{0,3}\b");
re!(RE_TRAILING_NUM, r"(?:^|\s)(\d{1,4})(?:\.(\d{1,2}))?(?:v(\d))?\s*$");

// Season / part markers.
re!(RE_SEASON_S, r"(?i)\bS(\d{1,2})\b");
re!(RE_SEASON_WORD, r"(?i)\b(?:season|saison)\s*(\d{1,2})\b");
re!(RE_SEASON_ORD, r"(?i)\b(\d{1,2})(?:st|nd|rd|th)\s+season\b");
re!(RE_SEASON_NAMED, r"(?i)\b(second|third|fourth|fifth|sixth)\s+season\b");
re!(RE_SEASON_ROMAN, r"^(\S.*?)\s+(II|III|IV|V)\s*$");
re!(RE_PART, r"(?i)\b(?:part|cour)\s*(\d)\b");
re!(RE_JP_SEASON, r"第\s?(\d{1,2})\s?期");
re!(RE_YEAR_SUFFIX, r"\s((?:19|20)\d{2})$");
re!(RE_BATCH_RANGE, r"\s-?\s*\d{1,4}\s?[-~]\s?\d{1,4}\s*$");
re!(RE_SPACES, r"\s+");

/// Canonicalize a captured fractional digit string (e.g. `"5"` -> `Some("5")`,
/// `"25"` -> `Some("25")`, `"50"` -> `Some("5")`, `"05"` -> `Some("05")`, `"0"`/`"00"` -> `None`).
pub fn canonical_fraction(raw: &str) -> Option<String> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let trimmed = raw.trim_end_matches('0');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

impl Parsed {
    /// Canonical decimal fractional suffix (e.g. `"5"`, `"25"`, `"05"`),
    /// compatible with legacy single-digit `fraction_digit` records.
    pub fn fraction_part(&self) -> Option<String> {
        self.episode_fraction_part
            .as_deref()
            .and_then(canonical_fraction)
            .or_else(|| {
                self.fraction_digit
                    .filter(|&d| (1..=9).contains(&d))
                    .map(|d| d.to_string())
            })
    }

    /// Canonical decimal episode key (e.g. `"12"`, `"12.5"`, `"12.25"`).
    /// Returns `None` if no episode number was parsed, or if `episode_fraction` is set
    /// without a recoverable non-zero fractional part.
    pub fn canonical_episode_key(&self) -> Option<String> {
        let n = self.episode?;
        if self.episode_fraction {
            let frac = self.fraction_part()?;
            Some(format!("{n}.{frac}"))
        } else {
            Some(n.to_string())
        }
    }
}

fn set_fraction(p: &mut Parsed, raw: Option<&str>) {
    if let Some(frac) = raw.and_then(canonical_fraction) {
        p.episode_fraction = true;
        p.fraction_digit = if frac.len() == 1 {
            frac.parse::<u8>().ok()
        } else {
            None
        };
        p.episode_fraction_part = Some(frac);
    } else {
        p.episode_fraction = false;
        p.fraction_digit = None;
        p.episode_fraction_part = None;
    }
}

/// Returns true if `after` begins with `.` followed by 1..=3 ASCII digits (e.g. `.1`, `.97`, `.976`),
/// indicating a multi-dot metadata tuple like `5.1` or `23.976` rather than a recap fraction
/// followed by a 4-digit year (`.2024`) or text tag (`.Recap`).
fn is_multi_dot_number_tail(after: &str) -> bool {
    let Some(rest) = after.strip_prefix('.') else {
        return false;
    };
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    (1..=3).contains(&digits)
}

fn validated_fraction<'a>(s: &str, frac_match: Option<regex::Match<'a>>) -> Option<&'a str> {
    let m = frac_match?;
    let after = &s[m.end()..];
    if is_multi_dot_number_tail(after) {
        return None;
    }
    Some(m.as_str())
}

fn strip_audio_channels(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for m in RE_AUDIO_CH.find_iter(s) {
        let full_start = m.start();
        let full_end = m.end();
        if full_start < last {
            continue;
        }
        let after = &s[full_end..];
        let valid_right = after.is_empty()
            || matches!(after.as_bytes()[0], b' ' | b'\t' | b'.' | b'-');
        if !valid_right {
            continue;
        }
        let token = m.as_str().trim_start_matches([' ', '\t', '.']);
        let before = s[..full_start].trim_end_matches([' ', '\t', '.']);
        if before.is_empty() {
            continue;
        }
        let prev_tok = before
            .rsplit(|c: char| c.is_whitespace() || c == '.')
            .next()
            .unwrap_or("");
        let prev_lower = prev_tok.to_ascii_lowercase();
        let after_ep_keyword = matches!(
            prev_lower.as_str(),
            "-" | "\u{2013}" | "\u{2014}" | "ep" | "episode" | "episodio" | "e"
                | "ova" | "oad" | "ona" | "sp" | "special" | "specials" | "stage" | "turn" | "#"
        );
        if after_ep_keyword {
            continue;
        }
        // For `2.0`, require a preceding digit/episode token so titles like `Evangelion 2.0` survive.
        if token == "2.0" && !prev_tok.ends_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        out.push_str(&s[last..full_start]);
        out.push(' ');
        last = full_end;
    }
    out.push_str(&s[last..]);
    out
}

fn replace_scene_dots(s: &str) -> String {
    let mut preserved_dots = Vec::new();
    for c in RE_SCENE_EP_FRAC.captures_iter(s) {
        let Some(dot) = c.get(1) else { continue };
        let Some(frac) = c.get(2) else { continue };
        if canonical_fraction(frac.as_str()).is_none() {
            continue;
        }
        let full_end = c.get(0).unwrap().end();
        let after = &s[full_end..];
        let clean_boundary = after
            .chars()
            .next()
            .map_or(true, |ch| !ch.is_ascii_alphanumeric());
        if !clean_boundary || is_multi_dot_number_tail(after) {
            continue;
        }
        preserved_dots.push(dot.start());
    }
    let mut out = String::with_capacity(s.len());
    for (idx, ch) in s.char_indices() {
        if ch == '.' && !preserved_dots.contains(&idx) {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Fold Romaji macrons and circumflexes (`ā`->`a`, `ī`->`i`, `ū`->`u`, `ē`->`e`, `ō`->`o`).
pub fn fold_macrons(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.push(fold_macron_char(c));
    }
    out
}

#[inline]
pub fn fold_macron_char(c: char) -> char {
    match c {
        'ā' | 'â' => 'a',
        'ī' | 'î' => 'i',
        'ū' | 'û' => 'u',
        'ē' | 'ê' => 'e',
        'ō' | 'ô' => 'o',
        'Ā' | 'Â' => 'A',
        'Ī' | 'Î' => 'I',
        'Ū' | 'Û' => 'U',
        'Ē' | 'Ê' => 'E',
        'Ō' | 'Ô' => 'O',
        _ => c,
    }
}

pub fn is_video_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn strip_extension(name: &str) -> &str {
    if let Some(idx) = name.rfind('.') {
        let ext = &name[idx + 1..];
        if VIDEO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) {
            return &name[..idx];
        }
    }
    name
}

fn named_season(word: &str) -> u32 {
    match word.to_ascii_lowercase().as_str() {
        "second" => 2,
        "third" => 3,
        "fourth" => 4,
        "fifth" => 5,
        "sixth" => 6,
        _ => 1,
    }
}

fn clean_title(s: &str) -> String {
    let collapsed = RE_SPACES.replace_all(s, " ");
    collapsed
        .trim()
        .trim_matches(|c: char| matches!(c, '-' | '_' | '~' | ':' | '|' | ',' | '.' | '+') || c.is_whitespace())
        .trim()
        .to_string()
}

/// Detect a season number inside arbitrary text.
fn find_season(s: &str) -> Option<u32> {
    if let Some(c) = RE_SEASON_WORD.captures(s) {
        return c[1].parse().ok();
    }
    if let Some(c) = RE_SEASON_ORD.captures(s) {
        return c[1].parse().ok();
    }
    if let Some(c) = RE_SEASON_NAMED.captures(s) {
        return Some(named_season(&c[1]));
    }
    if let Some(c) = RE_JP_SEASON.captures(s) {
        return c[1].parse().ok();
    }
    if let Some(c) = RE_SEASON_S.captures(s) {
        return c[1].parse().ok();
    }
    if let Some(c) = RE_SEASON_ROMAN.captures(s.trim()) {
        return match &c[2] {
            "II" => Some(2),
            "III" => Some(3),
            "IV" => Some(4),
            "V" => Some(5),
            _ => None,
        };
    }
    None
}

fn strip_season_markers(s: &str) -> String {
    let mut out = s.to_string();
    for re in [&*RE_SEASON_WORD, &*RE_SEASON_ORD, &*RE_SEASON_NAMED, &*RE_JP_SEASON, &*RE_SEASON_S, &*RE_PART] {
        out = re.replace_all(&out, " ").to_string();
    }
    let cleaned = clean_title(&out);
    if let Some(c) = RE_SEASON_ROMAN.captures(&cleaned) {
        clean_title(&c[1])
    } else {
        cleaned
    }
}

/// Shared normalisation: group, brackets, separators, tech tokens.
/// Returns the cleaned string with partially filled `Parsed`.
fn normalise(input: &str, p: &mut Parsed) -> String {
    let mut s = input.to_string();

    if let Some(c) = RE_GROUP.captures(&s) {
        p.group = Some(c[1].trim().to_string());
        s = s[c.get(0).unwrap().end()..].to_string();
    }

    // Inspect bracket contents for useful info, then drop them.
    for c in RE_BRACKETS.captures_iter(&s.clone()) {
        let inner = &c[1];
        if let Some(y) = RE_YEAR.captures(inner) {
            p.year = y[1].parse().ok();
        }
        if p.season.is_none() {
            if let Some(season) = find_season(inner) {
                p.season = Some(season);
            }
        }
        if RE_EXTRA.is_match(inner) {
            p.extra = true;
        }
    }
    s = RE_BRACKETS.replace_all(&s, " ").to_string();

    s = s.replace('_', " ");
    let is_scene_dotted = !s.trim().contains(' ') && s.contains('.');
    if is_scene_dotted {
        // Scene style: Title.S01E01.1080p.WEB.x264-GROUP
        if p.group.is_none() {
            if let Some(c) = RE_SCENE_GROUP.captures(&s) {
                p.group = Some(c[1].to_string());
                s = s[..c.get(0).unwrap().start()].to_string();
            }
        }
    }

    // Strip frame rates, codec/release tags, and standalone surround channels before
    // converting scene dots so metadata like `23.976fps`, `5.1`, `AAC2.0`, `DDP5.1`,
    // and `H.264` cannot be misread as fractional episode numbers.
    s = RE_FPS.replace_all(&s, " ").to_string();
    s = RE_TECH.replace_all(&s, " ").to_string();
    s = strip_audio_channels(&s);

    if is_scene_dotted {
        s = replace_scene_dots(&s);
        s = RE_TECH.replace_all(&s, " ").to_string();
    }

    s = RE_CRC.replace_all(&s, |caps: &regex::Captures| {
        // Only drop hex blobs that contain at least one digit and one letter (CRC32-like).
        let m = &caps[0];
        if m.chars().any(|c| c.is_ascii_digit()) && m.chars().any(|c| c.is_ascii_alphabetic()) {
            " ".to_string()
        } else {
            m.to_string()
        }
    }).to_string();

    if RE_EXTRA.is_match(&s) {
        p.extra = true;
    }

    RE_SPACES.replace_all(&s, " ").trim().to_string()
}

fn finish_title(p: &mut Parsed, raw_title: &str) {
    let raw = clean_title(raw_title);
    if p.season.is_none() {
        p.season = find_season(&raw);
    }
    if let Some(c) = RE_PART.captures(&raw) {
        p.part = c[1].parse().ok();
    }
    // Year at the end of the title, e.g. "Hunter x Hunter 2011"
    let mut title = strip_season_markers(&raw);
    if p.year.is_none() {
        if let Some(c) = RE_YEAR_SUFFIX.captures(&title) {
            p.year = c[1].parse().ok();
            title = title[..c.get(0).unwrap().start()].trim().to_string();
        }
    }
    p.title_full = raw;
    p.title = title;
}

/// Parse a video file name (with or without extension).
pub fn parse_filename(name: &str) -> Parsed {
    let mut p = Parsed::default();
    let s = normalise(strip_extension(name), &mut p);

    let mut title_end: Option<usize> = None;

    if let Some(c) = RE_SXXEYY.captures(&s) {
        p.season = c[1].parse().ok();
        p.episode = c[2].parse().ok();
        let raw_frac = c.get(3);
        let frac = validated_fraction(&s, raw_frac);
        set_fraction(&mut p, frac);
        if frac.is_some() || raw_frac.is_none() {
            p.version = c.get(4).and_then(|m| m.as_str().parse().ok());
        }
        p.episode_end = c.get(5).and_then(|m| m.as_str().parse().ok());
        title_end = Some(c.get(0).unwrap().start());
    } else if let Some(c) = RE_NXNN.captures(&s) {
        p.season = c[1].parse().ok();
        p.episode = c[2].parse().ok();
        let raw_frac = c.get(3);
        let frac = validated_fraction(&s, raw_frac);
        set_fraction(&mut p, frac);
        if frac.is_some() || raw_frac.is_none() {
            p.version = c.get(4).and_then(|m| m.as_str().parse().ok());
        }
        title_end = Some(c.get(0).unwrap().start());
    } else if let Some(c) = RE_S_DASH_EP.captures(&s) {
        p.season = c[1].parse().ok();
        p.episode = c[2].parse().ok();
        let raw_frac = c.get(3);
        let frac = validated_fraction(&s, raw_frac);
        set_fraction(&mut p, frac);
        if frac.is_some() || raw_frac.is_none() {
            p.version = c.get(4).and_then(|m| m.as_str().parse().ok());
        }
        title_end = Some(c.get(0).unwrap().start());
    } else if let Some(c) = RE_DASH_EP.captures(&s) {
        p.episode = c[1].parse().ok();
        let raw_frac = c.get(2);
        let frac = validated_fraction(&s, raw_frac);
        set_fraction(&mut p, frac);
        if frac.is_some() || raw_frac.is_none() {
            p.version = c.get(3).and_then(|m| m.as_str().parse().ok());
        }
        p.episode_end = c.get(4).and_then(|m| m.as_str().parse().ok());
        title_end = Some(c.get(0).unwrap().start());
    } else if let Some(c) = RE_JP_EP.captures(&s) {
        p.episode = c[1].parse().ok();
        set_fraction(&mut p, c.get(2).map(|m| m.as_str()));
        title_end = Some(c.get(0).unwrap().start());
    } else if let Some(c) = RE_WORD_EP.captures(&s) {
        p.episode = c[1].parse().ok();
        let raw_frac = c.get(2);
        let frac = validated_fraction(&s, raw_frac);
        set_fraction(&mut p, frac);
        if frac.is_some() || raw_frac.is_none() {
            p.version = c.get(3).and_then(|m| m.as_str().parse().ok());
        }
        title_end = Some(c.get(0).unwrap().start());
    } else if let Some(c) = RE_HASH_EP.captures(&s) {
        p.episode = c[1].parse().ok();
        let raw_frac = c.get(2);
        let frac = validated_fraction(&s, raw_frac);
        set_fraction(&mut p, frac);
        if frac.is_some() || raw_frac.is_none() {
            p.version = c.get(3).and_then(|m| m.as_str().parse().ok());
        }
        title_end = Some(c.get(0).unwrap().start());
    } else if let Some(c) = RE_STAGE_EP.captures(&s) {
        p.episode = c[1].parse().ok();
        let raw_frac = c.get(2);
        let frac = validated_fraction(&s, raw_frac);
        set_fraction(&mut p, frac);
        if frac.is_some() || raw_frac.is_none() {
            p.version = c.get(3).and_then(|m| m.as_str().parse().ok());
        }
        title_end = Some(c.get(0).unwrap().start());
    }

    // Specials (OVA, SP, Movie...). Search only in the title part when an episode was found.
    let special_scope = &s[..title_end.unwrap_or(s.len())];
    let special_scope = if title_end.is_some() { special_scope } else { s.as_str() };
    if let Some(c) = RE_SPECIAL.captures(special_scope) {
        let kind = match c[1].to_ascii_lowercase().as_str() {
            "ova" | "oad" => SpecialKind::Ova,
            "ona" => SpecialKind::Ona,
            "movie" | "gekijouban" | "film" => SpecialKind::Movie,
            _ => SpecialKind::Special,
        };
        p.special = Some(kind);
        p.special_number = c.get(2).and_then(|m| m.as_str().parse().ok());
        if let Some(raw_frac) = c.get(3) {
            if !p.episode_fraction {
                if let Some(frac) = validated_fraction(special_scope, Some(raw_frac)) {
                    set_fraction(&mut p, Some(frac));
                    if p.episode_fraction && p.episode.is_none() {
                        p.episode = p.special_number;
                    }
                }
            }
        }
        if p.version.is_none() && (c.get(3).is_none() || p.episode_fraction) {
            p.version = c.get(4).and_then(|m| m.as_str().parse().ok());
        }
        let start = c.get(0).unwrap().start();
        // Title stops at the special marker ("Title OVA 2", "Title - SP1").
        title_end = Some(title_end.map_or(start, |e| e.min(start)));
        if p.special_number.is_none() && kind != SpecialKind::Movie {
            p.special_number = p.episode;
        }
    }

    if title_end.is_none() {
        if let Some(c) = RE_TRAILING_NUM.captures(&s) {
            let n: u32 = c[1].parse().unwrap_or(0);
            let digits = c[1].len();
            let before = &s[..c.get(0).unwrap().start()];
            let looks_like_year = digits == 4 && (1900..=2099).contains(&n);
            let raw_frac = c.get(2).map(|m| m.as_str());
            let valid_frac_or_int = match raw_frac {
                Some(raw) => canonical_fraction(raw).is_some(),
                None => true,
            };
            if (digits <= 3 || !before.trim().is_empty()) && !looks_like_year && valid_frac_or_int {
                p.episode = Some(n);
                set_fraction(&mut p, raw_frac);
                p.version = c.get(3).and_then(|m| m.as_str().parse().ok());
                title_end = Some(c.get(0).unwrap().start());
            }
        }
    }

    let raw_title = &s[..title_end.unwrap_or(s.len())];
    finish_title(&mut p, raw_title);
    p
}

/// Parse a folder name (series / batch folder). Never infers episodes from trailing numbers.
pub fn parse_folder(name: &str) -> Parsed {
    let mut p = Parsed::default();
    let s = normalise(name, &mut p);
    let mut end = s.len();
    // Batch ranges like "Title - 01-12" or "Title (01-24)" (brackets already removed)
    if let Some(m) = RE_BATCH_RANGE.find(&s) {
        end = m.start();
    }
    if let Some(c) = RE_SPECIAL.captures(&s[..end]) {
        let kind = match c[1].to_ascii_lowercase().as_str() {
            "ova" | "oad" => SpecialKind::Ova,
            "ona" => SpecialKind::Ona,
            "movie" | "gekijouban" | "film" => SpecialKind::Movie,
            _ => SpecialKind::Special,
        };
        p.special = Some(kind);
    }
    finish_title(&mut p, &s[..end]);
    p
}

/// Clean a video filename into a full searchable title (preserving movie/OVA subtitles
/// that `parse_filename` truncates at `Movie`/`OVA`), stripped of release group, brackets,
/// tech tags, CRCs, and generic `Movie N` labels.
pub fn clean_media_stem(filename: &str) -> String {
    let mut dummy = Parsed::default();
    let s = normalise(strip_extension(filename), &mut dummy);
    let no_movie = clean_title(&RE_MOVIE_LABEL.replace_all(&s, " "));
    let collapsed = clean_title(&no_movie.replace(" - - ", " - "));
    if collapsed.chars().count() >= 3 {
        collapsed
    } else {
        clean_title(&s)
    }
}

/// Folder names that hold specials / extras / movies inside a series folder (`dirs[1..]`).
/// Handles both bare names (`Extras`, `Specials`, `Movies`, `Openings & Endings`, `NCOP`)
/// and release-prefixed subfolders (`[Group] Show - Extras`, `[Group] Show Movies`,
/// `[Group] Show Openings & Endings`, `Movie 01 Extras`, `S1 Bonus`, `BD Menus`, `Other`).
pub fn classify_subfolder(name: &str) -> Option<SubfolderKind> {
    let mut s = name.trim().to_string();
    if let Some(c) = RE_GROUP.captures(&s) {
        s = s[c.get(0).unwrap().end()..].trim().to_string();
    }
    s = RE_BRACKETS.replace_all(&s, " ").to_string();
    let n = clean_title(&s).to_ascii_lowercase();
    if n.is_empty() {
        return None;
    }

    match n.as_str() {
        "specials" | "special" | "sp" | "sps" | "ova" | "ovas" | "oad" | "oads" | "season 0" | "season 00" | "s0"
        | "s00" => return Some(SubfolderKind::Specials),
        "movie" | "movies" | "film" | "films" | "gekijouban" | "theatrical" => {
            return Some(SubfolderKind::Movies);
        }
        "extras" | "extra" | "nc" | "ncop" | "nced" | "creditless" | "bonus" | "bonuses" | "menu" | "menus"
        | "pv" | "pvs" | "cm" | "cms" | "scans" | "scan" | "booklet" | "booklets" | "ost" | "soundtrack"
        | "soundtracks" | "cd" | "cds" | "featurettes" | "featurette" | "trailers" | "trailer" | "samples"
        | "sample" | "subs" | "subtitles" | "fonts" | "attachments" | "oped" | "op_ed" | "other" | "others"
        | "opening" | "openings" | "ending" | "endings" | "op" | "ops" | "ed" | "eds" | "openings & endings"
        | "openings and endings" | "op & ed" | "op and ed" | "op-ed" | "picture drama" | "picture dramas" => {
            return Some(SubfolderKind::Extras);
        }
        _ => {}
    }

    let tokens: Vec<&str> = n
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() >= 2 {
        let last2 = (tokens[tokens.len() - 2], tokens[tokens.len() - 1]);
        if matches!(
            last2,
            ("openings", "endings")
                | ("opening", "ending")
                | ("op", "ed")
                | ("ops", "eds")
                | ("ncop", "nced")
                | ("picture", "drama")
                | ("picture", "dramas")
        ) {
            return Some(SubfolderKind::Extras);
        }
    }
    if let Some(&last) = tokens.last() {
        if matches!(
            last,
            "extras"
                | "ncop"
                | "nced"
                | "creditless"
                | "bonus"
                | "bonuses"
                | "menus"
                | "trailers"
                | "featurettes"
                | "scans"
                | "booklets"
                | "soundtrack"
                | "soundtracks"
                | "oped"
                | "openings"
                | "endings"
        ) {
            return Some(SubfolderKind::Extras);
        }
        // Only treat singular `- extra` / `- menu` / `- trailer` as Extras when preceded by `-` or `movie`/`s1`
        if matches!(last, "extra" | "menu" | "trailer" | "ost") && (n.contains("- ") || tokens.len() <= 3) {
            let is_fate_extra = n.contains("fate") && n.contains("encore");
            if !is_fate_extra {
                return Some(SubfolderKind::Extras);
            }
        }
        if matches!(last, "movies" | "films") || (matches!(last, "movie" | "film") && (n.contains("- ") || tokens.len() <= 3)) {
            return Some(SubfolderKind::Movies);
        }
        if matches!(last, "specials" | "ovas" | "oads") || (matches!(last, "ova" | "oad") && n.contains("- ")) {
            return Some(SubfolderKind::Specials);
        }
    }

    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubfolderKind {
    Specials,
    Extras,
    Movies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraKind {
    Opening,
    Ending,
    Trailer,
    Pv,
    Bonus,
    Other,
}

re!(RE_NCOP_NUM, r"(?i)(?:nc\s?op|op)\s*(\d+)");
re!(RE_NCED_NUM, r"(?i)(?:nc\s?ed|ed)\s*(\d+)");
re!(RE_TRAILER_NUM, r"(?i)(?:trailer|teaser|preview)\s*(\d+)");
re!(RE_PV_NUM, r"(?i)(?:pv|cm)\s*(\d+)");

pub fn classify_extra(filename: &str) -> (ExtraKind, String) {
    let lower = filename.to_ascii_lowercase();
    if lower.contains("ncop")
        || lower.contains("nc op")
        || lower.contains("creditless op")
        || lower.contains("clean op")
        || lower.contains("opening")
    {
        let num = RE_NCOP_NUM.captures(filename).and_then(|c| c.get(1)).map(|m| m.as_str());
        let label = match num {
            Some(n) => format!("Opening {n} (Creditless)"),
            None => "Opening (Creditless)".to_string(),
        };
        (ExtraKind::Opening, label)
    } else if lower.contains("nced")
        || lower.contains("nc ed")
        || lower.contains("creditless ed")
        || lower.contains("clean ed")
        || lower.contains("ending")
    {
        let num = RE_NCED_NUM.captures(filename).and_then(|c| c.get(1)).map(|m| m.as_str());
        let label = match num {
            Some(n) => format!("Ending {n} (Creditless)"),
            None => "Ending (Creditless)".to_string(),
        };
        (ExtraKind::Ending, label)
    } else if lower.contains("trailer") || lower.contains("teaser") || lower.contains("preview") {
        let num = RE_TRAILER_NUM.captures(filename).and_then(|c| c.get(1)).map(|m| m.as_str());
        let label = match num {
            Some(n) => format!("Trailer {n}"),
            None => "Trailer".to_string(),
        };
        (ExtraKind::Trailer, label)
    } else if lower.contains("pv") || lower.contains("cm") {
        let num = RE_PV_NUM.captures(filename).and_then(|c| c.get(1)).map(|m| m.as_str());
        let label = match num {
            Some(n) => format!("Promo {n}"),
            None => "Promotional Video".to_string(),
        };
        (ExtraKind::Pv, label)
    } else if lower.contains("bonus")
        || lower.contains("making")
        || lower.contains("interview")
        || lower.contains("featurette")
    {
        (ExtraKind::Bonus, "Bonus Feature".to_string())
    } else {
        let stem = std::path::Path::new(filename)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| filename.to_string());
        (ExtraKind::Other, stem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(name: &str) -> (String, Option<u32>, Option<u32>) {
        let p = parse_filename(name);
        (p.title, p.season, p.episode)
    }

    #[test]
    fn standard_release_style() {
        assert_eq!(
            ep("[ReleaseGroup] Sousou no Frieren - 05 (1080p) [ABCD1234].mkv"),
            ("Sousou no Frieren".into(), None, Some(5))
        );
        let p = parse_filename("[ReleaseGroup] Sousou no Frieren - 05 (1080p) [ABCD1234].mkv");
        assert_eq!(p.group.as_deref(), Some("ReleaseGroup"));
    }

    #[test]
    fn sxxeyy_with_tech() {
        assert_eq!(
            ep("[SomeGroup] Mushoku Tensei S02E13 1080p HEVC.mkv"),
            ("Mushoku Tensei".into(), Some(2), Some(13))
        );
    }

    #[test]
    fn scene_style() {
        let p = parse_filename("Frieren.Beyond.Journeys.End.S01E03.1080p.WEB.H264-SCENEGRP.mkv");
        assert_eq!(p.title, "Frieren Beyond Journeys End");
        assert_eq!(p.season, Some(1));
        assert_eq!(p.episode, Some(3));
        assert_eq!(p.group.as_deref(), Some("SCENEGRP"));
    }

    #[test]
    fn version_suffix() {
        let p = parse_filename("[StudioGroup] Bocchi the Rock! - 07v2 [1080p][Multiple Subtitle].mkv");
        assert_eq!(p.title, "Bocchi the Rock!");
        assert_eq!(p.episode, Some(7));
        assert_eq!(p.version, Some(2));
    }

    #[test]
    fn simple_episode_word() {
        assert_eq!(ep("Episode 01.mkv"), ("".into(), None, Some(1)));
        assert_eq!(ep("Frieren Episode 12.mp4"), ("Frieren".into(), None, Some(12)));
        assert_eq!(ep("Frieren - Ep 12.mp4"), ("Frieren".into(), None, Some(12)));
    }

    #[test]
    fn trailing_number() {
        assert_eq!(ep("Bocchi the Rock 03.mkv"), ("Bocchi the Rock".into(), None, Some(3)));
        assert_eq!(ep("03.mkv"), ("".into(), None, Some(3)));
        assert_eq!(ep("Frieren 1999.mkv"), ("Frieren".into(), None, None));
    }

    #[test]
    fn season_in_title() {
        assert_eq!(
            ep("[EncoderGroup] Mushoku Tensei Season 2 - 05 [1080p][HEVC x265 10bit][Multi-Subs].mkv"),
            ("Mushoku Tensei".into(), Some(2), Some(5))
        );
        assert_eq!(
            ep("[ReleaseGroup] Kaguya-sama wa Kokurasetai S2 - 03 (1080p).mkv"),
            ("Kaguya-sama wa Kokurasetai".into(), Some(2), Some(3))
        );
        assert_eq!(
            ep("[Group] Shingeki no Kyojin 3rd Season - 10 [720p].mkv"),
            ("Shingeki no Kyojin".into(), Some(3), Some(10))
        );
        assert_eq!(
            ep("[Group] Overlord Second Season - 01.mkv"),
            ("Overlord".into(), Some(2), Some(1))
        );
    }

    #[test]
    fn part_marker() {
        let p = parse_filename("[Group] Mushoku Tensei Part 2 - 03 [1080p].mkv");
        assert_eq!(p.title, "Mushoku Tensei");
        assert_eq!(p.part, Some(2));
        assert_eq!(p.episode, Some(3));
        assert_eq!(p.title_full, "Mushoku Tensei Part 2");
    }

    #[test]
    fn titles_with_numbers() {
        assert_eq!(ep("[Group] 86 - 05 [1080p].mkv"), ("86".into(), None, Some(5)));
        assert_eq!(ep("[Group] Mob Psycho 100 - 11 [1080p].mkv"), ("Mob Psycho 100".into(), None, Some(11)));
        assert_eq!(ep("[Group] Steins;Gate 0 - 04 [BD 1080p].mkv"), ("Steins;Gate 0".into(), None, Some(4)));
    }

    #[test]
    fn year_in_brackets() {
        let p = parse_filename("[Group] Hunter x Hunter (2011) - 148 [1080p].mkv");
        assert_eq!(p.title, "Hunter x Hunter");
        assert_eq!(p.year, Some(2011));
        assert_eq!(p.episode, Some(148));
    }

    #[test]
    fn specials() {
        let p = parse_filename("[Group] Mushoku Tensei OVA [1080p].mkv");
        assert_eq!(p.title, "Mushoku Tensei");
        assert_eq!(p.special, Some(SpecialKind::Ova));

        let p = parse_filename("[Group] Bocchi the Rock! - SP1 [1080p].mkv");
        assert_eq!(p.title, "Bocchi the Rock!");
        assert_eq!(p.special, Some(SpecialKind::Special));
        assert_eq!(p.special_number, Some(1));

        let p = parse_filename("[Group] Re Zero OVA - 02 [1080p].mkv");
        assert_eq!(p.title, "Re Zero");
        assert_eq!(p.special, Some(SpecialKind::Ova));
        assert_eq!(p.special_number, Some(2));
    }

    #[test]
    fn movies() {
        let p = parse_filename("[Group] Kimi no Na wa. (2016) [BD 1080p HEVC FLAC].mkv");
        assert_eq!(p.title, "Kimi no Na wa");
        assert_eq!(p.year, Some(2016));
        assert_eq!(p.episode, None);

        let p = parse_filename("Suzume.2022.1080p.BluRay.x264-GRP.mkv");
        assert_eq!(p.title, "Suzume");
        assert_eq!(p.year, Some(2022));
        assert_eq!(p.episode, None);

        let p = parse_filename("[Group] Kimetsu no Yaiba Movie - Mugen Ressha-hen [1080p].mkv");
        assert_eq!(p.title, "Kimetsu no Yaiba");
        assert_eq!(p.special, Some(SpecialKind::Movie));
    }

    #[test]
    fn extras() {
        assert!(parse_filename("[Group] Frieren - NCOP1 [1080p].mkv").extra);
        assert!(parse_filename("[Group] Frieren - NCED [1080p].mkv").extra);
        assert!(parse_filename("[Group] Frieren [Menu01].mkv").extra);
        assert!(!parse_filename("[Group] Frieren - 01 [1080p].mkv").extra);
    }

    #[test]
    fn fractional_episode() {
        let p = parse_filename("[Group] Re Zero - 12.5 [1080p].mkv");
        assert_eq!(p.episode, Some(12));
        assert!(p.episode_fraction);
        assert_eq!(p.fraction_digit, Some(5));
    }

    #[test]
    fn underscores() {
        assert_eq!(
            ep("[Group]_Toradora!_-_05_[720p][ABCDEF12].mkv"),
            ("Toradora!".into(), None, Some(5))
        );
    }

    #[test]
    fn japanese_episode() {
        assert_eq!(ep("葬送のフリーレン 第05話.mp4"), ("葬送のフリーレン".into(), None, Some(5)));
    }

    #[test]
    fn folders() {
        let p = parse_folder("[EncoderGroup] Mushoku Tensei S2 [1080p][HEVC x265 10bit][Batch]");
        assert_eq!(p.title, "Mushoku Tensei");
        assert_eq!(p.season, Some(2));

        let p = parse_folder("Mob Psycho 100");
        assert_eq!(p.title, "Mob Psycho 100");
        assert_eq!(p.episode, None);

        let p = parse_folder("Frieren");
        assert_eq!(p.title, "Frieren");

        let p = parse_folder("[Group] Bocchi the Rock! (01-12) [BD 1080p]");
        assert_eq!(p.title, "Bocchi the Rock!");

        let p = parse_folder("Re Zero - Season 2");
        assert_eq!(p.title, "Re Zero");
        assert_eq!(p.season, Some(2));

        let p = parse_folder("Hunter x Hunter (2011)");
        assert_eq!(p.title, "Hunter x Hunter");
        assert_eq!(p.year, Some(2011));
    }

    #[test]
    fn subfolders() {
        assert_eq!(classify_subfolder("Specials"), Some(SubfolderKind::Specials));
        assert_eq!(classify_subfolder("Extras"), Some(SubfolderKind::Extras));
        assert_eq!(classify_subfolder("[StudioEncode] Show Title - Extras"), Some(SubfolderKind::Extras));
        assert_eq!(classify_subfolder("Movie 01 Extras"), Some(SubfolderKind::Extras));
        assert_eq!(classify_subfolder("Other"), Some(SubfolderKind::Extras));
        assert_eq!(classify_subfolder("[StudioEncode] Show Title - S2 - Second Season"), None);
        assert_eq!(classify_subfolder("[StudioEncode] Show Title - Movies"), Some(SubfolderKind::Movies));
        assert_eq!(classify_subfolder("[StudioEncode] Code Geass Movies"), Some(SubfolderKind::Movies));
        assert_eq!(classify_subfolder("[StudioEncode] Code Geass Openings & Endings"), Some(SubfolderKind::Extras));
        assert_eq!(classify_subfolder("[StudioEncode] Code Geass OVAs"), Some(SubfolderKind::Specials));
        assert_eq!(classify_subfolder("[StudioEncode] Code Geass Extras"), Some(SubfolderKind::Extras));
        assert_eq!(classify_subfolder("[StudioEncode] Code Geass S1"), None);
        assert_eq!(classify_subfolder("Season 2"), None);

        let stage_ep = parse_filename("[StudioEncode] Code Geass - Stage 01 - The Day a New Demon Was Born [1080p].mkv");
        assert_eq!(stage_ep.title, "Code Geass");
        assert_eq!(stage_ep.episode, Some(1));
        let turn_ep = parse_filename("[StudioEncode] Code Geass R2 - Turn 05 - Knight of Rounds [1080p].mkv");
        assert_eq!(turn_ep.episode, Some(5));
        let frac_sxxeyy = parse_filename("[StudioEncode] Code Geass - S01E08.5 [1080p].mkv");
        assert_eq!(frac_sxxeyy.season, Some(1));
        assert_eq!(frac_sxxeyy.episode, Some(8));
        assert!(frac_sxxeyy.episode_fraction);

        assert_eq!(
            clean_media_stem("[StudioEncode] Code Geass - Movie 01 - Initiation [BD 1080p].mkv"),
            "Code Geass - Initiation"
        );

        let op = parse_filename("[StudioEncode] Show Title S1 - Opening (DC).mkv");
        assert!(op.extra);
        let ed = parse_filename("[StudioEncode] Show Title S2 - Ending.mkv");
        assert!(ed.extra);
    }

    #[test]
    fn roman_numeral_seasons_and_macrons() {
        assert_eq!(
            ep("[ReleaseGroup] Overlord IV - 01 (1080p).mkv"),
            ("Overlord".into(), Some(4), Some(1))
        );
        assert_eq!(
            ep("[Group] Mob Psycho 100 II - 05 [1080p].mkv"),
            ("Mob Psycho 100".into(), Some(2), Some(5))
        );
        assert_eq!(fold_macrons("Sōsō no Frieren: Yūsha Āīūēō"), "Soso no Frieren: Yusha Aiueo");
    }

    #[test]
    fn scene_and_multiformat_fractional_episodes_are_preserved() {
        let cases = [
            ("Show.S01E12.5.1080p.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show.S01E12.5v2.mkv", Some(1), 12, "12.5", Some(5), Some(2)),
            ("Show.S01E12.25v2.mkv", Some(1), 12, "12.25", None, Some(2)),
            ("Show S01E12.25.mkv", Some(1), 12, "12.25", None, None),
            ("Show.S01E12.25.1080p.mkv", Some(1), 12, "12.25", None, None),
            ("Show.S01E12.50.1080p.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show.S01E12.05.1080p.mkv", Some(1), 12, "12.05", None, None),
            ("Show.S01E12.5.2024.1080p.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show.S01E12.5.24fps.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show.S01E12.25.24fps.mkv", Some(1), 12, "12.25", None, None),
            ("Show.S01E12.5.60fps.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show.S01E12.5.23.976fps.1080p.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show.S01E12.5.5.1.24fps.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show.S01E12.5.5.1.1080p.H.264-GRP.mkv", Some(1), 12, "12.5", Some(5), None),
            ("[Group] Show - 12.5.24fps.mkv", None, 12, "12.5", Some(5), None),
            ("Show EP12.5.mkv", None, 12, "12.5", Some(5), None),
            ("Show EP12.25.mkv", None, 12, "12.25", None, None),
            ("Show.EP12.5.1080p.mkv", None, 12, "12.5", Some(5), None),
            ("Show.EP.12.5.1080p.mkv", None, 12, "12.5", Some(5), None),
            ("Show 1x12.5.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show 1x12.25v2.mkv", Some(1), 12, "12.25", None, Some(2)),
            ("Show.1x12.5.1080p.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show 第12.5話.mkv", None, 12, "12.5", Some(5), None),
            ("Show 第12.25話.mkv", None, 12, "12.25", None, None),
            ("Show.第12.5話.1080p.mkv", None, 12, "12.5", Some(5), None),
            ("Show S01 - 12.5.mkv", Some(1), 12, "12.5", Some(5), None),
            ("Show S02 - 12.25v2.mkv", Some(2), 12, "12.25", None, Some(2)),
            ("[Group] Show - 12.25.mkv", None, 12, "12.25", None, None),
            ("[Group] Show - 12.25v2 [1080p].mkv", None, 12, "12.25", None, Some(2)),
            ("Show - 12.25.1080p.mkv", None, 12, "12.25", None, None),
            ("Show.S01E12.25.5.1.mkv", Some(1), 12, "12.25", None, None),
            ("Show.S01E05.1.mkv", Some(1), 5, "5.1", Some(1), None),
            ("Show #12.5.mkv", None, 12, "12.5", Some(5), None),
            ("Show OVA 12.5.mkv", None, 12, "12.5", Some(5), None),
            ("Show.OVA.12.5.1080p.mkv", None, 12, "12.5", Some(5), None),
            ("Show - 5.1.mkv", None, 5, "5.1", Some(1), None),
        ];
        for (name, season, ep_num, key, legacy_digit, version) in cases {
            let p = parse_filename(name);
            assert_eq!(p.title, "Show", "{name}: {p:?}");
            assert_eq!(p.season, season, "{name}: {p:?}");
            assert_eq!(p.episode, Some(ep_num), "{name}: {p:?}");
            assert!(p.episode_fraction, "{name}: expected episode_fraction = true, got {p:?}");
            assert_eq!(p.fraction_digit, legacy_digit, "{name}: {p:?}");
            assert_eq!(p.canonical_episode_key().as_deref(), Some(key), "{name}: {p:?}");
            assert_eq!(p.version, version, "{name}: {p:?}");
        }

        // Neighboring integer episode stays a regular whole episode.
        let regular = parse_filename("Show.S01E12.1080p.mkv");
        assert_eq!(regular.season, Some(1));
        assert_eq!(regular.episode, Some(12));
        assert!(!regular.episode_fraction);
        assert_eq!(regular.fraction_digit, None);
        assert_eq!(regular.episode_fraction_part, None);
        assert_eq!(regular.canonical_episode_key().as_deref(), Some("12"));

        // Zero fraction collapses to regular whole episode.
        let zero_frac = parse_filename("Show.S01E12.0.1080p.mkv");
        assert_eq!(zero_frac.episode, Some(12));
        assert!(!zero_frac.episode_fraction);
        assert_eq!(zero_frac.canonical_episode_key().as_deref(), Some("12"));

        // Legacy cached JSON deserializes cleanly with both single-digit and boolean-only shapes.
        let legacy_digit: Parsed = serde_json::from_str(
            r#"{"title":"Show","title_full":"Show","season":1,"part":null,"episode":12,"episode_end":null,"episode_fraction":true,"fraction_digit":5,"special":null,"special_number":null,"extra":false,"year":null,"group":null,"version":null}"#,
        ).unwrap();
        assert_eq!(legacy_digit.fraction_part().as_deref(), Some("5"));
        assert_eq!(legacy_digit.canonical_episode_key().as_deref(), Some("12.5"));

        let legacy_bool: Parsed = serde_json::from_str(
            r#"{"title":"Show","title_full":"Show","season":1,"part":null,"episode":12,"episode_end":null,"episode_fraction":true,"special":null,"special_number":null,"extra":false,"year":null,"group":null,"version":null}"#,
        ).unwrap();
        assert_eq!(legacy_bool.fraction_part(), None);
        assert_eq!(legacy_bool.canonical_episode_key(), None);
    }

    #[test]
    fn release_metadata_does_not_create_false_fractions() {
        for name in [
            "Show.S01E01.23.976fps.mkv",
            "Show.S01E01.23.98fps.mkv",
            "Show.S01E01.29.97fps.mkv",
            "Show.S01E01.59.94fps.mkv",
            "Show.S01E01.24fps.mkv",
            "Show.S01E01.5.1.mkv",
            "Show.S01E01.5.1.24fps.mkv",
            "Show.S01E01.2.0.mkv",
            "Show.S01E01.2.0.24fps.mkv",
            "Show.S01E01.7.1.mkv",
            "Show.S01E01.AAC2.0.mkv",
            "Show.S01E01.DDP5.1.mkv",
            "Show.S01E01.H.264.mkv",
            "Show.S01E01.1080p.mkv",
            "Show.S01E01.2024.1080p.mkv",
            "Show.S01E01.23.976fps.DDP5.1.H.264-GRP.mkv",
            "Show S01E01.23.976fps.mkv",
            "Show S01E01.29.97fps.mkv",
            "Show S01E01.24fps.mkv",
            "Show S01E01.5.1.mkv",
            "Show S01E01.AAC2.0.mkv",
            "Show S01E01.DDP5.1.mkv",
            "Show S01E01.H.264.mkv",
            "Show S01E01.2024.1080p.mkv",
        ] {
            let p = parse_filename(name);
            assert_eq!(p.title, "Show", "{name}: {p:?}");
            assert_eq!(p.season, Some(1), "{name}: {p:?}");
            assert_eq!(p.episode, Some(1), "{name}: {p:?}");
            assert!(!p.episode_fraction, "{name}: false fraction in {p:?}");
            assert_eq!(p.fraction_digit, None, "{name}: {p:?}");
            assert_eq!(p.episode_fraction_part, None, "{name}: {p:?}");
            assert_eq!(p.canonical_episode_key().as_deref(), Some("1"), "{name}: {p:?}");
        }

        let v2 = parse_filename("Show.S01E01v2.mkv");
        assert_eq!(v2.title, "Show");
        assert_eq!(v2.season, Some(1));
        assert_eq!(v2.episode, Some(1));
        assert_eq!(v2.version, Some(2));
        assert!(!v2.episode_fraction);
        assert_eq!(v2.canonical_episode_key().as_deref(), Some("1"));

        // Integer FPS directly after a dash-separated episode must not consume the episode number.
        let dash_fps = parse_filename("[Group] Show - 12.24fps.mkv");
        assert_eq!(dash_fps.group.as_deref(), Some("Group"));
        assert_eq!(dash_fps.title, "Show");
        assert_eq!(dash_fps.episode, Some(12));
        assert!(!dash_fps.episode_fraction);
        assert_eq!(dash_fps.canonical_episode_key().as_deref(), Some("12"));

        let ova_year = parse_filename("Show.OVA.2024.1080p.mkv");
        assert_eq!(ova_year.title, "Show");
        assert_eq!(ova_year.special, Some(SpecialKind::Ova));
        assert_eq!(ova_year.episode, None);
        assert_eq!(ova_year.special_number, None);
        assert!(!ova_year.episode_fraction);
        assert_eq!(ova_year.canonical_episode_key(), None);

        // Season/title digits before an episode in scene style never turn into fake decimals.
        let s2_ep = parse_filename("Show.S2.05.1080p.mkv");
        assert_eq!(s2_ep.season, Some(2));
        assert_eq!(s2_ep.episode, Some(5));
        assert!(!s2_ep.episode_fraction);

        let mob = parse_filename("Mob.Psycho.100.05.1080p.mkv");
        assert_eq!(mob.title, "Mob Psycho 100");
        assert_eq!(mob.episode, Some(5));
        assert!(!mob.episode_fraction);

        // Movie title version number stays untouched.
        let eva = parse_filename("Evangelion 2.0 You Can Not Advance.mkv");
        assert_eq!(eva.title, "Evangelion 2.0 You Can Not Advance");
        assert_eq!(eva.episode, None);
        assert!(!eva.episode_fraction);
    }
}
