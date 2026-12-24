use super::*;

// ---------------------------------------------------------------------------
// 1. Smart Subtitle Matcher (Port of Jellyfin Anime Subtitle Renamer v3)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSubtitleFile {
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub lang: Option<String>,
    pub cc: bool,
    pub ext: String,
}

pub fn is_subtitle_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUB_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Detect CC / SDH strictly in delimiter/tag positions (`[cc]`, `(cc)`, `.cc.`, `_cc`, `[sdh]`, `.sdh.`),
/// never inside normal words like "success" or "acclaim".
pub fn detect_cc_tag(stem: &str) -> bool {
    static RE_CC: OnceLock<Regex> = OnceLock::new();
    let re = RE_CC
        .get_or_init(|| Regex::new(r"(?i)(?:[\[\(\._\-\s](?:cc|sdh)(?:[\]\)\._\-\s]|$))").unwrap());
    re.is_match(stem)
}

/// Detect subtitle language code from filename tags/tokens (`ja`, `en`, `zh`, `ko`, `de`, `fr`, `es`).
pub fn detect_sub_language(stem: &str) -> Option<String> {
    if stem.contains("日本語") || stem.contains("日文") {
        return Some("ja".to_string());
    }
    if stem.contains("简体")
        || stem.contains("繁體")
        || stem.contains("繁体")
        || stem.contains("中字")
    {
        return Some("zh".to_string());
    }
    static RE_TOKEN: OnceLock<Regex> = OnceLock::new();
    let re = RE_TOKEN.get_or_init(|| Regex::new(r"[\[\(\]\)\._\-\s]+").unwrap());

    // Inspect tokens from right to left (language tags almost always sit near the end of the stem).
    let tokens: Vec<String> = re
        .split(stem)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();

    for tok in tokens.iter().rev() {
        let clean = tok.trim_end_matches("cc").trim_end_matches("sdh");
        let check = if clean.is_empty() {
            tok.as_str()
        } else {
            clean
        };
        match check {
            "ja" | "jpn" | "jp" | "jap" | "japanese" => return Some("ja".to_string()),
            "en" | "eng" | "english" => return Some("en".to_string()),
            "zh" | "chs" | "cht" | "chi" | "zho" | "sc" | "tc" | "zh-hans" | "zh-hant" => {
                return Some("zh".to_string())
            }
            "ko" | "kor" | "korean" => return Some("ko".to_string()),
            "de" | "ger" | "deu" | "german" => return Some("de".to_string()),
            "fr" | "fre" | "fra" | "french" => return Some("fr".to_string()),
            "es" | "spa" | "spanish" => return Some("es".to_string()),
            _ => {}
        }
    }
    None
}

// Share explicit bonus detection between the library preview and Jimaku.
// A leading [SP] is a release group. A later [SP] is an episode marker.
pub(super) fn bonus_marker(stem: &str) -> Option<&str> {
    static BONUS: OnceLock<Regex> = OnceLock::new();
    let re = BONUS.get_or_init(|| Regex::new(
        r"(?i)(?:^|[\s._\-\[(])(?:ova|oad|sp|special)[\s._\-\x{2013}\x{2014}]*(\d{1,3}(?:\.\d{1,2})?)(?:v\d+)?(?:$|[\s._\-\[\]()])|[\[(](?:ova|oad|special|sp)[\])]"
    ).unwrap());
    let trimmed = stem.trim_start();
    let stem = if trimmed.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("[sp]")) {
        &trimmed[4..]
    } else { trimmed };
    let captures = re.captures(stem)?;
    Some(captures.get(1).map_or("", |m| m.as_str()))
}

