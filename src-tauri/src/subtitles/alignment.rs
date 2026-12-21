use super::*;

// ---------------------------------------------------------------------------
// 2. Automatic Subtitle Retiming (Alass-style Dynamic Programming Alignment)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start_ms: i64,
    pub end_ms: i64,
}

impl Span {
    pub fn len(&self) -> i64 {
        (self.end_ms - self.start_ms).max(0)
    }
}

/// Parse SRT/VTT timestamp `HH:MM:SS,mmm` or `HH:MM:SS.mmm` or `MM:SS.mmm` into milliseconds.
pub fn parse_srt_vtt_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec_ms) = match parts.len() {
        3 => (
            parts[0].parse::<i64>().ok()?,
            parts[1].parse::<i64>().ok()?,
            parts[2],
        ),
        2 => (0, parts[0].parse::<i64>().ok()?, parts[1]),
        _ => return None,
    };
    let (sec_str, ms_str) = sec_ms.split_once([',', '.'])?;
    let sec = sec_str.parse::<i64>().ok()?;
    if !(0..=999_999).contains(&h) || !(0..=999_999).contains(&m)
        || (parts.len() == 3 && m >= 60) || !(0..60).contains(&sec)
    {
        return None;
    }
    let digit_len = ms_str.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len == 0 {
        return None;
    }
    let digits = &ms_str[..digit_len.min(3)];
    let ms_norm = match digits.len() {
        1 => digits.parse::<i64>().ok()? * 100,
        2 => digits.parse::<i64>().ok()? * 10,
        _ => digits.parse::<i64>().ok()?,
    };
    Some(h * 3_600_000 + m * 60_000 + sec * 1_000 + ms_norm)
}

pub fn format_srt_time(ms: i64) -> String {
    let ms = ms.max(0);
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1_000;
    let rem = ms % 1_000;
    format!("{h:02}:{m:02}:{s:02},{rem:03}")
}

pub fn format_vtt_time(ms: i64) -> String {
    let ms = ms.max(0);
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1_000;
    let rem = ms % 1_000;
    format!("{h:02}:{m:02}:{s:02}.{rem:03}")
}

/// Parse ASS/SSA timestamp `H:MM:SS.cc` into milliseconds.
pub fn parse_ass_time(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.matches(':').count() != 2 || !s.contains('.') {
        return None;
    }
    parse_srt_vtt_time(s)
}

