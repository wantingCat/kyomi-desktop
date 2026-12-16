use super::*;

// ---------------------------------------------------------------------------
// Local Subtitle Folders (Read-Only Archive Matcher + Auto-Retimer)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSubtitleFolderStats {
    pub path: String,
    pub exists: bool,
    pub title_count: usize,
    pub file_count: usize,
}

pub fn get_local_subtitle_folders(conn: &Connection) -> Vec<String> {
    let raw = db::get_setting(conn, "pref.local_subtitle_folders")
        .ok()
        .flatten()
        .unwrap_or_default();
    serde_json::from_str::<Vec<String>>(&raw)
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn resolve_local_sub_catalog_root(folder: &Path) -> PathBuf {
    let anime_child = folder.join("Anime");
    if anime_child.is_dir() {
        let direct_dirs = std::fs::read_dir(folder)
            .ok()
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                    .count()
            })
            .unwrap_or(0);
        if direct_dirs <= 3 {
            return anime_child;
        }
    }
    folder.to_path_buf()
}

fn is_text_sub_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "srt" | "ass" | "ssa" | "vtt"))
        .unwrap_or(false)
}

fn is_ignored_local_sub_path(path: &Path, show_root: &Path) -> bool {
    let rel = path.strip_prefix(show_root).unwrap_or(path);
    for comp in rel.components() {
        let s = comp.as_os_str().to_string_lossy().to_ascii_lowercase();
        if s.contains("extracted en")
            || s == "en"
            || s == "eng"
            || s == "english"
            || s.contains("eng sub")
            || s.contains("english sub")
            || s.contains("intermediary")
        {
            return true;
        }
    }
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        let sl = stem.to_ascii_lowercase();
        if (sl.starts_with("new") || sl.starts_with("ref"))
            && sl.len() >= 4
            && sl[3..].chars().all(|c| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

pub fn inspect_local_subtitle_folder(path: &Path) -> LocalSubtitleFolderStats {
    let path_str = path.to_string_lossy().to_string();
    if !path.is_dir() {
        return LocalSubtitleFolderStats {
            path: path_str,
            exists: false,
            title_count: 0,
            file_count: 0,
        };
    }
    let root = resolve_local_sub_catalog_root(path);
    let mut title_count = 0usize;
    let mut file_count = 0usize;
    if let Ok(rd) = std::fs::read_dir(&root) {
        for entry in rd.flatten() {
            let ep = entry.path();
            if ep.is_dir() {
                let mut has_sub = false;
                for w in walkdir::WalkDir::new(&ep).max_depth(5).into_iter().flatten() {
                    if w.file_type().is_file()
                        && is_text_sub_ext(w.path())
                        && !is_ignored_local_sub_path(w.path(), &ep)
                    {
                        file_count += 1;
                        has_sub = true;
                    }
                }
                if has_sub {
                    title_count += 1;
                }
            } else if ep.is_file() && is_text_sub_ext(&ep) {
                file_count += 1;
            }
        }
    }
    LocalSubtitleFolderStats {
        path: path_str,
        exists: true,
        title_count,
        file_count,
    }
}

pub(super) fn decode_subtitle_bytes_to_utf8(raw: &[u8]) -> Option<String> {
    if raw.len() >= 2 && raw[0] == 0xFF && raw[1] == 0xFE {
        let u16s: Vec<u16> = raw[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&u16s));
    }
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let u16s: Vec<u16> = raw[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&u16s));
    }
    let slice = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    std::str::from_utf8(slice).ok().map(|s| s.to_string())
}