/// Extract `(season, episode)` from any anime subtitle filename:
/// - `S01E01`, `S02E25` (including absolute `S02E25` which resolves via Kura's episode map)
/// - `1x08`
/// - `EP08`, `E08`, `Ep. 08`
/// - `#08` (e.g. `Azumanga Daioh #08`)
/// - `第08話`, `08話`
/// - `Show - 08`, `Show – 12 END` (guarded so `- 1080p` is never parsed as ep 1080)
/// - `[08]`
/// - bare `25.srt` / `25.ja.srt` / `01.ja[cc].ass`
pub fn extract_sub_episode(stem: &str) -> (Option<i64>, Option<i64>) {
    if bonus_marker(stem).is_some() {
        return (None, None);
    }

    let is_fractional_tail = |after: &str| -> bool {
        // Short decimal fractions denote recaps. Dot-separated
        // resolution and bit-depth tags are part of the release name.
        static FRACTION: OnceLock<Regex> = OnceLock::new();
        FRACTION.get_or_init(|| Regex::new(r"(?i)^\.\d{1,2}(?:v\d+)?(?:$|[\s._\-\[\]()])").unwrap())
            .is_match(after)
    };

    static RE_SXXEXX: OnceLock<Regex> = OnceLock::new();
    static RE_NXN: OnceLock<Regex> = OnceLock::new();
    static RE_EP: OnceLock<Regex> = OnceLock::new();
    static RE_HASH: OnceLock<Regex> = OnceLock::new();
    static RE_KANJI: OnceLock<Regex> = OnceLock::new();
    static RE_DASH: OnceLock<Regex> = OnceLock::new();
    static RE_BRACKET: OnceLock<Regex> = OnceLock::new();
    static RE_BARE: OnceLock<Regex> = OnceLock::new();

    // 1. S01E01 / S02E25
    let re_sxxexx = RE_SXXEXX.get_or_init(|| {
        Regex::new(
            r"(?i)(?:^|[\s._\-\[\(])S(\d{1,2})[\s._\-]*E(\d{1,4})(?:v\d)?(?:\b|[\s._\-\]\)]|$)",
        )
        .unwrap()
    });
    if let Some(c) = re_sxxexx.captures(stem) {
        if is_fractional_tail(&stem[c.get(2).unwrap().end()..]) {
            return (None, None);
        }
        let s = c[1].parse::<i64>().ok();
        let e = c[2].parse::<i64>().ok();
        return (s, e);
    }

    // 2. 1x08
    let re_nxn = RE_NXN.get_or_init(|| Regex::new(r"(?i)\b(\d{1,2})x(\d{1,4})(?:v\d)?\b").unwrap());
    if let Some(c) = re_nxn.captures(stem) {
        if is_fractional_tail(&stem[c.get(2).unwrap().end()..]) {
            return (None, None);
        }
        let s = c[1].parse::<i64>().ok();
        let e = c[2].parse::<i64>().ok();
        return (s, e);
    }

    // 3. E08 / EP08 / Episode 08
    let re_ep = RE_EP.get_or_init(|| {
        Regex::new(
            r"(?i)(?:^|[\s._\-\[\(])(?:episode|ep|e)\.?\s*0*(\d{1,4})(?:v\d)?(?:\b|[\s._\-\]\)]|$)",
        )
        .unwrap()
    });
    if let Some(c) = re_ep.captures(stem) {
        if is_fractional_tail(&stem[c.get(1).unwrap().end()..]) {
            return (None, None);
        }
        if let Ok(ep) = c[1].parse::<i64>() {
            return (None, Some(ep));
        }
    }

    // 4. #08 (e.g. Azumanga Daioh #08)
    let re_hash = RE_HASH
        .get_or_init(|| Regex::new(r"#\s*0*(\d{1,4})(?:v\d)?(?:\b|[\s._\-\]\)]|$)").unwrap());
    if let Some(c) = re_hash.captures(stem) {
        if is_fractional_tail(&stem[c.get(1).unwrap().end()..]) {
            return (None, None);
        }
        if let Ok(ep) = c[1].parse::<i64>() {
            return (None, Some(ep));
        }
    }

    // 5. 第08話 / 08話 / 第08集 (never round fractional recaps like 第12.5話 down to 12)
    let re_kanji =
        RE_KANJI.get_or_init(|| Regex::new(r"第?\s*0*(\d{1,4})(\.\d{1,2})?\s*[話话集화]").unwrap());
    if let Some(c) = re_kanji.captures(stem) {
        if c.get(2).is_some() {
            return (None, None);
        }
        if let Ok(ep) = c[1].parse::<i64>() {
            return (None, Some(ep));
        }
    }

    // 6. Dash pattern: "Show - 01", "Show - 12 END"
    // Must not read "- 1080p", "- 720p", "- 264", "- 5.1", or "- 12.5" recaps as integer episode numbers.
    let re_dash = RE_DASH.get_or_init(|| {
        Regex::new(r"[\s._][\-–—][\s._]*0*(\d{1,4})(?:v\d)?(?:\s*(?:END|FIN))?(?:[\s._\-\[\(]|$)")
            .unwrap()
    });
    for c in re_dash.captures_iter(stem) {
        let m = c.get(1).unwrap();
        let after = &stem[m.end()..];
        if is_fractional_tail(after) {
            continue;
        }
        let next_char = after.chars().next().map(|ch| ch.to_ascii_lowercase());
        if matches!(next_char, Some('p' | 'i' | 'k' | 'b' | 'f')) {
            continue;
        }
        if let Ok(ep) = m.as_str().parse::<i64>() {
            if !matches!(ep, 264 | 265 | 480 | 576 | 720 | 1080 | 1440 | 2160)
                && !(1970..=2099).contains(&ep)
            {
                return (None, Some(ep));
            }
        }
    }

    // 7. Bracketed number: [08]
    let re_bracket =
        RE_BRACKET.get_or_init(|| Regex::new(r"\[\s*0*(\d{1,4})(?:v\d)?\s*\]").unwrap());
    for c in re_bracket.captures_iter(stem) {
        if let Ok(ep) = c[1].parse::<i64>() {
            if !matches!(ep, 264 | 265 | 480 | 576 | 720 | 1080 | 1440 | 2160)
                && !(1970..=2099).contains(&ep)
            {
                return (None, Some(ep));
            }
        }
    }

    // 8. Bare number filename: "25", "25.ja", "01.ja[cc]" (never "12.5.jpn")
    let re_bare = RE_BARE.get_or_init(|| {
        Regex::new(r"^\s*0*(\d{1,4})(?:v\d)?(?:[\.\s_\-\[\(][a-zA-Z\[\]\(\)\._\-]*)?$").unwrap()
    });
    if let Some(c) = re_bare.captures(stem) {
        if is_fractional_tail(&stem[c.get(1).unwrap().end()..]) {
            return (None, None);
        }
        if let Ok(ep) = c[1].parse::<i64>() {
            return (None, Some(ep));
        }
    }

    (None, None)
}

