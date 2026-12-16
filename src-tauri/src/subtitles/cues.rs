use super::*;

// ---------------------------------------------------------------------------
// 4. Subtitle Cue Text Parser for Built-in Player
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCue {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

pub(super) fn strip_sub_markup(raw: &str, is_ass: bool) -> String {
    let mut s = raw
        .replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ");
    // Strip { ... } override tags
    let mut out = String::with_capacity(s.len());
    let mut in_brace = false;
    let mut in_angle = false;
    for ch in s.chars() {
        if ch == '{' {
            in_brace = true;
            continue;
        }
        if ch == '}' && in_brace {
            in_brace = false;
            continue;
        }
        if !is_ass && ch == '<' {
            in_angle = true;
            continue;
        }
        if !is_ass && ch == '>' && in_angle {
            in_angle = false;
            continue;
        }
        if !in_brace && !in_angle {
            out.push(ch);
        }
    }
    s = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    s
}

pub(super) fn parse_subtitle_cues_inner(
    content: &str,
    ext: &str,
    skip_non_dialogue_ass_styles: bool,
) -> Vec<SubtitleCue> {
    let mut cues = Vec::new();
    let is_ass = matches!(ext.to_ascii_lowercase().as_str(), "ass" | "ssa");

    if is_ass {
        for line in content.lines() {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix("Dialogue:") {
                let fields: Vec<&str> = rest.splitn(10, ',').collect();
                if fields.len() >= 10 {
                    if skip_non_dialogue_ass_styles {
                        let style = fields[3].trim().to_ascii_lowercase();
                        if style.split(|c: char| !c.is_ascii_alphanumeric()).any(|token| {
                            matches!(token, "sign" | "signs" | "op" | "ed" | "opening" | "ending" | "karaoke" | "song" | "songs")
                        }) {
                            continue;
                        }
                    }
                    let raw_text = fields[9].trim();
                    if raw_text.is_empty() || raw_text.contains("\\p1") {
                        continue;
                    }
                    if let (Some(s), Some(e)) =
                        (parse_ass_time(fields[1]), parse_ass_time(fields[2]))
                    {
                        if e > s {
                            let clean = strip_sub_markup(raw_text, true);
                            if !clean.is_empty() {
                                cues.push(SubtitleCue {
                                    start_ms: s,
                                    end_ms: e,
                                    text: clean,
                                });
                            }
                        }
                    }
                }
            }
        }
    } else {
        let mut lines = content.lines().peekable();
        while let Some(line) = lines.next() {
            if let Some((left, right)) = line.split_once("-->") {
                let right_time = right.split_whitespace().next().unwrap_or(right);
                if let (Some(s), Some(e)) =
                    (parse_srt_vtt_time(left), parse_srt_vtt_time(right_time))
                {
                    let mut text_lines = Vec::new();
                    while let Some(&next_line) = lines.peek() {
                        if next_line.trim().is_empty() || next_line.contains("-->") {
                            break;
                        }
                        if !text_lines.is_empty()
                            && next_line.trim().bytes().all(|b| b.is_ascii_digit())
                            && lines.clone().nth(1).is_some_and(|l| l.contains("-->"))
                        {
                            break;
                        }
                        text_lines.push(lines.next().unwrap_or(""));
                    }
                    let raw = text_lines.join("\n");
                    let clean = strip_sub_markup(&raw, false);
                    if e > s && !clean.is_empty() {
                        cues.push(SubtitleCue {
                            start_ms: s,
                            end_ms: e,
                            text: clean,
                        });
                    }
                }
            }
        }
    }

    cues.sort_by_key(|c| c.start_ms);
    cues
}

pub fn parse_subtitle_cues(content: &str, ext: &str) -> Vec<SubtitleCue> {
    parse_subtitle_cues_inner(content, ext, false)
}

pub fn parse_subtitle_file_cues(path: &Path) -> Vec<SubtitleCue> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();
    let Ok(bytes) = read_bytes_shared(path) else {
        return Vec::new();
    };
    let content = super::local_folders::decode_subtitle_bytes_to_utf8(&bytes)
        .unwrap_or_else(|| String::from_utf8_lossy(&bytes).into_owned());
    let content = content.strip_prefix('\u{feff}').unwrap_or(&content);
    parse_subtitle_cues(content, &ext)
}
