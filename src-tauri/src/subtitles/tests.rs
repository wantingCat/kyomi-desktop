use super::*;

#[test]
fn parses_subtitle_filenames_and_languages() {
    // 1. Apothecary Diaries Netflix absolute S02E25 with [cc]
    let p1 =
        parse_subtitle_filename("薬屋のひとりごと.S02E25.猫猫と毛毛.WEBRip.Netflix.ja[cc].srt")
            .unwrap();
    assert_eq!(p1.season, Some(2));
    assert_eq!(p1.episode, Some(25));
    assert_eq!(p1.lang.as_deref(), Some("ja"));
    assert!(p1.cc);
    assert_eq!(p1.ext, "srt");

    // 2. Azumanga Daioh #08
    let p2 = parse_subtitle_filename("Azumanga Daioh #08 [DVD].ja.ass").unwrap();
    assert_eq!(p2.episode, Some(8));
    assert_eq!(p2.lang.as_deref(), Some("ja"));
    assert!(!p2.cc);

    // 3. Bare 25.ja.srt
    let p3 = parse_subtitle_filename("25.ja.srt").unwrap();
    assert_eq!(p3.episode, Some(25));
    assert_eq!(p3.lang.as_deref(), Some("ja"));

    // 4. Dash pattern must NOT read "- 1080p" as episode 1080
    let p4 = parse_subtitle_filename("[ReleaseGroup] Frieren - 14 (1080p) [ABCD1234].jpn.ass")
        .unwrap();
    assert_eq!(p4.episode, Some(14));
    assert_eq!(p4.lang.as_deref(), Some("ja"));

    // 5. Movie or title with "- 1080p" and no episode number
    let p5 = parse_subtitle_filename("Look Back (2024) - 1080p.ja.srt").unwrap();
    assert_eq!(p5.episode, None);

    // 6. Strict CC detection does not false-trigger on words containing "cc"
    let p6 = parse_subtitle_filename("Eccentric Family - 03.ja.srt").unwrap();
    assert!(!p6.cc);
    assert_eq!(p6.episode, Some(3));
}

#[test]
fn resolves_absolute_episode_numbers_via_anizip_and_offset() {
    let targets = vec![
        KnownEpisodeTarget {
            ep_key: "1".into(),
            number: 1,
            tvdb_season: Some(2),
            tvdb_episode: Some(1),
            absolute_number: Some(25),
            video_path: r"C:\Anime\Kusuriya S2\01.mkv".into(),
        },
        KnownEpisodeTarget {
            ep_key: "2".into(),
            number: 2,
            tvdb_season: Some(2),
            tvdb_episode: Some(2),
            absolute_number: Some(26),
            video_path: r"C:\Anime\Kusuriya S2\02.mkv".into(),
        },
    ];

    // Absolute S02E25 -> resolves to Ep 1
    let (t, note) = resolve_episode_target(Some(2), 25, &targets, 24).unwrap();
    assert_eq!(t.ep_key, "1");
    assert!(note.unwrap().contains("Absolute #25"));

    // Bare 26.ja.srt -> resolves to Ep 2
    let (t2, _) = resolve_episode_target(None, 26, &targets, 24).unwrap();
    assert_eq!(t2.ep_key, "2");

    // Absolute #12 belongs to Season 1 -> rejected with clear reason
    let err = resolve_episode_target(None, 12, &targets, 24).unwrap_err();
    assert!(err.contains("earlier season"));
}