pub fn parse_subtitle_filename(file_name: &str) -> Option<ParsedSubtitleFile> {
    let p = Path::new(file_name);
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    if !SUB_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let stem = p.file_stem()?.to_str()?;
    let (season, episode) = extract_sub_episode(stem);
    let cc = detect_cc_tag(stem);
    let lang = detect_sub_language(stem);
    Some(ParsedSubtitleFile {
        season,
        episode,
        lang,
        cc,
        ext,
    })
}

#[derive(Debug, Clone)]
pub struct KnownEpisodeTarget {
    pub ep_key: String,
    pub number: i64,
    pub tvdb_season: Option<i64>,
    pub tvdb_episode: Option<i64>,
    pub absolute_number: Option<i64>,
    pub video_path: String,
}

/// Resolve a parsed subtitle `(season, episode)` against the series' known episodes.
/// Explicit season metadata takes precedence over direct and absolute numbering.
/// Final fallback: Franchise prequel offset fallback (`ep - prequel_total_episodes`)
pub fn resolve_episode_target<'a>(
    parsed_season: Option<i64>,
    parsed_ep: i64,
    targets: &'a [KnownEpisodeTarget],
    prequel_offset: i64,
) -> Result<(&'a KnownEpisodeTarget, Option<String>), String> {
    // Explicit season metadata takes priority over local numbering.
    if let Some(s) = parsed_season {
        let by_tvdb: Vec<&KnownEpisodeTarget> = targets
            .iter()
            .filter(|t| t.tvdb_season == Some(s) && t.tvdb_episode == Some(parsed_ep))
            .collect();
        if by_tvdb.len() > 1 {
            return Err(format!("Ambiguous S{s:02}E{parsed_ep:02}"));
        }
        if by_tvdb.len() == 1 {
            let t = by_tvdb[0];
            let note = Some(format!("S{s:02}E{parsed_ep:02} → Ep {}", t.number));
            return Ok((t, note));
        }
    }

    // A standalone special may have an explicit TVDB season-zero mapping.
    // Never let an unmapped bonus fall through to regular or absolute numbers.
    if parsed_season == Some(0) {
        return Err("Season zero requires an exact mapping or special selection".into());
    }

    let compatible = targets.iter().filter(|t| {
        parsed_season.is_none() || t.tvdb_season.is_none() || parsed_season == t.tvdb_season
    });
    // 1. Check exact match on `absolute_number` first if `parsed_ep` is beyond max regular episode number
    let max_reg = compatible.clone().map(|t| t.number).max().unwrap_or(0);

    if parsed_ep <= max_reg {
        let direct: Vec<&KnownEpisodeTarget> =
            compatible.clone().filter(|t| t.number == parsed_ep).collect();
        if direct.len() == 1 {
            return Ok((direct[0], None));
        } else if direct.len() > 1 {
            return Err(format!("Ambiguous episode {parsed_ep}"));
        }
    }

    // 2. Match via ani.zip `absolute_number`
    let by_abs: Vec<&KnownEpisodeTarget> = compatible.clone()
        .filter(|t| t.absolute_number == Some(parsed_ep))
        .collect();
    if by_abs.len() == 1 {
        let t = by_abs[0];
        let note = if t.number != parsed_ep {
            Some(format!("Absolute #{parsed_ep} → Ep {}", t.number))
        } else {
            None
        };
        return Ok((t, note));
    }

    // 4. Match via prequel episode offset (e.g. Season 1 had 24 episodes, so S02E25 -> Ep 1)
    if prequel_offset > 0 && parsed_ep > prequel_offset {
        let rel = parsed_ep - prequel_offset;
        let by_rel: Vec<&KnownEpisodeTarget> = compatible.clone().filter(|t| t.number == rel).collect();
        if by_rel.len() == 1 {
            let t = by_rel[0];
            return Ok((
                t,
                Some(format!(
                    "Absolute #{parsed_ep} (−{prequel_offset}) → Ep {}",
                    t.number
                )),
            ));
        }
    }

    if prequel_offset > 0 && parsed_ep <= prequel_offset {
        return Err(format!(
            "Absolute episode #{parsed_ep} belongs to an earlier season (starts after #{prequel_offset})"
        ));
    }

    Err(format!("No owned episode matches #{parsed_ep}"))
}

