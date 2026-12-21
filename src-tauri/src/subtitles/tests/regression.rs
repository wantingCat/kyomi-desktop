use super::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/subtitle_cases.json")).unwrap()
}

#[test]
fn timestamps_match_mobile() {
    for (input, expected) in fixture()["timestamps"].as_object().unwrap() {
        assert_eq!(parse_srt_vtt_time(input), expected.as_i64(), "{input}");
    }
}

#[test]
fn releases_match_mobile() {
    for (input, expected) in fixture()["episodes"].as_object().unwrap() {
        assert_eq!(
            parse_subtitle_filename(input).unwrap().episode,
            expected.as_i64(),
            "{input}"
        );
    }
}

#[test]
fn huge_or_negative_ass_times_do_not_overflow() {
    for s in [
        "999999999999999:00:00.0",
        "-1:00:00.5",
        "0:00:61.0",
        "0:60:00.5",
    ] {
        assert_eq!(parse_ass_time(s), None, "{s}");
    }
}

#[test]
fn missing_blank_lines_do_not_leak_sequence_numbers() {
    let cues = parse_subtitle_cues(
        "1\n00:01.0 --> 00:02.0\nfirst\n2\n00:02.0 --> 00:03.0\nsecond",
        "srt",
    );
    assert_eq!(cues.len(), 2);
    assert_eq!(cues[0].text, "first");
}

#[test]
fn invalid_cues_do_not_swallow_following_dialogue() {
    let cues = parse_subtitle_cues(
        "00:10.0 --> 00:02.0\nbad\n\n00:02.0 --> 00:03.0\ngood",
        "vtt",
    );
    assert_eq!(cues.len(), 1);
    assert_eq!(cues[0].text, "good");
}

#[test]
fn ass_spoken_styles_are_not_substring_matches_for_endings() {
    let ass = "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Red,actor,0,0,0,,spoken\nDialogue: 0,0:00:03.00,0:00:04.00,Signs,,0,0,0,,sign";
    let spans = parse_subtitle_spans(ass, "ass");
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].start_ms, 1000);
}

#[test]
fn rejects_signs_only_as_alignment_source() {
    let ass = "[Events]\nDialogue: 0,0:00:03.00,0:00:04.00,Signs,,0,0,0,,sign";
    assert!(parse_subtitle_spans(ass, "ass").is_empty());
    assert_eq!(parse_subtitle_cues(ass, "ass").len(), 1);
}

fn target(season: i64, n: i64, tv: i64) -> KnownEpisodeTarget {
    KnownEpisodeTarget {
        number: n,
        ep_key: n.to_string(),
        tvdb_episode: Some(tv),
        tvdb_season: Some(season),
        absolute_number: None,
        video_path: format!("s{season}e{n}.mkv"),
    }
}

#[test]
fn explicit_season_beats_same_episode_in_another_season() {
    let targets = [target(1, 1, 1), target(2, 2, 1)];
    assert_eq!(
        resolve_episode_target(Some(2), 1, &targets, 0)
            .unwrap()
            .0
            .number,
        2
    );
}

#[test]
fn wrong_season_is_not_a_direct_match() {
    assert!(resolve_episode_target(Some(1), 1, &[target(2, 1, 1)], 0).is_err());
}

#[test]
fn duplicate_season_matches_are_ambiguous() {
    assert!(resolve_episode_target(Some(2), 1, &[target(2, 1, 1), target(2, 2, 1)], 0).is_err());
}

#[test]
fn unknown_season_metadata_still_allows_matching() {
    let mut item = target(2, 3, 3);
    item.tvdb_season = None;
    assert_eq!(
        resolve_episode_target(Some(2), 3, &[item], 0)
            .unwrap()
            .0
            .number,
        3
    );
}

#[test]
fn recap_is_not_rounded_down_to_regular_episode() {
    for stem in ["Show - 12.5.ja", "Show S01E12.5.en", "12.5.jpn"] {
        assert_eq!(extract_sub_episode(stem).1, None, "{stem}");
    }
}

#[test]
fn preserve_vtt_cue_settings_when_shifting() {
    let shifted = rewrite_subtitle_timestamps(
        "00:01.000 --> 00:02.000 align:start position:50%",
        "vtt",
        |ms| ms + 500,
    );
    assert!(shifted.contains("01.500"));
    assert!(shifted.contains("align:start position:50%"));
}

#[test]
fn shifts_clamp_at_zero_and_preserve_positive_duration() {
    let shifted =
        rewrite_subtitle_timestamps("00:01.000 --> 00:02.000\nline", "srt", |ms| ms - 5000);
    let cues = parse_subtitle_cues(&shifted, "srt");
    assert_eq!(cues[0].start_ms, 0);
    assert!(cues[0].end_ms > 0);
}

