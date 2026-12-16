use super::*;

// ---------------------------------------------------------------------------
// Pure-Rust Matroska (.mkv) EBML Subtitle Cue Extractor
// ---------------------------------------------------------------------------

struct TrackedBufReader {
    inner: BufReader<File>,
    pos: u64,
}

impl TrackedBufReader {
    fn new(file: File) -> Self {
        Self {
            inner: BufReader::with_capacity(256 * 1024, file),
            pos: 0,
        }
    }

    #[inline]
    fn position(&self) -> u64 {
        self.pos
    }

    fn skip_to(&mut self, target: u64) -> std::io::Result<()> {
        if target <= self.pos {
            return Ok(());
        }
        let delta = target - self.pos;
        if let Ok(rel) = i64::try_from(delta) {
            self.inner.seek_relative(rel)?;
        } else {
            self.inner.seek(SeekFrom::Start(target))?;
        }
        self.pos = target;
        Ok(())
    }
}

impl Read for TrackedBufReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

/// Read an EBML variable-length integer (VINT).
/// If `keep_marker` is true, returns the raw Element ID (with the leading VINT marker bit intact).
/// If `keep_marker` is false, masks out the VINT marker bit to return the data size / value.
fn read_ebml_vint<R: Read>(r: &mut R, keep_marker: bool) -> std::io::Result<(u64, usize)> {
    let mut first = [0u8; 1];
    r.read_exact(&mut first)?;
    let b = first[0];
    if b == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "zero VINT prefix",
        ));
    }
    let len = b.leading_zeros() as usize + 1;
    if len > 8 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "VINT > 8 bytes",
        ));
    }
    let mask = if keep_marker {
        0xFFu8
    } else {
        (1u8 << (8 - len)) - 1
    };
    let mut val = (b & mask) as u64;
    if len > 1 {
        let mut buf = [0u8; 7];
        r.read_exact(&mut buf[..len - 1])?;
        for &byte in &buf[..len - 1] {
            val = (val << 8) | (byte as u64);
        }
    }
    Ok((val, len))
}

fn read_ebml_uint<R: Read>(r: &mut R, size: usize) -> std::io::Result<u64> {
    if size > 8 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "uint > 8 bytes",
        ));
    }
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf[..size])?;
    let mut val = 0u64;
    for &b in &buf[..size] {
        val = (val << 8) | (b as u64);
    }
    Ok(val)
}

fn decode_mkv_block_bytes(raw_bytes: &[u8]) -> Option<String> {
    if raw_bytes.is_empty() {
        return None;
    }

    if raw_bytes.len() >= 2 {
        let cmf = raw_bytes[0];
        let flg = raw_bytes[1];
        let is_zlib_header =
            (cmf & 0x0F) == 8 && (cmf >> 4) <= 7 && (u16::from_be_bytes([cmf, flg]) % 31 == 0);
        if is_zlib_header {
            let mut decoded = Vec::new();
            if flate2::read::ZlibDecoder::new(raw_bytes)
                .take(65_536)
                .read_to_end(&mut decoded)
                .is_ok()
                && !decoded.is_empty()
            {
                if let Ok(s) = String::from_utf8(decoded) {
                    return Some(s);
                }
            }
        }
    }

    if let Ok(s) = std::str::from_utf8(raw_bytes) {
        let has_binary_ctrl = s
            .bytes()
            .any(|b| b < 0x20 && b != b'\n' && b != b'\r' && b != b'\t' && b != 0);
        if !has_binary_ctrl {
            return Some(s.to_string());
        }
    }

    let mut decoded = Vec::new();
    if flate2::read::ZlibDecoder::new(raw_bytes)
        .take(65_536)
        .read_to_end(&mut decoded)
        .is_ok()
        && !decoded.is_empty()
    {
        return Some(String::from_utf8_lossy(&decoded).into_owned());
    }
    decoded.clear();
    if DeflateDecoder::new(raw_bytes)
        .take(65_536)
        .read_to_end(&mut decoded)
        .is_ok()
        && !decoded.is_empty()
    {
        return Some(String::from_utf8_lossy(&decoded).into_owned());
    }

    None
}