pub(super) fn load_series_targets(
    conn: &Connection,
    anilist_id: i64,
) -> Result<(Vec<KnownEpisodeTarget>, i64, Vec<PathBuf>)> {
    let mut files_by_ep: BTreeMap<String, String> = BTreeMap::new();
    let mut folders: HashSet<PathBuf> = HashSet::new();
    {
        let mut stmt = conn.prepare(
            "SELECT ep_key, path FROM local_files
             WHERE anilist_id = ?1 AND ep_key IS NOT NULL AND ep_key NOT LIKE 'S%'
             ORDER BY path",
        )?;
        let rows = stmt.query_map([anilist_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows.flatten() {
            let (ep_key, path) = row;
            if let Some(parent) = Path::new(&path).parent() {
                folders.insert(parent.to_path_buf());
                // Also check Common "Subs" / "Subtitles" child directories
                for sub_dir in ["Subs", "Subtitles", "subs", "subtitles"] {
                    let cand = parent.join(sub_dir);
                    if cand.is_dir() {
                        folders.insert(cand);
                    }
                }
            }
            files_by_ep.entry(ep_key).or_insert(path);
        }
    }

    let mut ep_meta: HashMap<String, (i64, Option<i64>, Option<i64>, Option<i64>)> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT ep_key, number, tvdb_season, tvdb_episode, absolute_number
             FROM episodes WHERE anilist_id = ?1 AND is_special = 0",
        )?;
        let rows = stmt.query_map([anilist_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })?;
        for row in rows.flatten() {
            ep_meta.insert(row.0, (row.1, row.2, row.3, row.4));
        }
    }

    let mut targets = Vec::new();
    for (ep_key, video_path) in files_by_ep {
        let number = ep_key.parse::<i64>().unwrap_or(0);
        if number <= 0 {
            continue;
        }
        let meta = ep_meta.get(&ep_key).copied();
        targets.push(KnownEpisodeTarget {
            ep_key,
            number,
            tvdb_season: meta.and_then(|m| m.1),
            tvdb_episode: meta.and_then(|m| m.2),
            absolute_number: meta.and_then(|m| m.3),
            video_path,
        });
    }
    targets.sort_by_key(|t| t.number);

    // Compute prequel offset from either minimum absolute_number or PREQUEL relation episode count
    let mut prequel_offset = targets
        .iter()
        .filter_map(|t| t.absolute_number.map(|abs| abs - t.number))
        .find(|&off| off > 0)
        .unwrap_or(0);

    if prequel_offset == 0 {
        // Walk PREQUEL chain in media_relations / media to sum prior seasons' episode counts
        let mut cur = anilist_id;
        let mut visited = HashSet::new();
        visited.insert(cur);
        while let Some((pre_id, pre_eps)) = conn
            .query_row(
                "SELECT r.related_id, COALESCE(m.episodes, r.episodes, 0)
                 FROM media_relations r
                 LEFT JOIN media m ON m.anilist_id = r.related_id
                 WHERE r.anilist_id = ?1 AND r.relation_type = 'PREQUEL'
                   AND COALESCE(r.format, '') IN ('TV', 'TV_SHORT', 'ONA')
                 LIMIT 1",
                [cur],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?
        {
            if !visited.insert(pre_id) {
                break;
            }
            if pre_eps > 0 {
                prequel_offset += pre_eps;
            }
            cur = pre_id;
        }
    }

    let mut folder_list: Vec<PathBuf> = folders.into_iter().collect();
    folder_list.sort();
    Ok((targets, prequel_offset, folder_list))
}

pub fn build_target_sub_path(video_path: &Path, lang: &str, cc: bool, ext: &str) -> PathBuf {
    let parent = video_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let cc_part = if cc { ".cc" } else { "" };
    let lang_part = if lang.trim().is_empty() {
        "ja"
    } else {
        lang.trim()
    };
    parent.join(format!("{stem}.{lang_part}{cc_part}.{ext}"))
}

pub fn preview_subtitle_matches(
    conn: &Connection,
    anilist_id: i64,
    extra_folder: Option<&Path>,
    default_lang: &str,
) -> Result<SubtitleMatchPreview> {
    let (targets, prequel_offset, mut folders) = load_series_targets(conn, anilist_id)?;
    if let Some(extra) = extra_folder {
        if extra.is_dir() && !folders.iter().any(|f| f == extra) {
            folders.insert(0, extra.to_path_buf());
        }
    }

    let existing_links: HashSet<String> = list_linked_subtitles(conn, anilist_id)?
        .into_iter()
        .map(|l| l.path.replace('\\', "/").to_lowercase())
        .collect();

    let mut sub_files: Vec<PathBuf> = Vec::new();
    for dir in &folders {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && is_subtitle_file(&p) {
                    sub_files.push(p);
                }
            }
        }
    }
    sub_files.sort();
    sub_files.dedup();

    let fallback_lang = if default_lang.trim().is_empty() {
        "ja"
    } else {
        default_lang.trim()
    };

    let mut matches = Vec::new();
    let mut skipped = Vec::new();

    for sub_path in sub_files {
        let source_path = sub_path.to_string_lossy().to_string();
        let source_name = sub_path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| source_path.clone());

        let Some(parsed) = parse_subtitle_filename(&source_name) else {
            skipped.push(SubtitleSkipItem {
                source_path,
                source_name,
                reason: "Unsupported subtitle format".into(),
            });
            continue;
        };

        let Some(ep_num) = parsed.episode else {
            skipped.push(SubtitleSkipItem {
                source_path,
                source_name,
                reason: "No episode number found in filename".into(),
            });
            continue;
        };

        let lang = parsed.lang.unwrap_or_else(|| fallback_lang.to_string());
        match resolve_episode_target(parsed.season, ep_num, &targets, prequel_offset) {
            Ok((target, resolution_note)) => {
                let vpath = Path::new(&target.video_path);
                let target_pb = build_target_sub_path(vpath, &lang, parsed.cc, &parsed.ext);
                let target_path = target_pb.to_string_lossy().to_string();
                let target_name = target_pb
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| target_path.clone());
                let video_name = vpath
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| target.video_path.clone());
                let already_linked = existing_links
                    .contains(&source_path.replace('\\', "/").to_lowercase())
                    || existing_links.contains(&target_path.replace('\\', "/").to_lowercase());

                matches.push(SubtitleMatchItem {
                    source_path,
                    source_name,
                    ep_key: target.ep_key.clone(),
                    episode_number: target.number,
                    video_path: target.video_path.clone(),
                    video_name,
                    target_path,
                    target_name,
                    lang,
                    cc: parsed.cc,
                    resolution_note,
                    already_linked,
                });
            }
            Err(reason) => {
                skipped.push(SubtitleSkipItem {
                    source_path,
                    source_name,
                    reason,
                });
            }
        }
    }

    matches.sort_by(|a, b| {
        a.episode_number
            .cmp(&b.episode_number)
            .then(a.source_name.cmp(&b.source_name))
    });

    Ok(SubtitleMatchPreview {
        anilist_id,
        scanned_folders: folders
            .into_iter()
            .map(|f| f.to_string_lossy().to_string())
            .collect(),
        matches,
        skipped,
    })
}

