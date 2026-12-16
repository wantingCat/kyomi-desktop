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
