use super::*;

/// Detect whether a subtitle filename looks like a bilingual Chinese+Japanese (`ZH+JA`) release
/// so pure Japanese subtitles rank ahead of bilingual fansubs.
pub fn is_likely_bilingual_or_chinese_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    for marker in [
        "jpsc", "jptc", "scjp", "tcjp", "jp_sc", "jp_tc", "sc_jp", "tc_jp", "jp-sc", "jp-tc",
        "chs&jpn", "cht&jpn", "jpn&chs", "jpn&cht", "chs_jpn", "cht_jpn", "zh-ja", "ja-zh",
        "zh_ja", "ja_zh", "zh-hans", "zh-hant", "big5", "gbk", "gb2312",
        "简日", "繁日", "簡日", "中日", "日中", "双语", "雙語", "简体", "繁體", "繁体", "中字", "内封",
        "[nekomoe", "[sakurato", "[lolihouse", "[airota", "[sweetsub", "[kamigami", "[dmg]",
        "[ank-raws", "[kitauji", "漫猫", "桜都", "千夏", "澄空", "华盟", "诸神", "動漫國",
    ] {
        if lower.contains(marker) || name.contains(marker) {
            return true;
        }
    }
    static RE_TOK: OnceLock<Regex> = OnceLock::new();
    let re = RE_TOK.get_or_init(|| Regex::new(r"[\[\(\]\)\._\-\s&+]+").unwrap());
    for tok in re.split(&lower) {
        if matches!(tok, "chs" | "cht" | "zh" | "zho" | "chi" | "sc" | "tc") {
            return true;
        }
    }
    false
}

fn strip_inline_markup_for_lang_check(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_brace = false;
    let mut in_angle = false;
    for ch in s.chars() {
        match ch {
            '{' => in_brace = true,
            '}' if in_brace => in_brace = false,
            '<' => in_angle = true,
            '>' if in_angle => in_angle = false,
            _ if !in_brace && !in_angle => out.push(ch),
            _ => {}
        }
    }
    out
}

fn text_has_japanese_kana(s: &str) -> bool {
    let clean = strip_inline_markup_for_lang_check(s);
    clean.chars().any(|c| {
        ('\u{3041}'..='\u{3096}').contains(&c)
            || ('\u{30A1}'..='\u{30FA}').contains(&c)
            || ('\u{FF66}'..='\u{FF9F}').contains(&c)
    })
}

fn text_cjk_ideograph_count(s: &str) -> usize {
    let clean = strip_inline_markup_for_lang_check(s);
    clean
        .chars()
        .filter(|&c| ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c))
        .count()
}

fn is_chinese_ass_style(style: &str) -> bool {
    let low = style.trim().to_ascii_lowercase();
    if low.contains("jp") || low.contains("ja") || style.contains('日') {
        return false;
    }
    if style.contains('中') || style.contains('简') || style.contains('繁') || style.contains('簡') {
        return true;
    }
    static RE_ST: OnceLock<Regex> = OnceLock::new();
    let re = RE_ST.get_or_init(|| Regex::new(r"[\s._\-/\[\]\(\)]+").unwrap());
    re.split(&low).any(|t| {
        matches!(
            t,
            "cn" | "chs" | "cht" | "zh" | "sc" | "tc" | "scr" | "tcr" | "gb" | "big5" | "chi" | "zho"
        )
    })
}

fn extract_leading_ass_pos_tags(part: &str) -> String {
    let mut kept = String::new();
    let mut rest = part.trim_start();
    while let Some(after_open) = rest.strip_prefix('{') {
        let Some(end_idx) = after_open.find('}') else {
            break;
        };
        let inside = &after_open[..end_idx];
        let low = inside.to_ascii_lowercase();
        if low.contains("\\pos(")
            || low.contains("\\move(")
            || low.contains("\\an")
            || low.contains("\\fad(")
            || low.contains("\\fade(")
        {
            // Keep only safe positioning/alignment tags if we drop the top Chinese half
            for cmd in inside.split('\\').filter(|s| !s.trim().is_empty()) {
                let cl = cmd.trim().to_ascii_lowercase();
                if cl.starts_with("pos(")
                    || cl.starts_with("move(")
                    || cl.starts_with("an")
                    || cl.starts_with("fad(")
                    || cl.starts_with("fade(")
                {
                    kept.push_str(&format!("{{\\{}}}", cmd.trim()));
                }
            }
        }
        rest = &after_open[end_idx + 1..];
    }
    kept
}