pub fn apply_subtitle_matches(
    st: &AppState,
    anilist_id: i64,
    mode: &str,
    items: Vec<SubtitleMatchItem>,
    auto_retime: bool,
) -> Result<SubtitleApplyReport> {
    let mut report = SubtitleApplyReport {
        linked: 0,
        renamed: 0,
        retimed: 0,
        errors: Vec::new(),
    };

    let rename_mode = mode.eq_ignore_ascii_case("rename");
    let cache_dir = st.data_dir.join("subtitles").join(anilist_id.to_string());
    let _ = std::fs::create_dir_all(&cache_dir);

    // Build canonical allowlist of destination directories belonging to `anilist_id` (`V-H03`).
    let mut allowed_dst_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(canon_cache) = std::fs::canonicalize(&cache_dir) {
        allowed_dst_dirs.push(canon_cache);
    }
    {
        let conn = st.db_read();
        if let Ok(mut stmt) = conn.prepare("SELECT path FROM local_files WHERE anilist_id = ?1") {
            if let Ok(rows) = stmt.query_map([anilist_id], |r| r.get::<_, String>(0)) {
                for p_str in rows.flatten() {
                    if let Some(parent) = Path::new(&p_str).parent() {
                        if let Ok(canon) = std::fs::canonicalize(parent) {
                            if !allowed_dst_dirs.contains(&canon) {
                                allowed_dst_dirs.push(canon);
                            }
                        }
                    }
                }
            }
        }
        if let Ok(mut gstmt) = conn.prepare(
            "SELECT folder_path FROM match_groups WHERE anilist_id = ?1 AND folder_path IS NOT NULL",
        ) {
            if let Ok(rows) = gstmt.query_map([anilist_id], |r| r.get::<_, String>(0)) {
                for folder in rows.flatten() {
                    if let Ok(canon) = std::fs::canonicalize(&folder) {
                        if !allowed_dst_dirs.contains(&canon) {
                            allowed_dst_dirs.push(canon);
                        }
                    }
                }
            }
        };
    }

    for item in items {
        let src = Path::new(&item.source_path);
        let dst = Path::new(&item.target_path);

        if !is_subtitle_file(src) || !is_subtitle_file(dst) {
            report.errors.push(format!(
                "Rejected non-subtitle path for {}",
                item.source_name
            ));
            continue;
        }

        // Verify `src` exists as a regular subtitle file (never a symlink to a non-subtitle file).
        let Ok(canon_src) = std::fs::canonicalize(src) else {
            report
                .errors
                .push(format!("Missing file: {}", item.source_name));
            continue;
        };
        let Ok(src_meta) = std::fs::metadata(&canon_src) else {
            report
                .errors
                .push(format!("Missing file: {}", item.source_name));
            continue;
        };
        if !src_meta.is_file() || !is_subtitle_file(&canon_src) {
            report.errors.push(format!(
                "Invalid subtitle source file: {}",
                item.source_name
            ));
            continue;
        }

        // Verify `dst` has a normal filename and its canonical parent belongs to `anilist_id`.
        let has_valid_dst_name = dst
            .components()
            .next_back()
            .map_or(false, |c| matches!(c, std::path::Component::Normal(_)));
        let dst_parent_allowed = dst
            .parent()
            .and_then(|p| std::fs::canonicalize(p).ok())
            .map_or(false, |canon_parent| {
                allowed_dst_dirs
                    .iter()
                    .any(|allowed| canon_parent.starts_with(allowed))
            });
        if !has_valid_dst_name || !dst_parent_allowed {
            report.errors.push(format!(
                "Rejected destination path outside series folder for {}",
                item.source_name
            ));
            continue;
        }

        let mut did_copy_or_rename_to_dst = false;
        let mut active_sub_path = if rename_mode {
            let same_file = std::fs::canonicalize(dst)
                .map(|cd| cd == canon_src)
                .unwrap_or(src == dst);
            if !same_file {
                if dst.exists() || std::fs::symlink_metadata(dst).is_ok() {
                    // Never overwrite an existing subtitle file; link it instead.
                    dst.to_path_buf()
                } else {
                    match std::fs::rename(&canon_src, dst)
                        .or_else(|_| std::fs::copy(&canon_src, dst).map(|_| ()))
                    {
                        Ok(()) => {
                            did_copy_or_rename_to_dst = true;
                            report.renamed += 1;
                            dst.to_path_buf()
                        }
                        Err(e) => {
                            report
                                .errors
                                .push(format!("Couldn't rename {}: {e}", item.source_name));
                            continue;
                        }
                    }
                }
            } else {
                dst.to_path_buf()
            }
        } else {
            canon_src
        };

        let mut was_retimed = false;
        let mut offset_ms = None;

        let vpath = Path::new(&item.video_path);
        let video_allowed = crate::parser::is_video_file(vpath)
            && vpath.is_file()
            && vpath
                .parent()
                .and_then(|p| std::fs::canonicalize(p).ok())
                .map_or(false, |cp| {
                    allowed_dst_dirs.iter().any(|allowed| cp.starts_with(allowed))
                });

        if auto_retime && video_allowed {
            let safe_ep_key: String = item
                .ep_key
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || *c == '.')
                .collect();
            let safe_ep_key = if safe_ep_key.is_empty() {
                "0".to_string()
            } else {
                safe_ep_key
            };
            // Only overwrite `dst` in-place when this call actually created `dst`; otherwise write to `cache_dir`.
            let out_dest = if rename_mode && did_copy_or_rename_to_dst {
                active_sub_path.clone()
            } else {
                let fname = active_sub_path
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| format!("ep_{safe_ep_key}.srt"));
                cache_dir.join(format!("ep{safe_ep_key}_{fname}"))
            };
            if let Ok(rt) = retime_subtitle_file(&active_sub_path, vpath, &out_dest) {
                active_sub_path = PathBuf::from(&rt.output_path);
                was_retimed = true;
                offset_ms = Some(rt.offset_ms);
                report.retimed += 1;
            }
        }

        let conn = st.db();
        if let Err(e) = upsert_linked_subtitle(
            &conn,
            anilist_id,
            &item.ep_key,
            &active_sub_path.to_string_lossy(),
            &item.lang,
            item.cc,
            "matcher",
            was_retimed,
            offset_ms,
        ) {
            report.errors.push(e.to_string());
        } else {
            report.linked += 1;
        }
    }

    Ok(report)
}