#[test]
fn tiny_target_never_warps() {
    let reference: Vec<_> = (0..30)
        .map(|i| Span {
            start_ms: i * 2000,
            end_ms: i * 2000 + 1000,
        })
        .collect();
    assert!(align_subtitle_spans(&reference[..4], &reference).is_none());
}

#[test]
fn language_tag_nearest_extension_wins() {
    assert_eq!(
        detect_sub_language("English Title - 02.jpn.cc").as_deref(),
        Some("ja")
    );
    assert_eq!(
        detect_sub_language("Japanese Show - 01.eng").as_deref(),
        Some("en")
    );
}

#[test]
fn special_or_audio_channel_words_do_not_reject_regular_episodes() {
    let regular_cases = [
        ("Special A - 01.ja", Some(1)),
        ("Show - 02 - Special Grade.ja", Some(2)),
        ("Show - 05 - Special Training.ja", Some(5)),
        ("Show - 01 [Special Edition].ja", Some(1)),
        ("[SP] Show - 01.ja", Some(1)),
        ("Show - 01 [BluRay 1080p - 5.1].ja", Some(1)),
        ("Show [BluRay - 2.0] - 04.ja", Some(4)),
    ];
    for (stem, expected) in regular_cases {
        assert_eq!(extract_sub_episode(stem).1, expected, "{stem}");
    }
    let non_regular_cases = [
        "Show OVA 01.ja",
        "Show - Special 2.ja",
        "Show SP01.ja",
        "Show - OAD 01.ja",
        "Show - 12.5.ja",
        "Show S01E12.5.en",
        "12.5.jpn",
    ];
    for stem in non_regular_cases {
        assert_eq!(extract_sub_episode(stem).1, None, "{stem}");
    }
}

#[test]
fn aligns_small_sub_350ms_offsets_cleanly() {
    let reference: Vec<Span> = (0..40)
        .map(|i| Span {
            start_ms: 10_000 + i * 2_000,
            end_ms: 10_000 + i * 2_000 + 800,
        })
        .collect();
    for shift in [220_i64, -210_i64] {
        let target: Vec<Span> = reference
            .iter()
            .map(|r| Span {
                start_ms: r.start_ms - shift,
                end_ms: r.end_ms - shift,
            })
            .collect();
        let model = align_subtitle_spans(&target, &reference).expect("should align small offset");
        assert!(
            (model.primary_offset_ms - shift).abs() <= 20,
            "expected ~{shift}ms, got {}ms",
            model.primary_offset_ms
        );
    }
}

#[test]
fn piecewise_model_rewrite_preserves_cue_duration_across_split() {
    let model = AlignmentModel {
        segments: vec![(0, -12_500), (600_000, 4_500)],
        primary_offset_ms: -12_500,
        matched_cues: 30,
    };
    let srt = "1\n00:09:59,000 --> 00:10:02,000\nBridging line\n\n2\n00:10:05,000 --> 00:10:07,000\nAfter split\n";
    let rewritten = rewrite_subtitle_with_model(srt, "srt", &model);
    let cues = parse_subtitle_cues(&rewritten, "srt");
    assert_eq!(cues.len(), 2);
    // Cue 1 starts before 600_000 -> shifted cleanly by -12_500 preserving its 3000ms duration
    assert_eq!(cues[0].start_ms, 586_500);
    assert_eq!(cues[0].end_ms, 589_500);
    // Cue 2 starts after 600_000 -> shifted cleanly by +4_500
    assert_eq!(cues[1].start_ms, 609_500);
    assert_eq!(cues[1].end_ms, 611_500);
}

#[test]
fn dotted_release_tags_are_not_recaps() {
    for tag in ["1080p", "10bit", "1920x1080", "720i"] {
        assert_eq!(extract_sub_episode(&format!("Show.S02E03.{tag}.ja")), (Some(2), Some(3)));
    }
    for stem in ["Show.S02E03.5.ja", "Show.E03.5v2", "03.5"] {
        assert_eq!(extract_sub_episode(stem).1, None);
    }
}

#[test]
fn dotted_years_and_codecs_are_distinct_from_recap_fractions() {
    for tag in ["2024.1080p", "1080", "264", "10bit"] {
        assert_eq!(extract_sub_episode(&format!("Show.S01E01.{tag}.ja")), (Some(1), Some(1)));
    }
    for tag in ["5(1080p)", "25.ja", "5v2[BD]"] {
        assert_eq!(extract_sub_episode(&format!("Show.S01E12.{tag}")), (None, None));
    }
}