/// Strip Chinese dialogue lines from bilingual (`ZH+JA`, e.g. Chinese on top + Japanese on bottom)
/// `.ass`/`.ssa` and `.srt`/`.vtt` subtitles while leaving pure-Japanese subtitles 100% untouched.
/// Returns `(cleaned_text, stripped_line_count)`.
pub fn strip_bilingual_chinese_lines(content: &str, ext: &str) -> (String, usize) {
    let line_ending = if content.contains("\r\n") { "\r\n" } else { "\n" };
    let ext_low = ext.trim_start_matches('.').to_ascii_lowercase();

    if matches!(ext_low.as_str(), "ass" | "ssa") {
        // Parse Dialogue lines: `Dialogue: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text`
        struct AssRow<'a> {
            raw: &'a str,
            is_dialogue: bool,
            start_end: Option<(String, String)>,
            style: String,
            prefix: String,
            text: String,
        }
        let mut rows: Vec<AssRow<'_>> = Vec::new();
        let mut kana_dialogue_count = 0usize;
        let mut split_bilingual_count = 0usize;

        for raw in content.lines() {
            let trimmed = raw.trim_start();
            if let Some(rest) = trimmed.strip_prefix("Dialogue:") {
                let mut parts = rest.splitn(10, ',');
                let c0 = parts.next();
                let start = parts.next().map(|s| s.trim().to_string());
                let end = parts.next().map(|s| s.trim().to_string());
                let style = parts.next().map(|s| s.trim().to_string()).unwrap_or_default();
                let c4 = parts.next();
                let c5 = parts.next();
                let c6 = parts.next();
                let c7 = parts.next();
                let c8 = parts.next();
                let text = parts.next().unwrap_or("").to_string();

                if let (Some(l0), Some(st), Some(en), Some(p4), Some(p5), Some(p6), Some(p7), Some(p8)) =
                    (c0, start, end, c4, c5, c6, c7, c8)
                {
                    if text_has_japanese_kana(&text) {
                        kana_dialogue_count += 1;
                    }
                    if text.contains("\\N") || text.contains("\\n") {
                        let norm_t = text.replace("\\n", "\\N");
                        let segs: Vec<&str> = norm_t.split("\\N").collect();
                        let any_kana = segs.iter().any(|s| text_has_japanese_kana(s));
                        let any_cjk_nokana = segs
                            .iter()
                            .any(|s| !text_has_japanese_kana(s) && text_cjk_ideograph_count(s) >= 1);
                        if any_kana && any_cjk_nokana {
                            split_bilingual_count += 1;
                        }
                    }
                    let prefix = format!("Dialogue:{l0},{st},{en},{style},{p4},{p5},{p6},{p7},{p8},");
                    rows.push(AssRow {
                        raw,
                        is_dialogue: true,
                        start_end: Some((st, en)),
                        style,
                        prefix,
                        text,
                    });
                    continue;
                }
            }
            rows.push(AssRow {
                raw,
                is_dialogue: false,
                start_end: None,
                style: String::new(),
                prefix: String::new(),
                text: String::new(),
            });
        }

        if kana_dialogue_count < 3 {
            return (content.to_string(), 0);
        }

        // Map timestamps `(start, end)` that have at least one Japanese kana Dialogue line
        let mut kana_timestamps: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::new();
        for r in &rows {
            if r.is_dialogue && text_has_japanese_kana(&r.text) {
                if let Some(ref se) = r.start_end {
                    kana_timestamps.insert(se.clone());
                }
            }
        }

        let simultaneous_pair_count = rows
            .iter()
            .filter(|r| {
                r.is_dialogue
                    && !text_has_japanese_kana(&r.text)
                    && text_cjk_ideograph_count(&r.text) >= 1
                    && r.start_end
                        .as_ref()
                        .map(|se| kana_timestamps.contains(se))
                        .unwrap_or(false)
            })
            .count();

        let mut stripped = 0usize;
        let mut out_lines: Vec<String> = Vec::with_capacity(rows.len());

        for r in rows {
            if !r.is_dialogue {
                out_lines.push(r.raw.to_string());
                continue;
            }

            // 1. Explicit Chinese style (`CHS`, `CHT`, `CN`, `SC`, `TC`, `ZH`, `中`, `简`, `繁`) without Japanese kana
            if is_chinese_ass_style(&r.style) && !text_has_japanese_kana(&r.text) {
                stripped += 1;
                continue;
            }

            // 2. Simultaneous `(Start, End)` Chinese line paired with a Japanese kana line
            if simultaneous_pair_count >= 3
                && !text_has_japanese_kana(&r.text)
                && text_cjk_ideograph_count(&r.text) >= 1
                && r.start_end
                    .as_ref()
                    .map(|se| kana_timestamps.contains(se))
                    .unwrap_or(false)
            {
                stripped += 1;
                continue;
            }

            // 3. Single `Dialogue:` stacking Chinese & Japanese via `\N` (`Chinese\NJapanese` or `Japanese\NChinese`)
            if split_bilingual_count >= 3 && (r.text.contains("\\N") || r.text.contains("\\n")) {
                let norm_t = r.text.replace("\\n", "\\N");
                let segs: Vec<&str> = norm_t.split("\\N").collect();
                let any_kana = segs.iter().any(|s| text_has_japanese_kana(s));
                let any_cjk_nokana = segs
                    .iter()
                    .any(|s| !text_has_japanese_kana(s) && text_cjk_ideograph_count(s) >= 1);
                if any_kana && any_cjk_nokana {
                    let pos_prefix = if !text_has_japanese_kana(segs[0]) {
                        extract_leading_ass_pos_tags(segs[0])
                    } else {
                        String::new()
                    };
                    let kept: Vec<&str> = segs
                        .into_iter()
                        .filter(|s| text_has_japanese_kana(s) || text_cjk_ideograph_count(s) == 0)
                        .collect();
                    if !kept.is_empty() {
                        stripped += 1;
                        out_lines.push(format!("{}{}{}", r.prefix, pos_prefix, kept.join("\\N")));
                        continue;
                    }
                }
            }

            out_lines.push(r.raw.to_string());
        }

        if stripped == 0 {
            return (content.to_string(), 0);
        }
        let mut res = out_lines.join(line_ending);
        if content.ends_with('\n') {
            res.push_str(line_ending);
        }
        return (res, stripped);
    }

    // `.srt` / `.vtt`: check multi-line cue blocks where one line has Japanese kana and another has CJK with zero kana
    let blocks: Vec<&str> = if content.contains("\r\n\r\n") {
        content.split("\r\n\r\n").collect()
    } else {
        content.split("\n\n").collect()
    };

    let mut bilingual_blocks = 0usize;
    for blk in &blocks {
        let lines: Vec<&str> = blk.lines().collect();
        let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let text_lines = &lines[ts_idx + 1..];
        if text_lines.len() >= 2 {
            let any_kana = text_lines.iter().any(|l| text_has_japanese_kana(l));
            let any_cjk_nokana = text_lines
                .iter()
                .any(|l| !text_has_japanese_kana(l) && text_cjk_ideograph_count(l) >= 1);
            if any_kana && any_cjk_nokana {
                bilingual_blocks += 1;
            }
        }
    }

    if bilingual_blocks < 3 {
        return (content.to_string(), 0);
    }

    let mut stripped = 0usize;
    let mut new_blocks: Vec<String> = Vec::with_capacity(blocks.len());
    for blk in blocks {
        let lines: Vec<&str> = blk.lines().collect();
        let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) else {
            new_blocks.push(blk.to_string());
            continue;
        };
        let header = &lines[..=ts_idx];
        let text_lines = &lines[ts_idx + 1..];
        let any_kana = text_lines.iter().any(|l| text_has_japanese_kana(l));
        let any_cjk_nokana = text_lines
            .iter()
            .any(|l| !text_has_japanese_kana(l) && text_cjk_ideograph_count(l) >= 1);
        if any_kana && any_cjk_nokana {
            let mut rebuilt: Vec<&str> = header.to_vec();
            for tl in text_lines {
                if !text_has_japanese_kana(tl) && text_cjk_ideograph_count(tl) >= 1 {
                    stripped += 1;
                } else {
                    rebuilt.push(tl);
                }
            }
            new_blocks.push(rebuilt.join(line_ending));
        } else {
            new_blocks.push(blk.to_string());
        }
    }

    if stripped == 0 {
        return (content.to_string(), 0);
    }
    let sep = format!("{line_ending}{line_ending}");
    let mut res = new_blocks.join(&sep);
    if content.ends_with('\n') {
        res.push_str(line_ending);
    }
    (res, stripped)
}