#[test]
fn aligns_constant_and_piecewise_eyecatch_subtitle_shifts() {
    // Reference spans: 20 cues before commercial break (t = 10s..110s) and 20 cues after (t = 200s..300s)
    let mut reference = Vec::new();
    for i in 0..20 {
        let s = 10_000 + i * 5_000;
        reference.push(Span {
            start_ms: s,
            end_ms: s + 2_200,
        });
    }
    for i in 0..20 {
        let s = 200_000 + i * 5_000;
        reference.push(Span {
            start_ms: s,
            end_ms: s + 2_200,
        });
    }

    // Case A: Target subtitle is shifted by -2450ms (needs +2450ms to match reference)
    let target_const: Vec<Span> = reference
        .iter()
        .map(|r| Span {
            start_ms: r.start_ms - 2_450,
            end_ms: r.end_ms - 2_450,
        })
        .collect();
    let model_a = align_subtitle_spans(&target_const, &reference).unwrap();
    assert!(
        (model_a.primary_offset_ms - 2_450).abs() <= 20,
        "got {}",
        model_a.primary_offset_ms
    );
    assert!(model_a.matched_cues >= 35);

    // Case B: Piecewise commercial-break shift!
    // First half is off by +1500ms, second half has an extra 6000ms sponsor/eyecatch break (+7500ms total)
    let mut target_split = Vec::new();
    for r in &reference[..20] {
        target_split.push(Span {
            start_ms: r.start_ms - 1_500,
            end_ms: r.end_ms - 1_500,
        });
    }
    for r in &reference[20..] {
        target_split.push(Span {
            start_ms: r.start_ms - 7_500,
            end_ms: r.end_ms - 7_500,
        });
    }
    let model_b = align_subtitle_spans(&target_split, &reference).unwrap();
    assert!(
        model_b.segments.len() >= 2,
        "Expected piecewise split, got {:?}",
        model_b.segments
    );
    let mapped_first = model_b.apply(target_split[0].start_ms);
    let mapped_last = model_b.apply(target_split[39].start_ms);
    assert!((mapped_first - reference[0].start_ms).abs() <= 30);
    assert!((mapped_last - reference[39].start_ms).abs() <= 30);
}

#[test]
fn subtitle_replacement_preserves_previous_file_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("episode.ja.srt");
    write_subtitle(&path, b"original").unwrap();
    assert!(write_subtitle(&path, b"").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    write_subtitle(&path, b"updated").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"updated");
}

#[test]
fn rewrites_srt_and_ass_preserving_formatting() {
    let srt = "1\r\n00:00:05,000 --> 00:00:07,500\r\nこんにちは\r\n";
    let out_srt = rewrite_subtitle_timestamps(srt, "srt", |ms| ms + 2_150);
    assert!(out_srt.contains("00:00:07,150 --> 00:00:09,650"));
    assert!(out_srt.contains("こんにちは"));

    let ass = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:10.00,0:00:12.50,Default,,0,0,0,,{\\blur2}猫猫（マオマオ）";
    let out_ass = rewrite_subtitle_timestamps(ass, "ass", |ms| ms - 1_250);
    assert!(out_ass.contains(
        "Dialogue: 0,0:00:08.75,0:00:11.25,Default,,0,0,0,,{\\blur2}猫猫（マオマオ）"
    ));
}

#[test]
fn decompresses_zlib_mkv_ass_and_utf8_blocks() {
    use std::io::Write;
    let raw_ass = "0,0,Default,,0,0,0,,{\\blur1.5}魔法使いフリーレン\\N新しい旅";
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(raw_ass.as_bytes()).unwrap();
    let compressed = enc.finish().unwrap();

    // Starts with `0x78 0x9C` (`x...`)
    assert_eq!(compressed[0], 0x78);

    let cleaned = clean_mkv_block_text(&compressed, true);
    assert_eq!(cleaned, "魔法使いフリーレン\n新しい旅");
}

#[test]
fn parses_timestamps_with_trailing_non_ascii_and_rejects_malformed_zips() {
    assert_eq!(parse_srt_vtt_time("00:01:02,5（注）"), Some(62_500));
    assert_eq!(parse_srt_vtt_time("01:02.34日本語"), Some(62_340));
    assert_eq!(parse_ass_time("0:01:02.5（注）"), Some(62_500));
    assert_eq!(parse_ass_time("0:01:02.75テスト"), Some(62_750));

    // Malformed EOCD / central directory offsets must never panic
    let mut fake_zip = vec![0u8; 30];
    fake_zip[8..12].copy_from_slice(b"PK\x05\x06");
    fake_zip[18..20].copy_from_slice(&5u16.to_le_bytes());
    fake_zip[24..28].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    assert!(iter_zip_entries(&fake_zip).is_err());
}

