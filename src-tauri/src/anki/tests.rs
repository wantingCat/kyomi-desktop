use super::*;

#[test]
fn base64_matches_rfc4648_vectors() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    assert_eq!(encode_base64(&[0xff, 0xd8, 0xff, 0xe0]), "/9j/4A==");
}

#[test]
fn field_map_guesser_matches_kyomi_and_community_note_types() {
    let kyomi_fields: Vec<String> = KYOMI_MODEL_FIELDS.iter().map(|s| s.to_string()).collect();
    let km = guess_field_map(&kyomi_fields);
    assert_eq!(km.get("expression").map(String::as_str), Some("Expression"));
    assert_eq!(km.get("sentenceAudio").map(String::as_str), Some("SentenceAudio"));
    assert_eq!(km.get("sentenceCard").map(String::as_str), Some("SentenceCard"));

    // Lapis / JP Mining Note style fields
    let lapis: Vec<String> = [
        "Expression",
        "ExpressionReading",
        "ExpressionFurigana",
        "MainDefinition",
        "Sentence",
        "SentenceAudio",
        "ExpressionAudio",
        "Picture",
        "PitchPosition",
        "PitchCategories",
        "FreqSort",
        "MiscInfo",
        "IsSentenceCard",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let lm = guess_field_map(&lapis);
    assert_eq!(lm.get("expression").map(String::as_str), Some("Expression"));
    assert_eq!(lm.get("meaning").map(String::as_str), Some("MainDefinition"));
    assert_eq!(lm.get("screenshot").map(String::as_str), Some("Picture"));
    assert_eq!(lm.get("wordAudio").map(String::as_str), Some("ExpressionAudio"));
    assert_eq!(lm.get("sentenceCard").map(String::as_str), Some("IsSentenceCard"));
}

#[test]
fn html_formatters_escape_and_render_furigana_pitch_and_sentence() {
    let furigana = build_furigana_html(
        "昼寝",
        "ひるね",
        &[FuriganaSegment {
            text: "昼寝".into(),
            reading: Some("ひるね".into()),
        }],
    );
    assert_eq!(furigana, "<ruby>昼寝<rt>ひるね</rt></ruby>");

    let (pitch_html, pitch_type) = build_pitch_html(
        &[PitchAccent {
            reading: "ひるね".into(),
            downstep: 0,
        }],
        "ひるね",
    );
    assert_eq!(pitch_type, "heiban");
    assert!(pitch_html.contains("ac-mora-hi"));
    assert!(pitch_html.contains("[0] 平板"));

    let (_, atama) = classify_pitch("きょう", 1);
    assert_eq!(atama, "頭高");
    let (odaka_kind, _) = classify_pitch("はな", 2);
    assert_eq!(odaka_kind, "odaka");

    let sent = highlight_sentence_html("今日は<昼寝>をする。", Some("昼寝"), "昼寝");
    assert!(sent.contains("&lt;<b class=\"kyomi-target\">昼寝</b>&gt;"));
}

#[test]
fn ffmpeg_args_clamp_bounds_and_map_audio_stream_correctly() {
    let shot = build_screenshot_args("ep01.mkv", -5.0, 1280, "out.jpg");
    assert!(shot.contains(&"0.000".to_string()));
    assert!(shot.contains(&"scale='min(1280,iw)':-2".to_string()));

    let clip = build_dialogue_audio_args("ep01.mkv", 10.0, 13.0, 200, Some(2), "out.mp3");
    assert!(clip.contains(&"9.800".to_string()));
    assert!(clip.contains(&"3.400".to_string()));
    assert!(clip.contains(&"0:a:1?".to_string()));

    // Ultra-long subtitle clamped to 15.000s
    let long_clip = build_dialogue_audio_args("ep01.mkv", 10.0, 90.0, 200, None, "out.mp3");
    assert!(long_clip.contains(&"15.000".to_string()));
    assert!(long_clip.contains(&"0:a:0?".to_string()));
}

#[test]
fn animecards_template_supports_both_vocab_and_sentence_cards() {
    let front = kyomi_card_front_html();
    let back = kyomi_card_back_html();
    let css = kyomi_card_css();
    assert!(front.contains("{{#SentenceCard}}"));
    assert!(front.contains("{{^SentenceCard}}"));
    assert!(front.contains("{{^Sentence}}"));
    assert!(front.contains("{{Expression}}"));
    assert!(back.contains("{{Screenshot}}"));
    assert!(back.contains("{{SentenceAudio}}"));
    assert!(back.contains("{{WordAudio}}"));
    assert!(css.contains(".ac-pitch-heiban"));
    assert!(css.contains(".kyomi-target"));
}