pub(super) fn clean_mkv_block_text(raw_bytes: &[u8], is_ass: bool) -> String {
    let Some(decoded) = decode_mkv_block_bytes(raw_bytes) else {
        return String::new();
    };
    let raw = decoded.trim_matches('\0').trim();
    if raw.is_empty() {
        return String::new();
    }
    if is_ass {
        let parts: Vec<&str> = raw.splitn(9, ',').collect();
        if parts.len() == 9 {
            let style = parts[2].trim().to_ascii_lowercase();
            let text_part = parts[8].trim();
            if text_part.contains("\\p1") || style.contains("sign") || style.contains("logo") {
                return String::new();
            }
            return strip_sub_markup(text_part, true);
        }
        strip_sub_markup(raw, true)
    } else {
        strip_sub_markup(raw, false)
    }
}

pub(super) const MAX_MKV_TIME_MS: i64 = i64::MAX / 4;

pub(super) fn open_shared_read(path: &Path) -> std::io::Result<File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ (0x01) | FILE_SHARE_WRITE (0x02) | FILE_SHARE_DELETE (0x04)
        opts.share_mode(0x07);
    }
    opts.open(path)
}

pub(super) fn read_bytes_shared(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = open_shared_read(path)?;
    let mut out = Vec::new();
    file.read_to_end(&mut out)?;
    Ok(out)
}

#[inline]
pub(super) fn scale_mkv_ticks_to_ms(cluster_ts: u64, rel_ts: i16, timestamp_scale: u64) -> i64 {
    let base = (cluster_ts as i128) + (rel_ts as i128);
    if base <= 0 {
        return 0;
    }
    let ns = (base as u128).saturating_mul(timestamp_scale as u128);
    let ms = ns / 1_000_000;
    ms.min(MAX_MKV_TIME_MS as u128) as i64
}

#[inline]
pub(super) fn scale_mkv_duration_to_ms(dur_ticks: u64, timestamp_scale: u64) -> i64 {
    let ns = (dur_ticks as u128).saturating_mul(timestamp_scale as u128);
    let ms = ns / 1_000_000;
    ms.min(MAX_MKV_TIME_MS as u128) as i64
}