#[test]
fn preserves_portable_sidecars_across_watched_state_and_schedules_airing_retries() {
    let conn = Connection::open_in_memory().unwrap();
    db::migrate_for_tests(&conn).unwrap();

    let tmp_dir = std::env::temp_dir().join(format!("kyomi_sub_test_{}", db::random_hex_token(6)));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let mkv_file = tmp_dir.join("Show - 01.mkv");
    let original_mkv_bytes = b"untouched-matroska-bytes";
    std::fs::write(&mkv_file, original_mkv_bytes).unwrap();

    let sidecar_path = build_target_sub_path(&mkv_file, "ja", false, "srt");
    assert_eq!(sidecar_path, tmp_dir.join("Show - 01.ja.srt"));
    std::fs::write(&sidecar_path, "1\n00:00:01,000 --> 00:00:03,000\nフリーレン\n").unwrap();

    // MKV file is 100% untouched
    assert_eq!(std::fs::read(&mkv_file).unwrap(), original_mkv_bytes);
    assert_eq!(discover_existing_ja_sidecar(&mkv_file), Some(sidecar_path.clone()));

    let sidecar_str = sidecar_path.to_string_lossy().to_string();
    upsert_linked_subtitle(&conn, 154587, "1", &sidecar_str, "ja", false, "jimaku", true, Some(250)).unwrap();

    // Even after episode is marked watched, portable `.ja.srt` sidecar next to `.mkv` stays intact!
    conn.execute(
        "INSERT INTO watch_state (anilist_id, ep_key, watched_at) VALUES (154587, '1', 1700000000)",
        [],
    )
    .unwrap();
    assert_eq!(cleanup_watched_subtitles(&conn, &tmp_dir), 0);
    assert!(sidecar_path.is_file());
    assert!(has_saved_subtitle(&conn, 154587, "1"));

    // Verify exponential airing retry schedule: 30m for first 24h, 6h for next 3d, None after 4d
    let t0 = 1_700_000_000;
    assert_eq!(compute_next_jimaku_retry_delay(t0, t0 + 600), Some(1800));
    assert_eq!(compute_next_jimaku_retry_delay(t0, t0 + 86_400 + 60), Some(6 * 3600));
    assert_eq!(compute_next_jimaku_retry_delay(t0, t0 + 4 * 86_400 + 1), None);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn vtt_reference_retiming_handles_short_timestamps_and_commercial_breaks() {
    let mut vtt = String::from("WEBVTT\n\n");
    let mut jp_ass = String::from(
        "[Script Info]\nTitle: JP Broadcast\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );

    // Stream WebVTT uses short `MM:SS.mmm` timestamps with `<c.yellow>` markup and cue settings
    // JP broadcast `.ass` starts 3.20s earlier in Part A and has a +10.00s sponsor/commercial break at line 20
    for i in 0..40 {
        let ref_start_ms = 5_000 + i * 4_100 + ((i * 733) % 1_700);
        let ref_end_ms = ref_start_ms + 1_400 + ((i * 317) % 1_500);
        let m1 = ref_start_ms / 60_000;
        let s1 = (ref_start_ms % 60_000) / 1_000;
        let ms1 = ref_start_ms % 1_000;
        let m2 = ref_end_ms / 60_000;
        let s2 = (ref_end_ms % 60_000) / 1_000;
        let ms2 = ref_end_ms % 1_000;
        vtt.push_str(&format!(
            "{m1:02}:{s1:02}.{ms1:03} --> {m2:02}:{s2:02}.{ms2:03} line:85%\n<c.white>English cue {i}</c>\n\n"
        ));

        let jp_shift = if i < 20 { -3_200 } else { 6_800 };
        let jp_s = ref_start_ms + jp_shift;
        let jp_e = ref_end_ms + jp_shift;
        jp_ass.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,日本語のセリフ {i}\n",
            format_ass_time(jp_s),
            format_ass_time(jp_e)
        ));
    }

    let vtt_cues = parse_subtitle_cues(&vtt, "vtt");
    assert_eq!(vtt_cues.len(), 40);
    assert_eq!(vtt_cues[0].text, "English cue 0");

    let tmp_dir = std::env::temp_dir().join(format!("kura_vtt_retime_{}", now()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let jp_in = tmp_dir.join("ep1_orig.ass");
    let jp_out = tmp_dir.join("ep1_streamsync.ass");
    std::fs::write(&jp_in, jp_ass.as_bytes()).unwrap();

    let report =
        retime_subtitle_against_reference_cues(&jp_in, &vtt_cues, &jp_out, "Stream VTT")
            .unwrap();
    assert!(report.segments >= 2);
    assert!(report.matched_cues >= 35);

    let aligned_cues = parse_subtitle_file_cues(&jp_out);
    assert_eq!(aligned_cues.len(), 40);
    assert!((aligned_cues[0].start_ms - vtt_cues[0].start_ms).abs() <= 30);
    assert!((aligned_cues[39].start_ms - vtt_cues[39].start_ms).abs() <= 30);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn saturating_mkv_ebml_math_and_shared_read_allow_concurrent_rename() {
    // Huge EBML timestamps / scales saturate cleanly without panic or negative wrap
    assert_eq!(scale_mkv_ticks_to_ms(0, -500, 1_000_000), 0);
    assert_eq!(scale_mkv_ticks_to_ms(1_500, -500, 1_000_000), 1_000);
    let huge = scale_mkv_ticks_to_ms(u64::MAX, i16::MAX, u64::MAX);
    assert_eq!(huge, MAX_MKV_TIME_MS);
    let huge_dur = scale_mkv_duration_to_ms(u64::MAX, u64::MAX);
    assert_eq!(huge_dur, MAX_MKV_TIME_MS);

    // `open_shared_read` permits concurrent `std::fs::rename` even while handle is open on Windows
    let tmp_dir = std::env::temp_dir().join(format!(
        "kura_share_del_{}",
        crate::db::random_hex_token(6)
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let part_path = tmp_dir.join("ep01.mkv.part");
    let final_path = tmp_dir.join("ep01.mkv");
    std::fs::write(&part_path, b"matroska test payload").unwrap();

    let _open_reader = open_shared_read(&part_path).unwrap();
    std::fs::rename(&part_path, &final_path).unwrap();
    assert!(final_path.is_file());
    drop(_open_reader);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn detects_and_strips_bilingual_chinese_lines_safely() {
    assert!(is_likely_bilingual_or_chinese_filename("[Nekomoe kissaten] Show - 01 [JPSC].ass"));
    assert!(is_likely_bilingual_or_chinese_filename("Show.S01E01.CHS&JPN.ass"));
    assert!(!is_likely_bilingual_or_chinese_filename("Show - 01 (WEBRip).ja.srt"));

    // 1. Bilingual ASS with `\N` stacking (Chinese top, Japanese bottom)
    let bilingual_ass = "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,{\\an8}今天天气真好\\N今日はいい天気だね\nDialogue: 0,0:00:04.00,0:00:06.00,Default,,0,0,0,,快走吧\\N早く行こう\nDialogue: 0,0:00:07.00,0:00:09.00,Default,,0,0,0,,你在说什么\\N何を言ってるの\n";
    let (cleaned_ass, stripped_n) = strip_bilingual_chinese_lines(bilingual_ass, "ass");
    assert_eq!(stripped_n, 3);
    assert!(cleaned_ass.contains("今日はいい天気だね"));
    assert!(cleaned_ass.contains("{\\an8}"));
    assert!(!cleaned_ass.contains("今天天气真好"));
    assert!(!cleaned_ass.contains("快走吧"));

    // 2. Bilingual SRT (Line 1 Chinese, Line 2 Japanese)
    let bilingual_srt = "1\n00:00:01,000 --> 00:00:03,000\n今天天气真好\n今日はいい天気だね\n\n2\n00:00:04,000 --> 00:00:06,000\n快走吧\n早く行こう\n\n3\n00:00:07,000 --> 00:00:09,000\n你在说什么\n何を言ってるの\n";
    let (cleaned_srt, stripped_srt) = strip_bilingual_chinese_lines(bilingual_srt, "srt");
    assert_eq!(stripped_srt, 3);
    assert!(cleaned_srt.contains("今日はいい天気だね"));
    assert!(!cleaned_srt.contains("今天天气真好"));

    // 3. Pure Japanese multi-line SRT MUST remain 100% untouched!
    let pure_ja = "1\n00:00:01,000 --> 00:00:03,000\nお兄ちゃん\n待ってよ！\n\n2\n00:00:04,000 --> 00:00:06,000\n先生！\n大丈夫ですか？\n";
    let (untouched, cnt) = strip_bilingual_chinese_lines(pure_ja, "srt");
    assert_eq!(cnt, 0);
    assert_eq!(untouched, pure_ja);
}

fn ebml_vint_size(n: usize) -> Vec<u8> {
    if n < 0x7F {
        vec![0x80 | (n as u8)]
    } else {
        vec![0x40 | ((n >> 8) as u8), (n & 0xFF) as u8]
    }
}

fn ebml_elem(id_bytes: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(id_bytes);
    out.extend_from_slice(&ebml_vint_size(payload.len()));
    out.extend_from_slice(payload);
    out
}

fn build_synthetic_mkv(tracks: &[(&str, &str, Option<&str>, bool)]) -> Vec<u8> {
    let mut tracks_payload = Vec::new();
    for (i, (codec, lang, name, forced)) in tracks.iter().enumerate() {
        let mut te = Vec::new();
        te.extend_from_slice(&ebml_elem(&[0xD7], &[(i + 1) as u8])); // TrackNumber
        te.extend_from_slice(&ebml_elem(&[0x83], &[0x11])); // TrackType = subtitle
        if *forced {
            te.extend_from_slice(&ebml_elem(&[0x55, 0xAA], &[1]));
        }
        te.extend_from_slice(&ebml_elem(&[0x86], codec.as_bytes()));
        te.extend_from_slice(&ebml_elem(&[0x22, 0xB5, 0x9C], lang.as_bytes()));
        if let Some(n) = name {
            te.extend_from_slice(&ebml_elem(&[0x53, 0x6E], n.as_bytes()));
        }
        tracks_payload.extend_from_slice(&ebml_elem(&[0xAE], &te));
    }
    let tracks_elem = ebml_elem(&[0x16, 0x54, 0xAE, 0x6B], &tracks_payload);
    let seg_elem = ebml_elem(&[0x18, 0x53, 0x80, 0x67], &tracks_elem);
    let ebml_hdr = ebml_elem(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
    let mut file = Vec::new();
    file.extend_from_slice(&ebml_hdr);
    file.extend_from_slice(&seg_elem);
    file
}

#[test]
fn embedded_ja_text_sub_detector_accepts_text_and_rejects_bitmap_pgs() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "kyomi_mkv_ja_detect_{}",
        crate::db::random_hex_token(6)
    ));
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let mkv_ja_ass = tmp_dir.join("ja_ass.mkv");
    std::fs::write(
        &mkv_ja_ass,
        build_synthetic_mkv(&[("S_TEXT/ASS", "jpn", Some("Japanese"), false)]),
    )
    .unwrap();
    assert!(has_embedded_ja_text_sub(&mkv_ja_ass));

    let mkv_ja_srt = tmp_dir.join("ja_srt.mkv");
    std::fs::write(
        &mkv_ja_srt,
        build_synthetic_mkv(&[("S_TEXT/UTF8", "ja-JP", None, false)]),
    )
    .unwrap();
    assert!(has_embedded_ja_text_sub(&mkv_ja_srt));

    // Bitmap Blu-ray PGS Japanese subs cannot be hovered with Yomitan -> MUST return false!
    let mkv_pgs = tmp_dir.join("ja_pgs.mkv");
    std::fs::write(
        &mkv_pgs,
        build_synthetic_mkv(&[("S_HDMV/PGS", "jpn", Some("Japanese PGS"), false)]),
    )
    .unwrap();
    assert!(!has_embedded_ja_text_sub(&mkv_pgs));

    // Signs & Songs or English-only tracks -> MUST return false!
    let mkv_signs_and_eng = tmp_dir.join("signs_eng.mkv");
    std::fs::write(
        &mkv_signs_and_eng,
        build_synthetic_mkv(&[
            ("S_TEXT/ASS", "jpn", Some("Signs & Songs"), false),
            ("S_TEXT/ASS", "eng", Some("English"), false),
        ]),
    )
    .unwrap();
    assert!(!has_embedded_ja_text_sub(&mkv_signs_and_eng));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn local_subtitle_folder_matches_titles_guards_seasons_and_verifies_japanese() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "kyomi_local_subs_{}",
        crate::db::random_hex_token(6)
    ));
    let show1 = tmp_dir.join("Devilman - Crybaby");
    let bakuman_s1 = tmp_dir.join("Bakuman");
    let bakuman_s2 = tmp_dir.join("Bakuman 2nd Season");
    std::fs::create_dir_all(show1.join("Subs").join("Extracted EN subs")).unwrap();
    std::fs::create_dir_all(&bakuman_s1).unwrap();
    std::fs::create_dir_all(&bakuman_s2).unwrap();

    let en_srt = "1\n00:00:01,000 --> 00:00:03,000\nHello world this is English only.\n";
    let ja_srt = "1\n00:00:01,000 --> 00:00:03,000\nこの場所の景色を忘れないようにしよう。\n\n2\n00:00:04,000 --> 00:00:06,000\n明日もまたここで会おうね。\n";
    std::fs::write(
        show1.join("Subs").join("Extracted EN subs").join("ep03.srt"),
        en_srt,
    )
    .unwrap();
    std::fs::write(show1.join("Devilman Crybaby - 03.srt"), ja_srt).unwrap();
    std::fs::write(bakuman_s1.join("sub001.srt"), ja_srt).unwrap();
    std::fs::write(bakuman_s2.join("sub001.srt"), ja_srt).unwrap();

    let folders = vec![tmp_dir.to_string_lossy().to_string()];

    // Colon -> " - " punctuation rule matches cleanly
    let matched = find_matching_show_dirs_in_local_folders(
        &folders,
        &["DEVILMAN crybaby".into(), "Devilman: Crybaby".into()],
    );
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0], show1);

    let ep3 = find_local_folder_episode_subtitle(&matched, 3, "Devilman - 03");
    assert_eq!(ep3.unwrap(), show1.join("Devilman Crybaby - 03.srt"));

    // Season guard: Bakuman S1 must NOT match Bakuman 2nd Season, and vice versa
    let m_s1 = find_matching_show_dirs_in_local_folders(&folders, &["Bakuman.".into()]);
    assert_eq!(m_s1, vec![bakuman_s1]);
    let m_s2 = find_matching_show_dirs_in_local_folders(
        &folders,
        &["Bakuman. 2nd Season".into()],
    );
    assert_eq!(m_s2, vec![bakuman_s2]);

    let stats = inspect_local_subtitle_folder(&tmp_dir);
    assert!(stats.exists);
    assert_eq!(stats.title_count, 3);
    assert_eq!(stats.file_count, 3); // Extracted EN subs ignored!

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn shared_mobile_retiming_cases() {
    let cases: Vec<serde_json::Value> = serde_json::from_str(
        include_str!("../../tests/fixtures/retiming.json")
    ).unwrap();
    for case in cases {
        let rows: Vec<[i64; 3]> = serde_json::from_value(case["cues"].clone()).unwrap();
        let spans = |idx: usize| rows.iter().map(|r| Span {
            start_ms: r[idx], end_ms: r[idx] + r[2],
        }).collect::<Vec<_>>();
        let (target, reference) = (spans(0), spans(1));
        assert!(align_subtitle_spans(&target, &reference[..14]).is_none());
        let model = align_subtitle_spans(&target, &reference).unwrap();
        assert_eq!(serde_json::json!(model.segments.iter().map(|s| s.1).collect::<Vec<_>>()), case["offsets"]);
        for row in rows { assert_eq!(model.apply(row[0]), row[1]); }
    }
}

mod regression;