pub fn format_ass_time(ms: i64) -> String {
    let ms = ms.max(0);
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1_000;
    let cs = (ms % 1_000 + 5) / 10;
    let (s, m, h, cs) = if cs >= 100 {
        let total_s = ms / 1_000 + 1;
        (total_s % 60, (total_s / 60) % 60, total_s / 3600, 0)
    } else {
        (s, m, h, cs)
    };
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

pub(super) fn is_distributor_bumper_cue(start_ms: i64, text: &str) -> bool {
    if start_ms > 20_000 {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    const BUMPER_TAGS: &[&str] = &[
        "viz media",
        "crunchyroll",
        "funimation",
        "hidive",
        "sentai",
        "netflix",
        "aniplex",
        "bilibili",
        "muse ",
        "ani-one",
        "presented by",
        "subtitles by",
        "translated by",
        "encoded by",
        "synced by",
        "rips by",
    ];
    BUMPER_TAGS.iter().any(|tag| lower.contains(tag))
}

/// Extract timing spans from `.srt`, `.vtt`, or `.ass`/`.ssa` content via the shared cue parser.
pub fn parse_subtitle_spans(content: &str, ext: &str) -> Vec<Span> {
    let cues = parse_subtitle_cues_inner(content, ext, true);

    let mut spans: Vec<Span> = cues
        .into_iter()
        .filter(|c| {
            c.end_ms > c.start_ms
                && (c.end_ms - c.start_ms) <= 15_000
                && !is_distributor_bumper_cue(c.start_ms, &c.text)
        })
        .map(|c| Span {
            start_ms: c.start_ms,
            end_ms: c.end_ms,
        })
        .collect();

    spans.sort_by_key(|s| s.start_ms);
    let mut filtered: Vec<Span> = Vec::with_capacity(spans.len());
    for sp in spans {
        if let Some(last) = filtered.last() {
            if (sp.start_ms - last.start_ms).abs() < 40 && (sp.end_ms - last.end_ms).abs() < 40 {
                continue;
            }
        }
        filtered.push(sp);
    }
    filtered
}

/// Rewrite all cue timestamps in `.srt`, `.vtt`, or `.ass`/`.ssa` content using a per-cue mapper.
fn rewrite_subtitle_spans<F>(content: &str, ext: &str, map_pair: F) -> String
where
    F: Fn(i64, i64) -> (i64, i64),
{
    let ext_lower = ext.to_ascii_lowercase();
    let is_ass = matches!(ext_lower.as_str(), "ass" | "ssa");
    let is_vtt = ext_lower == "vtt";
    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let mut out_lines = Vec::new();
    for line in content.lines() {
        if is_ass {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix("Dialogue:") {
                let fields: Vec<&str> = rest.splitn(10, ',').collect();
                if fields.len() == 10 {
                    if let (Some(s), Some(e)) =
                        (parse_ass_time(fields[1]), parse_ass_time(fields[2]))
                    {
                        let (new_s, new_e) = map_pair(s, e);
                        let rebuilt = format!(
                            "Dialogue:{},{},{},{},{},{},{},{},{},{}",
                            fields[0],
                            format_ass_time(new_s),
                            format_ass_time(new_e),
                            fields[3],
                            fields[4],
                            fields[5],
                            fields[6],
                            fields[7],
                            fields[8],
                            fields[9]
                        );
                        out_lines.push(rebuilt);
                        continue;
                    }
                }
            }
            out_lines.push(line.to_string());
        } else if let Some((left, right)) = line.split_once("-->") {
            let mut right_parts = right.trim().splitn(2, char::is_whitespace);
            let right_time = right_parts.next().unwrap_or("");
            let right_extra = right_parts.next().unwrap_or("");
            if let (Some(s), Some(e)) = (parse_srt_vtt_time(left), parse_srt_vtt_time(right_time)) {
                let (new_s, new_e) = map_pair(s, e);
                let (fs, fe) = if is_vtt {
                    (format_vtt_time(new_s), format_vtt_time(new_e))
                } else {
                    (format_srt_time(new_s), format_srt_time(new_e))
                };
                if right_extra.is_empty() {
                    out_lines.push(format!("{fs} --> {fe}"));
                } else {
                    out_lines.push(format!("{fs} --> {fe} {right_extra}"));
                }
                continue;
            }
            out_lines.push(line.to_string());
        } else {
            out_lines.push(line.to_string());
        }
    }
    out_lines.join(line_ending)
}

/// Apply a scalar time mapping `map_fn(ms) -> new_ms` to `.srt`, `.vtt`, or `.ass`/`.ssa` content.
pub fn rewrite_subtitle_timestamps<F>(content: &str, ext: &str, map_fn: F) -> String
where
    F: Fn(i64) -> i64,
{
    rewrite_subtitle_spans(content, ext, |s, e| {
        let dur = (e - s).max(0);
        let new_s = map_fn(s).max(0);
        let new_e = map_fn(e).max(new_s + dur.min(100));
        (new_s, new_e)
    })
}

/// Rewrite subtitle timestamps with a piecewise `AlignmentModel`, shifting each cue's start and end
/// by the same segment offset at `start_ms` so cues straddling a commercial-break split never stretch or crush.
pub fn rewrite_subtitle_with_model(content: &str, ext: &str, model: &AlignmentModel) -> String {
    rewrite_subtitle_spans(content, ext, |s, e| {
        let dur = (e - s).max(0);
        let off = model.offset_at(s);
        let new_s = (s + off).max(0);
        let new_e = (e + off).max(new_s + dur.min(100));
        (new_s, new_e)
    })
}

/// Piecewise alignment result from Alass-style dynamic programming.
#[derive(Debug, Clone)]
pub struct AlignmentModel {
    /// Sorted list of `(split_start_target_ms, offset_ms)` segments.
    /// `new_time = old_time + offset_ms` for the active segment.
    pub segments: Vec<(i64, i64)>,
    pub primary_offset_ms: i64,
    pub matched_cues: usize,
}

impl AlignmentModel {
    pub fn offset_at(&self, t_ms: i64) -> i64 {
        let mut offset = self.primary_offset_ms;
        for &(seg_start, seg_off) in &self.segments {
            if t_ms >= seg_start {
                offset = seg_off;
            } else {
                break;
            }
        }
        offset
    }

    fn score(&self, cue: Span, reference: &[Span]) -> i64 {
        span_overlap_score(cue, self.offset_at(cue.start_ms), reference)
    }

    pub fn apply(&self, t_ms: i64) -> i64 {
        (t_ms + self.offset_at(t_ms)).max(0)
    }
}

/// Compute overlap score between `Span(s + offset, e + offset)` and sorted reference spans `ref_spans`.
fn span_overlap_score(sp: Span, offset_ms: i64, ref_spans: &[Span]) -> i64 {
    let s = sp.start_ms + offset_ms;
    let e = sp.end_ms + offset_ms;
    if e < 0 {
        // Penalize offsets that push leading dialogue lines into negative timestamps (< 0:00.000)
        return -400;
    }
    if let Some(first_ref) = ref_spans.first() {
        if e < first_ref.start_ms - 1_000 {
            // Penalize offsets that strand leading dialogue lines inside a silent pre-dialogue intro bumper
            return -300;
        }
    }
    // End times are not sorted for nested dialogue. Search by start, allowing
    // the full 15-second dialogue duration plus the scoring margin.
    let idx = ref_spans.partition_point(|r| r.start_ms < s - 15_500);
    let mut best = 0;
    for r in &ref_spans[idx..] {
        if r.start_ms > e + 500 {
            break;
        }
        let ov_s = s.max(r.start_ms);
        let ov_e = e.min(r.end_ms);
        let overlap = (ov_e - ov_s).max(0);
        // Also reward close start boundary alignment (within 250ms)
        let start_diff = (s - r.start_ms).abs();
        let start_bonus = (250 - start_diff).max(0) * 2;
        let score = overlap + start_bonus;
        if score > best {
            best = score;
        }
    }
    best
}

/// Align target subtitle spans against reference subtitle spans using:
/// 1. Coverage validation so partial/sparse torrent files or short sign tracks are rejected.
/// 2. Pairwise start-time difference histogram within ±35s to discover candidate constant offsets.
/// 3. Global 10ms refinement with strict confidence validation against `0ms` so clean subtitles are never warped.
pub fn align_subtitle_spans(target: &[Span], reference: &[Span]) -> Option<AlignmentModel> {
    if target.len() < 5 || reference.len() < 15 {
        return None;
    }

    let target_span_ms = target
        .last()
        .map(|s| s.end_ms)
        .unwrap_or(0)
        .saturating_sub(target.first().map(|s| s.start_ms).unwrap_or(0));
    let ref_span_ms = reference
        .last()
        .map(|s| s.end_ms)
        .unwrap_or(0)
        .saturating_sub(reference.first().map(|s| s.start_ms).unwrap_or(0));

    // Reject incomplete/sparse reference tracks when aligning a full-episode target (25+ lines)
    if target.len() >= 25 && (target_span_ms <= 0 || ref_span_ms < (target_span_ms * 55) / 100) {
        return None;
    }

    // Step 1: Build a histogram of start-time differences `r.start_ms - t.start_ms` in 50ms buckets
    // within [-35_000ms, +35_000ms] (covers distributor intro bumpers, sponsor cards, and prerolls).
    const MAX_SHIFT_MS: i64 = 35_000;
    const BUCKET_MS: i64 = 50;
    let mut hist: HashMap<i64, i64> = HashMap::new();

    for t in target {
        let lo = t.start_ms - MAX_SHIFT_MS;
        let hi = t.start_ms + MAX_SHIFT_MS;
        let start_idx = reference.partition_point(|r| r.start_ms < lo);
        for r in &reference[start_idx..] {
            if r.start_ms > hi {
                break;
            }
            let dur_diff = (t.len() - r.len()).abs();
            if dur_diff > 2_500 {
                continue;
            }
            let diff = r.start_ms - t.start_ms;
            let b = (diff
                + if diff >= 0 {
                    BUCKET_MS / 2
                } else {
                    -BUCKET_MS / 2
                })
                / BUCKET_MS;
            let weight = (1_500 - dur_diff / 2).max(200);
            for neighbor in [b - 1, b, b + 1] {
                let factor = if neighbor == b { 2 } else { 1 };
                *hist.entry(neighbor).or_insert(0) += weight * factor;
            }
        }
    }

    if hist.is_empty() {
        return None;
    }

    // Pick up to 9 distinct histogram peaks (at least 350ms apart), THEN ensure 0ms is included
    // as an unshifted baseline so real small offsets in (-350ms, +350ms) are never blocked.
    let mut ranked: Vec<(i64, i64)> = hist.into_iter().map(|(b, w)| (b * BUCKET_MS, w)).collect();
    ranked.sort_by_key(|&(off, weight)| (std::cmp::Reverse(weight), off.abs(), off));

    let mut candidates: Vec<i64> = Vec::with_capacity(10);
    for (off, _) in ranked {
        if candidates.iter().all(|&c| (c - off).abs() >= 350) {
            candidates.push(off);
            if candidates.len() >= 9 {
                break;
            }
        }
    }
    let appended_zero = !candidates.contains(&0);
    if appended_zero {
        candidates.push(0);
    }

    // Refine each histogram candidate to 10ms precision globally (keep explicit 0ms baseline exact).
    let mut best_global_off = 0i64;
    let mut best_global_score = i64::MIN;
    let mut refined: Vec<i64> = Vec::with_capacity(candidates.len() + 1);
    for (idx, &base) in candidates.iter().enumerate() {
        let is_exact_zero_baseline = appended_zero && idx + 1 == candidates.len();
        let radius = if is_exact_zero_baseline { 0 } else { 150 };
        let mut best_off = base;
        let mut best_score = i64::MIN;
        for delta in (-radius..=radius).step_by(10) {
            let off = base + delta;
            if off.abs() > MAX_SHIFT_MS {
                continue;
            }
            let sc: i64 = target
                .iter()
                .map(|&sp| span_overlap_score(sp, off, reference))
                .sum();
            if sc > best_score || (sc == best_score && off.abs() < best_off.abs()) {
                best_score = sc;
                best_off = off;
            }
        }
        if !refined.contains(&best_off) {
            refined.push(best_off);
        }
        if best_score > best_global_score
            || (best_score == best_global_score && best_off.abs() < best_global_off.abs())
        {
            best_global_score = best_score;
            best_global_off = best_off;
        }
    }
    if !refined.contains(&0) {
        refined.push(0);
    }
    let candidates = refined;

    let zero_score: i64 = target
        .iter()
        .map(|&sp| span_overlap_score(sp, 0, reference))
        .sum();

    // Step 2: Alass-style Viterbi / dynamic programming piecewise commercial-break segmentation
    // across the refined candidate offsets (`SPLIT_PENALTY` prevents false splits on jitter while
    // cleanly splitting at mid-episode sponsor / eyecatch breaks!).
    let mut supported_split = false;
    let segments: Vec<(i64, i64)> = if target.len() >= 20 && candidates.len() >= 2 {
        const SPLIT_PENALTY: i64 = 9_500;
        let n = target.len();
        let k_len = candidates.len();
        let mut dp = vec![i64::MIN / 4; k_len];
        let mut back = vec![vec![0usize; k_len]; n];

        for (k, &off) in candidates.iter().enumerate() {
            let prior = if off == best_global_off { 0 } else { -200 };
            dp[k] = span_overlap_score(target[0], off, reference) + prior;
        }

        for i in 1..n {
            let mut next_dp = vec![i64::MIN / 4; k_len];
            for (k, &off) in candidates.iter().enumerate() {
                let mut best_prev = k;
                let mut best_val = dp[k];
                for prev_k in 0..k_len {
                    if prev_k == k {
                        continue;
                    }
                    let switched = dp[prev_k] - SPLIT_PENALTY;
                    if switched > best_val {
                        best_val = switched;
                        best_prev = prev_k;
                    }
                }
                back[i][k] = best_prev;
                next_dp[k] = best_val + span_overlap_score(target[i], off, reference);
            }
            dp = next_dp;
        }

        let mut cur_k = (0..k_len).max_by_key(|&k| dp[k]).unwrap_or(0);
        let mut chosen_k = vec![0usize; n];
        for i in (0..n).rev() {
            chosen_k[i] = cur_k;
            if i > 0 {
                cur_k = back[i][cur_k];
            }
        }

        let mut segs: Vec<(i64, i64)> = Vec::new();
        let mut i = 0;
        while i < n {
            let k = chosen_k[i];
            let mut end = i + 1;
            while end < n && chosen_k[end] == k {
                end += 1;
            }
            // Recover the local peak when the much longer main segment biased
            // global refinement. Keep short/noisy runs and ties unchanged.
            let base = candidates[k];
            let mut off = base;
            if end - i >= 5 && end - i < n {
                let score = |shift| target[i..end].iter()
                    .map(|&cue| span_overlap_score(cue, shift, reference)).sum::<i64>();
                let mut peak = score(base);
                for delta in (-300..=300).step_by(10) {
                    let shift = base + delta;
                    if shift.abs() <= MAX_SHIFT_MS {
                        let value = score(shift);
                        if value > peak {
                            peak = value;
                            off = shift;
                        }
                    }
                }
                // A short corrected scene cannot lift the entire episode by 18%.
                // Require a local gain above the split cost and strong coverage.
                if off != 0 {
                    let original = score(0);
                    let hits = target[i..end].iter()
                        .filter(|&&cue| span_overlap_score(cue, off, reference) > 250).count();
                    supported_split |= peak - original > SPLIT_PENALTY
                        && peak * 100 >= original * 118 && hits * 10 >= (end - i) * 7;
                }
            }
            if segs.last().map(|&(_, prev_off)| prev_off != off).unwrap_or(true) {
                let seg_start = if i == 0 { 0 } else { target[i].start_ms };
                segs.push((seg_start, off));
            }
            i = end;
        }
        segs
    } else {
        vec![(0, best_global_off)]
    };

    let primary_offset_ms = segments
        .first()
        .map(|&(_, off)| off)
        .unwrap_or(best_global_off);
    let mut model = AlignmentModel {
        segments,
        primary_offset_ms,
        matched_cues: 0,
    };

    // Judge the whole piecewise fit against leaving the original alone.
    let score: i64 = target.iter().map(|&sp| {
        model.score(sp, reference)
    }).sum();
    let local_gain = supported_split && model.segments.len() > 1 && score > zero_score;
    if score <= 0 || (!local_gain && score * 100 < zero_score * 118) {
        model.segments = vec![(0, 0)];
        model.primary_offset_ms = 0;
    }
    let matched_cues = target
        .iter()
        .filter(|&&sp| {
            model.score(sp, reference) > 250
        })
        .count();

    if matched_cues * 100 < target.len() * 30 {
        return None;
    }

    Some(AlignmentModel {
        matched_cues,
        ..model
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveMkvAlignOutcome {
    Aligned(f64),
    NoEmbeddedSubTracks,
    NotReady,
}

#[derive(Debug)]
pub(super) enum MkvExtractResult {
    Spans(Vec<Span>, String),
    NoSubTracks,
    InsufficientCues,
}

/// Non-destructively estimate a constant subtitle offset (in seconds) between external `target_cues`
/// and the embedded subtitle cues present in `video_path`, distinguishing 0-subtitle-track MKVs from
/// partially downloaded MKVs (`C-08`).
pub fn compute_live_mkv_cue_offset_outcome(
    target_cues: &[SubtitleCue],
    video_path: &Path,
) -> LiveMkvAlignOutcome {
    if target_cues.len() < 15 || !video_path.is_file() {
        return LiveMkvAlignOutcome::NotReady;
    }
    let ref_spans = match extract_mkv_subtitle_spans_classified(video_path) {
        Ok(MkvExtractResult::NoSubTracks) => return LiveMkvAlignOutcome::NoEmbeddedSubTracks,
        Ok(MkvExtractResult::InsufficientCues) | Err(_) => return LiveMkvAlignOutcome::NotReady,
        Ok(MkvExtractResult::Spans(spans, _)) => spans,
    };
    if ref_spans.len() < 12 {
        return LiveMkvAlignOutcome::NotReady;
    }
    let max_ref_ms = ref_spans.last().map(|s| s.end_ms).unwrap_or(0);
    if max_ref_ms < 45_000 {
        return LiveMkvAlignOutcome::NotReady;
    }

    let window_target: Vec<Span> = target_cues
        .iter()
        .filter(|c| {
            c.start_ms <= max_ref_ms + 25_000
                && c.end_ms > c.start_ms
                && !is_distributor_bumper_cue(c.start_ms, &c.text)
        })
        .map(|c| Span {
            start_ms: c.start_ms,
            end_ms: c.end_ms,
        })
        .collect();
    if window_target.len() < 12 {
        return LiveMkvAlignOutcome::NotReady;
    }

    const MAX_SHIFT_MS: i64 = 25_000;
    const BUCKET_MS: i64 = 50;
    let mut hist: HashMap<i64, i64> = HashMap::new();

    for t in &window_target {
        let lo = t.start_ms - MAX_SHIFT_MS;
        let hi = t.start_ms + MAX_SHIFT_MS;
        let start_idx = ref_spans.partition_point(|r| r.start_ms < lo);
        for r in &ref_spans[start_idx..] {
            if r.start_ms > hi {
                break;
            }
            let dur_diff = (t.len() - r.len()).abs();
            if dur_diff > 2_200 {
                continue;
            }
            let diff = r.start_ms - t.start_ms;
            let b = (diff
                + if diff >= 0 {
                    BUCKET_MS / 2
                } else {
                    -BUCKET_MS / 2
                })
                / BUCKET_MS;
            let weight = (1_500 - dur_diff / 2).max(200);
            for neighbor in [b - 1, b, b + 1] {
                let factor = if neighbor == b { 2 } else { 1 };
                *hist.entry(neighbor).or_insert(0) += weight * factor;
            }
        }
    }

    let mut ranked: Vec<(i64, i64)> = hist.into_iter().map(|(b, w)| (b * BUCKET_MS, w)).collect();
    ranked.sort_by_key(|&(off, weight)| (std::cmp::Reverse(weight), off.abs(), off));

    let mut candidates: Vec<i64> = ranked.into_iter().take(6).map(|(off, _)| off).collect();
    candidates.push(0);

    let mut best_off = 0i64;
    let mut best_score = i64::MIN;
    for base in candidates {
        for delta in (-150..=150).step_by(10) {
            let off = base + delta;
            let sc: i64 = window_target
                .iter()
                .map(|&sp| span_overlap_score(sp, off, &ref_spans))
                .sum();
            if sc > best_score || (sc == best_score && off.abs() < best_off.abs()) {
                best_score = sc;
                best_off = off;
            }
        }
    }

    if best_off.abs() < 300 {
        return LiveMkvAlignOutcome::Aligned(0.0);
    }

    let zero_score: i64 = window_target
        .iter()
        .map(|&sp| span_overlap_score(sp, 0, &ref_spans))
        .sum();
    if best_score < (zero_score * 125) / 100 {
        return LiveMkvAlignOutcome::NotReady;
    }

    let matched = window_target
        .iter()
        .filter(|&&sp| span_overlap_score(sp, best_off, &ref_spans) > 300)
        .count();
    if matched < 8 || matched < (window_target.len() * 35) / 100 {
        return LiveMkvAlignOutcome::NotReady;
    }

    LiveMkvAlignOutcome::Aligned(((best_off as f64 / 1000.0) * 10.0).round() / 10.0)
}

pub fn compute_live_mkv_cue_offset_sec(target_cues: &[SubtitleCue], video_path: &Path) -> Option<f64> {
    match compute_live_mkv_cue_offset_outcome(target_cues, video_path) {
        LiveMkvAlignOutcome::Aligned(off) => Some(off),
        LiveMkvAlignOutcome::NoEmbeddedSubTracks | LiveMkvAlignOutcome::NotReady => None,
    }
}

#[test]
fn containing_reference_cue_is_scored_even_when_inner_cues_have_ended() {
    let reference = [Span {start_ms: 0, end_ms: 9000},
        Span {start_ms: 1000, end_ms: 1500}, Span {start_ms: 2000, end_ms: 2500}];
    assert_eq!(span_overlap_score(Span {start_ms: 5000, end_ms: 6500}, 0, &reference), 1500);
}

#[test]
fn scoring_penalizes_dialogue_shifted_entirely_before_zero() {
    let model = AlignmentModel { segments: vec![(0,-3000)], primary_offset_ms: -3000, matched_cues: 0 };
    let cue = Span { start_ms: 500, end_ms: 1200 };
    assert_eq!(model.score(cue, &[cue]), -400);
}