fn bytes_have_japanese_kana(raw: &[u8], ext: &str) -> bool {
    if raw.is_empty() {
        return false;
    }
    let sample = &raw[..raw.len().min(20_480)];
    if let Some(txt) = decode_subtitle_bytes_to_utf8(sample) {
        let mut kana = 0usize;
        let mut kanji = 0usize;
        let mut ascii_alpha = 0usize;
        let is_ass = matches!(ext, "ass" | "ssa");
        let mut saw_dialogue = false;
        let mut body_kana = 0usize;
        let mut body_kanji = 0usize;
        let mut body_ascii = 0usize;

        for line in txt.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let text_part = if is_ass {
                if !trimmed.starts_with("Dialogue:") {
                    continue;
                }
                saw_dialogue = true;
                match trimmed.splitn(10, ',').nth(9) {
                    Some(t) => t,
                    None => continue,
                }
            } else {
                if trimmed.contains("-->") || trimmed.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                trimmed
            };

            let mut in_brace = false;
            for ch in text_part.chars() {
                if ch == '{' {
                    in_brace = true;
                    continue;
                }
                if ch == '}' {
                    in_brace = false;
                    continue;
                }
                if in_brace {
                    continue;
                }
                match ch {
                    '\u{3040}'..='\u{30FF}' => body_kana += 1,
                    '\u{4E00}'..='\u{9FFF}' => body_kanji += 1,
                    'A'..='Z' | 'a'..='z' => body_ascii += 1,
                    _ => {}
                }
            }
        }
        if saw_dialogue || !is_ass {
            kana = body_kana;
            kanji = body_kanji;
            ascii_alpha = body_ascii;
        } else {
            for ch in txt.chars() {
                match ch {
                    '\u{3040}'..='\u{30FF}' => kana += 1,
                    '\u{4E00}'..='\u{9FFF}' => kanji += 1,
                    'A'..='Z' | 'a'..='z' => ascii_alpha += 1,
                    _ => {}
                }
            }
        }
        return kana >= 12 || (kana >= 4 && (kana + kanji) >= 8 && kana * 3 >= ascii_alpha);
    }

    // Shift-JIS kana byte-pair fallback (Hiragana: 0x82 0x9F..0xF1, Katakana: 0x83 0x40..0x96)
    let mut sjis_kana = 0usize;
    let mut i = 0;
    while i + 1 < sample.len() {
        let b0 = sample[i];
        let b1 = sample[i + 1];
        if (b0 == 0x82 && (0x9F..=0xF1).contains(&b1))
            || (b0 == 0x83 && (0x40..=0x96).contains(&b1))
        {
            sjis_kana += 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    sjis_kana >= 12
}

fn file_has_japanese_kana(path: &Path) -> bool {
    let Ok(mut f) = open_shared_read(path) else {
        return false;
    };
    let mut buf = vec![0u8; 20_480];
    let Ok(n) = f.read(&mut buf) else {
        return false;
    };
    buf.truncate(n);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();
    bytes_have_japanese_kana(&buf, &ext)
}

fn extract_title_season_marker(s: &str) -> Option<u32> {
    static RE_SEASON: OnceLock<Regex> = OnceLock::new();
    let re = RE_SEASON.get_or_init(|| {
        Regex::new(r"(?i)(?:\bseason\s*(\d{1,2})\b|\b(\d{1,2})(?:nd|rd|th)\s+season\b|\bs(\d{1,2})\b|\bpart\s*(\d{1,2})\b|\b(ii|iii|iv)\s*$)").unwrap()
    });
    let caps = re.captures(s)?;
    for idx in 1..=4 {
        if let Some(m) = caps.get(idx) {
            if let Ok(n) = m.as_str().parse::<u32>() {
                return Some(n);
            }
        }
    }
    if let Some(m) = caps.get(5) {
        return match m.as_str().to_ascii_lowercase().as_str() {
            "ii" => Some(2),
            "iii" => Some(3),
            "iv" => Some(4),
            _ => None,
        };
    }
    None
}

fn normalize_local_sub_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        let mapped = match ch {
            'A'..='Z' => ch.to_ascii_lowercase(),
            'a'..='z' | '0'..='9' | '\u{3040}'..='\u{30FF}' | '\u{4E00}'..='\u{9FFF}' => ch,
            '\u{FF10}'..='\u{FF19}' => char::from_u32(ch as u32 - 0xFF10 + '0' as u32).unwrap_or(' '),
            '\u{FF21}'..='\u{FF3A}' => char::from_u32(ch as u32 - 0xFF21 + 'a' as u32).unwrap_or(' '),
            '\u{FF41}'..='\u{FF5A}' => char::from_u32(ch as u32 - 0xFF41 + 'a' as u32).unwrap_or(' '),
            _ => ' ',
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

fn strip_tv_year_suffix(s: &str) -> String {
    static RE_TV: OnceLock<Regex> = OnceLock::new();
    let re = RE_TV.get_or_init(|| {
        Regex::new(r"(?i)\s*(?:\((?:tv|ova|ona|movie|film|\d{4})\)|\b(?:tv)\b)\s*$").unwrap()
    });
    re.replace_all(s.trim(), "").trim().to_string()
}

fn score_local_sub_dir_match(dir_name: &str, media_titles: &[String]) -> i32 {
    let dir_norm = normalize_local_sub_title(dir_name);
    let dir_stripped = normalize_local_sub_title(&strip_tv_year_suffix(dir_name));
    if dir_norm.is_empty() {
        return 0;
    }
    let dir_season = extract_title_season_marker(dir_name);
    let dir_tokens: HashSet<&str> = dir_stripped.split_whitespace().collect();

    let mut best = 0i32;
    for title in media_titles {
        let t_norm = normalize_local_sub_title(title);
        let t_stripped = normalize_local_sub_title(&strip_tv_year_suffix(title));
        if t_norm.is_empty() {
            continue;
        }
        let t_season = extract_title_season_marker(title);

        // Season mismatch guard: S1 ("Bakuman") must never match S2 ("Bakuman 2nd Season")
        let season_conflict = match (dir_season, t_season) {
            (Some(ds), Some(ts)) => ds != ts,
            (Some(ds), None) => ds >= 2,
            (None, Some(ts)) => ts >= 2,
            (None, None) => false,
        };
        if season_conflict {
            continue;
        }

        if dir_norm == t_norm {
            return 1000;
        }
        if !dir_stripped.is_empty() && dir_stripped == t_stripped {
            best = best.max(970);
            continue;
        }

        // Exact match after dropping spaces (handles "Fate/Zero" vs "FateZero", "3-gatsu" vs "3 gatsu")
        let d_compact: String = dir_stripped.chars().filter(|c| !c.is_whitespace()).collect();
        let t_compact: String = t_stripped.chars().filter(|c| !c.is_whitespace()).collect();
        if d_compact.len() >= 4 && d_compact == t_compact {
            best = best.max(950);
            continue;
        }

        let t_tokens: HashSet<&str> = t_stripped.split_whitespace().collect();
        if !dir_tokens.is_empty() && !t_tokens.is_empty() {
            let inter = dir_tokens.intersection(&t_tokens).count();
            let union = dir_tokens.union(&t_tokens).count();
            if union > 0 {
                let jaccard = (inter as f64) / (union as f64);
                let sim = strsim::jaro_winkler(&dir_stripped, &t_stripped);
                if jaccard >= 0.80 && sim >= 0.90 {
                    let score = 800 + ((jaccard * 140.0) as i32);
                    best = best.max(score);
                } else if d_compact.len() >= 6 && t_compact.len() >= 6 && sim >= 0.94 {
                    let score = 800 + (((sim - 0.90) * 1200.0) as i32).min(120);
                    best = best.max(score);
                }
            }
        }
    }
    best
}

pub(super) fn find_matching_show_dirs_in_local_folders(
    folders: &[String],
    media_titles: &[String],
) -> Vec<PathBuf> {
    let mut scored: Vec<(i32, PathBuf)> = Vec::new();
    for raw in folders {
        let folder = Path::new(raw);
        if !folder.is_dir() {
            continue;
        }
        let catalog_root = resolve_local_sub_catalog_root(folder);
        let Ok(rd) = std::fs::read_dir(&catalog_root) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(|s| s.to_string()) else {
                continue;
            };
            let score = score_local_sub_dir_match(&name, media_titles);
            if score >= 820 {
                scored.push((score, p));
            }
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let Some(top) = scored.first().map(|(s, _)| *s) else {
        return Vec::new();
    };
    scored
        .into_iter()
        .filter(|(s, _)| *s >= top - 40)
        .take(3)
        .map(|(_, p)| p)
        .collect()
}

fn extract_local_sub_episode_num(file_name: &str) -> Option<i64> {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);
    let low = stem.to_ascii_lowercase();
    if low.contains("ncop")
        || low.contains("nced")
        || low.contains("creditless")
        || low.contains("preview")
        || low.contains("promo")
    {
        return None;
    }
    let (_, ep) = extract_sub_episode(stem);
    if ep.is_some() {
        return ep;
    }
    static RE_GENERIC_SUB: OnceLock<Regex> = OnceLock::new();
    let re = RE_GENERIC_SUB.get_or_init(|| {
        Regex::new(r"(?i)^(?:sub|ep|episode|old|new)?0*(\d{1,4})$").unwrap()
    });
    if let Some(caps) = re.captures(stem.trim()) {
        if let Ok(n) = caps[1].parse::<i64>() {
            if n > 0 {
                return Some(n);
            }
        }
    }
    static RE_JP_EP: OnceLock<Regex> = OnceLock::new();
    let re_jp = RE_JP_EP.get_or_init(|| Regex::new(r"第\s*0*(\d{1,4})\s*[話回]").unwrap());
    if let Some(caps) = re_jp.captures(stem) {
        if let Ok(n) = caps[1].parse::<i64>() {
            if n > 0 {
                return Some(n);
            }
        }
    }
    None
}

pub(super) fn find_local_folder_episode_subtitle(
    show_dirs: &[PathBuf],
    ep_num: i64,
    video_stem: &str,
) -> Option<PathBuf> {
    let v_norm = normalize_local_sub_title(video_stem);
    let mut candidates: Vec<(i32, PathBuf)> = Vec::new();
    for show_dir in show_dirs {
        for entry in walkdir::WalkDir::new(show_dir)
            .max_depth(5)
            .into_iter()
            .flatten()
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            if !is_text_sub_ext(p) || is_ignored_local_sub_path(p, show_dir) {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if extract_local_sub_episode_num(fname) != Some(ep_num) {
                continue;
            }
            let mut score = 100i32;
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "srt" {
                score += 20;
            } else if ext == "ass" || ext == "ssa" {
                score += 15;
            }
            if is_likely_bilingual_or_chinese_filename(fname) {
                score -= 60;
            }
            let f_stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let f_low = f_stem.to_ascii_lowercase();
            if f_low.starts_with("sub") && f_low[3..].chars().all(|c| c.is_ascii_digit()) {
                score -= 10;
            }
            if !v_norm.is_empty() && normalize_local_sub_title(f_stem) == v_norm {
                score += 80;
            }
            candidates.push((score, p.to_path_buf()));
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, cand) in candidates {
        if file_has_japanese_kana(&cand) {
            return Some(cand);
        }
    }
    None
}

fn load_media_match_titles(conn: &Connection, anilist_id: i64) -> Vec<String> {
    let row: Option<(Option<String>, Option<String>, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT title_romaji, title_english, title_native, synonyms FROM media WHERE anilist_id = ?1",
            [anilist_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .ok()
        .flatten();
    let mut titles = Vec::new();
    if let Some((rom, eng, nat, syn)) = row {
        for opt in [rom, eng, nat] {
            if let Some(t) = opt {
                let t = t.trim().to_string();
                if !t.is_empty() {
                    titles.push(t);
                }
            }
        }
        if let Some(s) = syn {
            if let Ok(arr) = serde_json::from_str::<Vec<String>>(&s) {
                for t in arr {
                    let t = t.trim().to_string();
                    if !t.is_empty() {
                        titles.push(t);
                    }
                }
            }
        }
    }
    titles
}

/// Strictly read-only lookup against user-configured Local Subtitle Folders:
/// matches anime title + episode number, verifies Japanese text, copies as a portable
/// `<VideoStem>.ja.<ext>` sidecar next to `video_path`, and auto-retimes against the MKV.
pub fn try_sync_episode_from_local_folders(
    st: &std::sync::Arc<AppState>,
    anilist_id: i64,
    ep_key: &str,
    ep_num: i64,
    video_path: &Path,
) -> Option<PathBuf> {
    let (folders, titles, auto_retime) = {
        let conn = st.db_read();
        let folders = get_local_subtitle_folders(&conn);
        if folders.is_empty() {
            return None;
        }
        let titles = load_media_match_titles(&conn, anilist_id);
        let retime = db::get_setting(&conn, "pref.jimaku_auto_retime")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        (folders, titles, retime)
    };
    if titles.is_empty() {
        return None;
    }

    let show_dirs = find_matching_show_dirs_in_local_folders(&folders, &titles);
    if show_dirs.is_empty() {
        return None;
    }
    let video_stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let matched_sub = find_local_folder_episode_subtitle(&show_dirs, ep_num, video_stem)?;
    let raw_bytes = read_bytes_shared(&matched_sub).ok()?;
    let ext = matched_sub
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();
    let matched_stem = matched_sub
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let cc = detect_cc_tag(matched_stem);
    let out_path = build_target_sub_path(video_path, "ja", cc, &ext);

    // Normalize UTF-16 -> UTF-8 when writing portable sidecar so mpv/retimer always read cleanly
    let final_bytes: Vec<u8> = if let Some(decoded) = decode_subtitle_bytes_to_utf8(&raw_bytes) {
        let (cleaned, _) = strip_bilingual_chinese_lines(&decoded, &ext);
        cleaned.into_bytes()
    } else {
        raw_bytes
    };

    let safe_ep: String = ep_key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    let orig_dir = sub_originals_dir(&st.data_dir, anilist_id);
    let _ = std::fs::create_dir_all(&orig_dir);
    let orig_backup = orig_dir.join(format!("ep{safe_ep}.local.{ext}"));
    write_subtitle(&orig_backup, &final_bytes).ok()?;

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if write_subtitle(&out_path, &final_bytes).is_err() {
        return None;
    }

    let mut retimed = false;
    let mut offset_ms: Option<i64> = None;
    if auto_retime {
        let source_for_align = if orig_backup.is_file() {
            &orig_backup
        } else {
            &out_path
        };
        if let Ok(report) = retime_subtitle_file(source_for_align, video_path, &out_path) {
            if report.offset_ms.abs() <= 80 && report.segments <= 1 {
                // Already synced — restore untouched original bytes
                write_subtitle(&out_path, &final_bytes).ok()?;
            } else {
                retimed = true;
                offset_ms = Some(report.offset_ms);
            }
        }
    }

    let out_str = out_path.to_string_lossy().to_string();
    {
        let conn = st.db();
        let _ = upsert_linked_subtitle(
            &conn,
            anilist_id,
            ep_key,
            &out_str,
            "ja",
            cc,
            "local_folder",
            retimed,
            offset_ms,
        );
        let _ = conn.execute(
            "DELETE FROM jimaku_retry_queue WHERE anilist_id = ?1 AND ep_key = ?2",
            params![anilist_id, ep_key],
        );
    }
    Some(out_path)
}