pub(super) fn extract_mkv_subtitle_spans_classified(mkv_path: &Path) -> Result<MkvExtractResult> {
    let file = open_shared_read(mkv_path)?;
    let file_len = file.metadata()?.len();
    let mut reader = TrackedBufReader::new(file);

    // Verify EBML magic `0x1A45DFA3`
    let (ebml_id, _) = read_ebml_vint(&mut reader, true)?;
    if ebml_id != 0x1A45DFA3 {
        bail!("Not an EBML/Matroska file");
    }
    let (ebml_size, _) = read_ebml_vint(&mut reader, false)?;
    let ebml_end = reader.position().saturating_add(ebml_size).min(file_len);
    reader.skip_to(ebml_end)?;

    // Find Segment `0x18538067`
    let (seg_id, _) = read_ebml_vint(&mut reader, true)?;
    if seg_id != 0x18538067 {
        bail!("Matroska Segment not found");
    }
    let (_seg_size, _) = read_ebml_vint(&mut reader, false)?;

    let mut timestamp_scale: u64 = 1_000_000; // default 1ms in nanoseconds
    // (track_num, lang, is_ass)
    let mut sub_tracks: Vec<(u64, String, bool)> = Vec::new();
    let mut spans_by_track: HashMap<u64, Vec<Span>> = HashMap::new();
    let mut tracks_seen = false;
    let mut clusters_seen = 0usize;

    while reader.position() < file_len {
        let elem_pos = reader.position();
        let Ok((id, _)) = read_ebml_vint(&mut reader, true) else {
            break;
        };
        let Ok((size, _)) = read_ebml_vint(&mut reader, false) else {
            break;
        };
        let data_start = reader.position();
        let is_unknown_size = size == 0x00FF_FFFF_FFFF_FFFF || size == 0x7FFF_FFFF_FFFF_FFFF;
        let elem_end = if is_unknown_size {
            file_len
        } else {
            data_start.saturating_add(size).min(file_len)
        };

        match id {
            // Segment Info (0x1549A966)
            0x1549A966 => {
                while reader.position() < elem_end {
                    let sub_elem_pos = reader.position();
                    let Ok((sub_id, _)) = read_ebml_vint(&mut reader, true) else {
                        break;
                    };
                    let Ok((sub_sz, _)) = read_ebml_vint(&mut reader, false) else {
                        break;
                    };
                    let sub_start = reader.position();
                    let sub_end = sub_start.saturating_add(sub_sz).min(elem_end);
                    if sub_id == 0x2AD7B1 && sub_sz <= 8 && sub_end <= elem_end {
                        if let Ok(scale) = read_ebml_uint(&mut reader, sub_sz as usize) {
                            if scale > 0 {
                                timestamp_scale = scale;
                            }
                        }
                    }
                    if sub_end <= sub_elem_pos {
                        break;
                    }
                    let _ = reader.skip_to(sub_end);
                }
                let _ = reader.skip_to(elem_end);
            }
            // Tracks (0x1654AE6B)
            0x1654AE6B => {
                tracks_seen = true;
                while reader.position() < elem_end {
                    let entry_elem_pos = reader.position();
                    let Ok((entry_id, _)) = read_ebml_vint(&mut reader, true) else {
                        break;
                    };
                    let Ok((entry_sz, _)) = read_ebml_vint(&mut reader, false) else {
                        break;
                    };
                    let entry_start = reader.position();
                    let entry_end = entry_start.saturating_add(entry_sz).min(elem_end);
                    if entry_id == 0xAE {
                        let mut track_num = 0u64;
                        let mut track_type = 0u64;
                        let mut flag_forced = 0u64;
                        let mut lang = String::from("und");
                        let mut track_name: Option<String> = None;
                        let mut codec = String::new();
                        while reader.position() < entry_end {
                            let t_elem_pos = reader.position();
                            let Ok((tid, _)) = read_ebml_vint(&mut reader, true) else {
                                break;
                            };
                            let Ok((tsz, _)) = read_ebml_vint(&mut reader, false) else {
                                break;
                            };
                            let tstart = reader.position();
                            let tend = tstart.saturating_add(tsz).min(entry_end);
                            let avail = tend.saturating_sub(tstart);
                            match tid {
                                0xD7 if avail == tsz && tsz <= 8 => {
                                    track_num =
                                        read_ebml_uint(&mut reader, tsz as usize).unwrap_or(0)
                                }
                                0x83 if avail == tsz && tsz <= 8 => {
                                    track_type =
                                        read_ebml_uint(&mut reader, tsz as usize).unwrap_or(0)
                                }
                                0x55AA if avail == tsz && tsz <= 8 => {
                                    flag_forced =
                                        read_ebml_uint(&mut reader, tsz as usize).unwrap_or(0)
                                }
                                0x86 if avail == tsz && tsz <= 64 => {
                                    let mut b = vec![0u8; tsz as usize];
                                    if reader.read_exact(&mut b).is_ok() {
                                        codec = String::from_utf8_lossy(&b)
                                            .trim_matches('\0')
                                            .trim()
                                            .to_string();
                                    }
                                }
                                0x536E if avail == tsz && tsz <= 256 => {
                                    let mut b = vec![0u8; tsz as usize];
                                    if reader.read_exact(&mut b).is_ok() {
                                        let s = String::from_utf8_lossy(&b)
                                            .trim_matches('\0')
                                            .trim()
                                            .to_string();
                                        if !s.is_empty() {
                                            track_name = Some(s);
                                        }
                                    }
                                }
                                0x22B59C | 0x22B59D if avail == tsz && tsz <= 32 => {
                                    let mut b = vec![0u8; tsz as usize];
                                    if reader.read_exact(&mut b).is_ok() {
                                        let s = String::from_utf8_lossy(&b)
                                            .trim_matches('\0')
                                            .trim()
                                            .to_string();
                                        if !s.is_empty() {
                                            lang = s;
                                        }
                                    }
                                }
                                _ => {}
                            }
                            if tend <= t_elem_pos {
                                break;
                            }
                            let _ = reader.skip_to(tend);
                        }
                        let is_signs =
                            crate::player::is_signs_or_songs_title(track_name.as_deref());
                        if track_type == 0x11 && track_num > 0 && flag_forced == 0 && !is_signs {
                            let is_ass = codec.contains("ASS") || codec.contains("SSA");
                            sub_tracks.push((track_num, lang, is_ass));
                        }
                    }
                    if entry_end <= entry_elem_pos {
                        break;
                    }
                    let _ = reader.skip_to(entry_end);
                }
                let _ = reader.skip_to(elem_end);
                if sub_tracks.is_empty() {
                    return Ok(MkvExtractResult::NoSubTracks);
                }
            }
            // Cluster (0x1F43B675)
            0x1F43B675 => {
                clusters_seen += 1;
                if sub_tracks.is_empty() {
                    if !tracks_seen && clusters_seen > 4 && file_len > 2 * 1024 * 1024 {
                        return Ok(MkvExtractResult::NoSubTracks);
                    }
                    if elem_end <= elem_pos {
                        break;
                    }
                    let _ = reader.skip_to(elem_end);
                    continue;
                }
                let mut cluster_ts: u64 = 0;
                while reader.position() < elem_end {
                    let c_elem_pos = reader.position();
                    let Ok((cid, _)) = read_ebml_vint(&mut reader, true) else {
                        break;
                    };
                    let Ok((csz, _)) = read_ebml_vint(&mut reader, false) else {
                        break;
                    };
                    let cstart = reader.position();
                    let cend = cstart.saturating_add(csz).min(elem_end);
                    let cavail = cend.saturating_sub(cstart);
                    match cid {
                        // Cluster Timestamp (0xE7)
                        0xE7 if cavail == csz && csz <= 8 => {
                            cluster_ts =
                                read_ebml_uint(&mut reader, csz as usize).unwrap_or(0);
                        }
                        // SimpleBlock (0xA3)
                        0xA3 if cavail >= 4 => {
                            if let Ok((tnum, vlen)) = read_ebml_vint(&mut reader, false) {
                                if let Some(&(_, _, is_ass)) =
                                    sub_tracks.iter().find(|(n, _, _)| *n == tnum)
                                {
                                    let mut hdr = [0u8; 3];
                                    if reader.read_exact(&mut hdr).is_ok() {
                                        let rel_ts = i16::from_be_bytes([hdr[0], hdr[1]]);
                                        let start_ms =
                                            scale_mkv_ticks_to_ms(cluster_ts, rel_ts, timestamp_scale);
                                        let mut skip_bumper = false;
                                        if start_ms <= 20_000 {
                                            let payload_len = (cavail as usize)
                                                .saturating_sub(vlen.saturating_add(3));
                                            if payload_len > 0 && payload_len <= 4_096 {
                                                let mut payload = vec![0u8; payload_len];
                                                if reader.read_exact(&mut payload).is_ok() {
                                                    let txt =
                                                        clean_mkv_block_text(&payload, is_ass);
                                                    if is_distributor_bumper_cue(start_ms, &txt) {
                                                        skip_bumper = true;
                                                    }
                                                }
                                            }
                                        }
                                        if !skip_bumper {
                                            let end_ms =
                                                start_ms.saturating_add(2_200).min(MAX_MKV_TIME_MS);
                                            spans_by_track
                                                .entry(tnum)
                                                .or_default()
                                                .push(Span { start_ms, end_ms });
                                        }
                                    }
                                }
                            }
                        }
                        // BlockGroup (0xA0) — standard container for subtitle blocks with BlockDuration (0x9B)
                        0xA0 => {
                            let mut blk_track = 0u64;
                            let mut blk_rel_ts: i16 = 0;
                            let mut blk_dur_ticks: Option<u64> = None;
                            let mut blk_early_payload: Option<(Vec<u8>, bool)> = None;
                            while reader.position() < cend {
                                let b_elem_pos = reader.position();
                                let Ok((bid, _)) = read_ebml_vint(&mut reader, true) else {
                                    break;
                                };
                                let Ok((bsz, _)) = read_ebml_vint(&mut reader, false) else {
                                    break;
                                };
                                let bstart = reader.position();
                                let bend = bstart.saturating_add(bsz).min(cend);
                                let bavail = bend.saturating_sub(bstart);
                                match bid {
                                    // Block (0xA1)
                                    0xA1 if bavail >= 4 => {
                                        if let Ok((tnum, vlen)) = read_ebml_vint(&mut reader, false)
                                        {
                                            blk_track = tnum;
                                            if let Some(&(_, _, is_ass)) =
                                                sub_tracks.iter().find(|(n, _, _)| *n == tnum)
                                            {
                                                let mut hdr = [0u8; 3];
                                                if reader.read_exact(&mut hdr).is_ok() {
                                                    blk_rel_ts =
                                                        i16::from_be_bytes([hdr[0], hdr[1]]);
                                                    let est_start_ms = scale_mkv_ticks_to_ms(
                                                        cluster_ts,
                                                        blk_rel_ts,
                                                        timestamp_scale,
                                                    );
                                                    if est_start_ms <= 20_000 {
                                                        let payload_len = (bavail as usize)
                                                            .saturating_sub(vlen.saturating_add(3));
                                                        if payload_len > 0 && payload_len <= 4_096 {
                                                            let mut payload =
                                                                vec![0u8; payload_len];
                                                            if reader
                                                                .read_exact(&mut payload)
                                                                .is_ok()
                                                            {
                                                                blk_early_payload =
                                                                    Some((payload, is_ass));
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    // BlockDuration (0x9B)
                                    0x9B if bavail == bsz && bsz <= 8 => {
                                        blk_dur_ticks =
                                            read_ebml_uint(&mut reader, bsz as usize).ok();
                                    }
                                    _ => {}
                                }
                                if bend <= b_elem_pos {
                                    break;
                                }
                                let _ = reader.skip_to(bend);
                            }
                            if sub_tracks.iter().any(|(n, _, _)| *n == blk_track) {
                                let start_ms =
                                    scale_mkv_ticks_to_ms(cluster_ts, blk_rel_ts, timestamp_scale);
                                let skip_bumper = if let Some((payload, is_ass)) = blk_early_payload
                                {
                                    let txt = clean_mkv_block_text(&payload, is_ass);
                                    is_distributor_bumper_cue(start_ms, &txt)
                                } else {
                                    false
                                };
                                if !skip_bumper {
                                    let dur_ms = blk_dur_ticks
                                        .map(|d| scale_mkv_duration_to_ms(d, timestamp_scale))
                                        .unwrap_or(2_200)
                                        .clamp(100, 15_000);
                                    spans_by_track.entry(blk_track).or_default().push(Span {
                                        start_ms,
                                        end_ms: start_ms
                                            .saturating_add(dur_ms)
                                            .min(MAX_MKV_TIME_MS),
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                    if cend <= c_elem_pos {
                        break;
                    }
                    let _ = reader.skip_to(cend);
                }
                let _ = reader.skip_to(elem_end);
            }
            _ => {
                if elem_end <= elem_pos {
                    break;
                }
                let _ = reader.skip_to(elem_end);
            }
        }
    }

    if tracks_seen && sub_tracks.is_empty() {
        return Ok(MkvExtractResult::NoSubTracks);
    }

    // Pick the subtitle track with the most dialogue cues (dialogue tracks have 150-500 cues; sign tracks have <50)
    let mut best_track: Option<(u64, String, Vec<Span>)> = None;
    for (tnum, lang, _) in sub_tracks {
        if let Some(mut sp) = spans_by_track.remove(&tnum) {
            sp.sort_by_key(|s| s.start_ms);
            sp.dedup_by(|a, b| (a.start_ms - b.start_ms).abs() < 40);
            if sp.len() >= 12 {
                let is_better = match &best_track {
                    None => true,
                    Some((_, _, prev)) => sp.len() > prev.len(),
                };
                if is_better {
                    best_track = Some((tnum, lang, sp));
                }
            }
        }
    }

    match best_track {
        Some((tnum, lang, spans)) => Ok(MkvExtractResult::Spans(
            spans,
            format!("Embedded MKV subtitle track #{tnum} ({lang})"),
        )),
        None => Ok(MkvExtractResult::InsufficientCues),
    }
}

/// Extract subtitle timing spans `(start_ms, end_ms)` directly from a Matroska (`.mkv`) file
/// in pure Rust without needing `ffmpeg` or external binaries.
pub fn extract_mkv_subtitle_spans(mkv_path: &Path) -> Result<(Vec<Span>, String)> {
    match extract_mkv_subtitle_spans_classified(mkv_path)? {
        MkvExtractResult::Spans(spans, label) => Ok((spans, label)),
        MkvExtractResult::NoSubTracks => bail!("No embedded subtitle tracks in MKV"),
        MkvExtractResult::InsufficientCues => {
            bail!("No populated subtitle cues found inside MKV container")
        }
    }
}

/// True if an MKV `CodecID` represents a hoverable text subtitle format (`SRT`/`ASS`/`SSA`/`WebVTT`),
/// explicitly excluding image/bitmap subtitle formats like Blu-ray `S_HDMV/PGS` or DVD `S_VOBSUB`.
fn is_mkv_text_subtitle_codec(codec: &str) -> bool {
    let up = codec.trim().to_ascii_uppercase();
    if up.is_empty() {
        return false;
    }
    if up.contains("PGS")
        || up.contains("VOBSUB")
        || up.contains("DVBSUB")
        || up.contains("TEXTST")
        || up.contains("IMAGE")
    {
        return false;
    }
    up.starts_with("S_TEXT/")
        || up == "S_ASS"
        || up == "S_SSA"
        || up == "S_UTF8"
        || up == "S_WEBVTT"
}

/// True if an MKV subtitle track language/title identifies Japanese dialogue.
fn is_japanese_track_lang(lang: &str, track_name: Option<&str>) -> bool {
    let l = lang.trim().to_ascii_lowercase();
    if l == "jpn" || l == "ja" || l.starts_with("ja-") || l.starts_with("jpn-") {
        return true;
    }
    if (l.is_empty() || l == "und") && track_name.is_some() {
        let name = track_name.unwrap_or("").to_ascii_lowercase();
        if name.contains("japanese")
            || name.contains("日本語")
            || name.contains("[ja]")
            || name.contains("(ja)")
            || name.contains("[jpn]")
            || name.contains("(jpn)")
        {
            return true;
        }
    }
    false
}

/// Fast (<1 ms) pure-Rust Matroska header scan that checks whether `video_path` already contains an
/// inbuilt, hoverable Japanese text subtitle track (`S_TEXT/UTF8`, `S_TEXT/ASS`, `S_TEXT/SSA`, `S_TEXT/WEBVTT`).
/// Strictly ignores bitmap tracks (`S_HDMV/PGS`, `S_VOBSUB`), forced tracks, and Signs & Songs tracks.
pub fn has_embedded_ja_text_sub(video_path: &Path) -> bool {
    let is_mkv = video_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "mkv" | "mka" | "webm"))
        .unwrap_or(false);
    if !is_mkv {
        return false;
    }
    let Ok(file) = open_shared_read(video_path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    let file_len = meta.len();
    let mut reader = TrackedBufReader::new(file);

    let Ok((ebml_id, _)) = read_ebml_vint(&mut reader, true) else {
        return false;
    };
    if ebml_id != 0x1A45DFA3 {
        return false;
    }
    let Ok((ebml_size, _)) = read_ebml_vint(&mut reader, false) else {
        return false;
    };
    let ebml_end = reader.position().saturating_add(ebml_size).min(file_len);
    if reader.skip_to(ebml_end).is_err() {
        return false;
    }

    let Ok((seg_id, _)) = read_ebml_vint(&mut reader, true) else {
        return false;
    };
    if seg_id != 0x18538067 {
        return false;
    }
    if read_ebml_vint(&mut reader, false).is_err() {
        return false;
    }

    let mut clusters_seen = 0usize;
    while reader.position() < file_len {
        let elem_pos = reader.position();
        let Ok((id, _)) = read_ebml_vint(&mut reader, true) else {
            break;
        };
        let Ok((size, _)) = read_ebml_vint(&mut reader, false) else {
            break;
        };
        let data_start = reader.position();
        let is_unknown_size = size == 0x00FF_FFFF_FFFF_FFFF || size == 0x7FFF_FFFF_FFFF_FFFF;
        let elem_end = if is_unknown_size {
            file_len
        } else {
            data_start.saturating_add(size).min(file_len)
        };

        match id {
            // Tracks (0x1654AE6B)
            0x1654AE6B => {
                while reader.position() < elem_end {
                    let entry_elem_pos = reader.position();
                    let Ok((entry_id, _)) = read_ebml_vint(&mut reader, true) else {
                        break;
                    };
                    let Ok((entry_sz, _)) = read_ebml_vint(&mut reader, false) else {
                        break;
                    };
                    let entry_start = reader.position();
                    let entry_end = entry_start.saturating_add(entry_sz).min(elem_end);
                    if entry_id == 0xAE {
                        let mut track_type = 0u64;
                        let mut flag_forced = 0u64;
                        let mut lang = String::from("und");
                        let mut track_name: Option<String> = None;
                        let mut codec = String::new();
                        while reader.position() < entry_end {
                            let t_elem_pos = reader.position();
                            let Ok((tid, _)) = read_ebml_vint(&mut reader, true) else {
                                break;
                            };
                            let Ok((tsz, _)) = read_ebml_vint(&mut reader, false) else {
                                break;
                            };
                            let tstart = reader.position();
                            let tend = tstart.saturating_add(tsz).min(entry_end);
                            let avail = tend.saturating_sub(tstart);
                            match tid {
                                0x83 if avail == tsz && tsz <= 8 => {
                                    track_type =
                                        read_ebml_uint(&mut reader, tsz as usize).unwrap_or(0)
                                }
                                0x55AA if avail == tsz && tsz <= 8 => {
                                    flag_forced =
                                        read_ebml_uint(&mut reader, tsz as usize).unwrap_or(0)
                                }
                                0x86 if avail == tsz && tsz <= 64 => {
                                    let mut b = vec![0u8; tsz as usize];
                                    if reader.read_exact(&mut b).is_ok() {
                                        codec = String::from_utf8_lossy(&b)
                                            .trim_matches('\0')
                                            .trim()
                                            .to_string();
                                    }
                                }
                                0x536E if avail == tsz && tsz <= 256 => {
                                    let mut b = vec![0u8; tsz as usize];
                                    if reader.read_exact(&mut b).is_ok() {
                                        let s = String::from_utf8_lossy(&b)
                                            .trim_matches('\0')
                                            .trim()
                                            .to_string();
                                        if !s.is_empty() {
                                            track_name = Some(s);
                                        }
                                    }
                                }
                                0x22B59C | 0x22B59D if avail == tsz && tsz <= 32 => {
                                    let mut b = vec![0u8; tsz as usize];
                                    if reader.read_exact(&mut b).is_ok() {
                                        let s = String::from_utf8_lossy(&b)
                                            .trim_matches('\0')
                                            .trim()
                                            .to_string();
                                        if !s.is_empty() {
                                            lang = s;
                                        }
                                    }
                                }
                                _ => {}
                            }
                            if tend <= t_elem_pos {
                                break;
                            }
                            let _ = reader.skip_to(tend);
                        }
                        if track_type == 0x11
                            && flag_forced == 0
                            && !crate::player::is_signs_or_songs_title(track_name.as_deref())
                            && is_mkv_text_subtitle_codec(&codec)
                            && is_japanese_track_lang(&lang, track_name.as_deref())
                        {
                            return true;
                        }
                    }
                    if entry_end <= entry_elem_pos {
                        break;
                    }
                    let _ = reader.skip_to(entry_end);
                }
                return false;
            }
            0x1F43B675 => {
                clusters_seen += 1;
                if clusters_seen >= 4 {
                    return false;
                }
                if elem_end <= elem_pos {
                    break;
                }
                if reader.skip_to(elem_end).is_err() {
                    break;
                }
            }
            _ => {
                if elem_end <= elem_pos {
                    break;
                }
                if reader.skip_to(elem_end).is_err() {
                    break;
                }
            }
        }
    }
    false
}
