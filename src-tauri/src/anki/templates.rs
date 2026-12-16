use super::*;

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
