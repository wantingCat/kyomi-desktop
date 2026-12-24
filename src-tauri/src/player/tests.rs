use super::*;

#[test]
fn threshold() {
    assert!(reached(1300.0, 1440.0, 0.9));
    assert!(!reached(1200.0, 1440.0, 0.9));
    assert!(!reached(10.0, 0.0, 0.9));
}

#[test]
fn resume_rules() {
    assert_eq!(resume_point(None, 0.9), 0.0);
    assert_eq!(resume_point(Some((10.0, 1440.0)), 0.9), 0.0); // too early to bother
    assert_eq!(resume_point(Some((600.0, 1440.0)), 0.9), 597.0);
    assert_eq!(resume_point(Some((1400.0, 1440.0)), 0.9), 0.0); // basically finished
}

#[test]
fn mpc_variables() {
    let html = r#"<p id="filepath">C:\Anime\Show - 01.mkv</p><p id="state">2</p><p id="position">615000</p><p id="duration">1440000</p>"#;
    assert_eq!(mpc_var(html, "state").as_deref(), Some("2"));
    assert_eq!(mpc_var(html, "position").as_deref(), Some("615000"));
    assert_eq!(mpc_var(html, "filepath").as_deref(), Some(r"C:\Anime\Show - 01.mkv"));
}

#[test]
fn file_matching() {
    assert!(same_file("file:///C:/Anime/Show%20-%2001.mkv", r"C:\Anime\Show - 01.mkv"));
    assert!(same_file(r"\\?\C:\Anime\Show - 01.mkv", r"C:\Anime\Show - 01.mkv"));
    assert!(same_file(r"C:\Anime\Show - 01.mkv", r"c:\anime\show - 01.mkv"));
    assert!(same_file("Show - 01.mkv", r"C:\Anime\Show - 01.mkv")); // VLC reports just the file name
    assert!(!same_file(r"C:\Anime\Show - 02.mkv", r"C:\Anime\Show - 01.mkv"));
}

#[test]
fn long_path_prefixing() {
    let short = r"C:\Anime\Show - 01.ja.srt";
    assert_eq!(win_long_path(short), short);
    let long = format!(r"C:\Anime\{}\Show - 01.ja.cc.srt", "a".repeat(250));
    #[cfg(windows)]
    assert!(win_long_path(&long).starts_with(r"\\?\C:\Anime\"));
    #[cfg(windows)]
    assert_eq!(win_long_path(&format!(r"\\?\{long}")), format!(r"\\?\{long}"));
}

fn mem_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE media (anilist_id INTEGER PRIMARY KEY, format TEXT, start_date TEXT, season_year INTEGER);
         CREATE TABLE media_relations (anilist_id INTEGER, related_id INTEGER, relation_type TEXT, format TEXT, media_type TEXT);
         CREATE TABLE local_files (id INTEGER PRIMARY KEY, anilist_id INTEGER, ep_key TEXT, path TEXT);",
    )
    .unwrap();
    conn
}

#[test]
fn next_episode_within_and_across_seasons() {
    let conn = mem_db();
    conn.execute_batch(
        "INSERT INTO media VALUES (1, 'TV', '2013-04-07', 2013), (2, 'TV', '2017-04-01', 2017);
         INSERT INTO media_relations VALUES (1, 2, 'SEQUEL', 'TV', 'ANIME');
         INSERT INTO local_files (anilist_id, ep_key, path) VALUES
           (1, '1', 'a1'), (1, '2', 'a2'), (1, '10', 'a10'), (1, 'S1', 'aS1'), (2, '1', 'b1');",
    )
    .unwrap();
    let ep = |id, k: &str| Ep { anilist_id: id, ep_key: k.into(), path: String::new() };
    assert_eq!(next_episode(&conn, &ep(1, "1")).unwrap().path, "a2");
    assert_eq!(next_episode(&conn, &ep(1, "2")).unwrap().path, "a10"); // numeric, not lexical, order
    assert_eq!(next_episode(&conn, &ep(1, "10")).unwrap().path, "b1"); // next season
    assert!(next_episode(&conn, &ep(2, "1")).is_none());
    assert!(next_episode(&conn, &ep(1, "S1")).is_none());
}

#[test]
fn track_lang_expansion() {
    let jp = expand_lang_list("jpn");
    assert!(jp.contains(&"jpn".to_string()));
    assert!(jp.contains(&"ja".to_string()));
    assert!(jp.contains(&"Japanese".to_string()));

    let en = expand_lang_list("eng");
    assert!(en.contains(&"eng".to_string()));
    assert!(en.contains(&"en".to_string()));
    assert!(en.contains(&"English".to_string()));

    let custom = expand_lang_list("kor");
    assert_eq!(custom, vec!["kor".to_string(), "ko".to_string(), "Korean".to_string()]);
}

#[test]
fn track_prefs_resolution() {
    let conn = mem_db();
    conn.execute_batch(
        "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE media_track_prefs (
             anilist_id INTEGER PRIMARY KEY,
             audio_pref TEXT,
             sub_pref TEXT,
             sub_fallback TEXT,
             updated_at INTEGER NOT NULL
         );"
    ).unwrap();

    // 1. Defaults when nothing is configured
    let eff = effective_track_prefs(&conn, 100);
    assert_eq!(eff.audio.as_deref(), Some("jpn"));
    assert_eq!(eff.sub.as_deref(), Some("jpn"));
    assert_eq!(eff.sub_fallback.as_deref(), Some("eng"));

    // 2. Global settings
    crate::db::set_setting(&conn, "pref.audio_lang", "eng").unwrap();
    crate::db::set_setting(&conn, "pref.sub_lang", "off").unwrap();
    crate::db::set_setting(&conn, "pref.sub_fallback", "none").unwrap();
    let eff_global = effective_track_prefs(&conn, 100);
    assert_eq!(eff_global.audio.as_deref(), Some("eng"));
    assert_eq!(eff_global.sub.as_deref(), Some("off"));
    assert_eq!(eff_global.sub_fallback.as_deref(), Some("none"));

    // 3. Show-specific override
    crate::db::set_media_track_pref(
        &conn,
        100,
        Some(crate::db::MediaTrackPref {
            audio_pref: Some("ger".into()),
            sub_pref: Some("ger".into()),
            sub_fallback: Some("eng".into()),
        }),
    ).unwrap();

    // Show 100 uses override
    let eff_show = effective_track_prefs(&conn, 100);
    assert_eq!(eff_show.audio.as_deref(), Some("ger"));
    assert_eq!(eff_show.sub.as_deref(), Some("ger"));
    assert_eq!(eff_show.sub_fallback.as_deref(), Some("eng"));

    // Other shows still use global
    let eff_other = effective_track_prefs(&conn, 200);
    assert_eq!(eff_other.audio.as_deref(), Some("eng"));
    assert_eq!(eff_other.sub.as_deref(), Some("off"));

    // 4. Reset override
    crate::db::set_media_track_pref(&conn, 100, None).unwrap();
    let eff_reset = effective_track_prefs(&conn, 100);
    assert_eq!(eff_reset.audio.as_deref(), Some("eng"));
    assert_eq!(eff_reset.sub.as_deref(), Some("off"));
}

#[test]
fn player_prefs_defaults() {
    let conn = mem_db();
    conn.execute_batch("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT);").unwrap();
    let p = prefs(&conn);
    assert!(p.resume);
    assert!(p.autoplay, "Autoplay should default to enabled");
    assert_eq!(p.threshold, 0.85);

    // Explicitly disabled
    crate::db::set_setting(&conn, "pref.autoplay", "0").unwrap();
    let p_off = prefs(&conn);
    assert!(!p_off.autoplay);

    // Explicitly enabled
    crate::db::set_setting(&conn, "pref.autoplay", "1").unwrap();
    let p_on = prefs(&conn);
    assert!(p_on.autoplay);
}

#[test]
fn kura_mpv_script_generation() {
    let temp = std::env::temp_dir().join(format!("kura_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    let path = ensure_kura_mpv_script(&temp).expect("script created");
    assert!(path.is_file());
    let content = std::fs::read_to_string(&path).expect("read script");
    assert!(content.contains("Kura MPV Theme"));
    assert!(content.contains("kura_sub_delay_down"));
    assert!(content.contains("kura_skip_oped"));
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn mpv_status_check() {
    let status = check_mpv_status();
    // Should not panic, returns valid flags
    println!("Detected mpv status: {:?}", status);
}

#[tokio::test]
async fn aniskip_fetch() {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    // Trapped in a Dating Sim S01E01 (MAL ID: 50461)
    if let Some(skip) = fetch_aniskip(&client, 50461, 1, 0.0).await {
        assert!(skip.op_start.is_some());
        assert!(skip.op_end.is_some());
        let op_len = skip.op_end.unwrap() - skip.op_start.unwrap();
        assert!((op_len - 90.0).abs() < 2.0);
    }
}

#[test]
fn aniskip_rejects_other_cuts_and_bad_lengths() {
    let val = serde_json::json!({
        "found": true,
        "results": [
            // Prologue mislabelled as OP (too short) → ignored
            { "skipType": "op", "episodeLength": 1420.0, "interval": { "startTime": 0.0, "endTime": 20.0 } },
            // Submitted for a BD cut 40s longer → ignored
            { "skipType": "op", "episodeLength": 1460.0, "interval": { "startTime": 150.0, "endTime": 240.0 } },
            // Matches this file → used
            { "skipType": "op", "episodeLength": 1421.5, "interval": { "startTime": 110.0, "endTime": 200.0 } },
            // Lower-voted duplicate → ignored (first one wins)
            { "skipType": "op", "episodeLength": 1420.0, "interval": { "startTime": 112.0, "endTime": 202.0 } },
            { "skipType": "ed", "episodeLength": 1420.0, "interval": { "startTime": 1300.0, "endTime": 1390.0 } }
        ]
    });
    let s = parse_aniskip(&val, 1420.0).unwrap();
    assert_eq!((s.op_start, s.op_end), (Some(110.0), Some(200.0)));
    assert_eq!((s.ed_start, s.ed_end), (Some(1300.0), Some(1390.0)));

    // Nothing plausible → None, so mpv falls back to chapters.
    let bad = serde_json::json!({ "found": true, "results": [
        { "skipType": "op", "episodeLength": 1420.0, "interval": { "startTime": 0.0, "endTime": 15.0 } }
    ]});
    assert!(parse_aniskip(&bad, 1420.0).is_none());
}

#[test]
fn rewatch_refreshes_completion_time_without_counting_twice() {
    let conn = Connection::open_in_memory().unwrap();
    crate::db::migrate_for_tests(&conn).unwrap();
    let ep = Ep { anilist_id: 1, ep_key: "3".into(), path: String::new() };
    conn.execute("INSERT INTO watch_state (anilist_id,ep_key,watched_at) VALUES(1,'3',1)", []).unwrap();
    save_progress(&conn, &ep, 20.0, 100.0);
    mark_watched(&conn, &ep);
    assert!(saved_progress(&conn, 1, "3").is_none());
    let time: i64 = conn.query_row("SELECT watched_at_ms FROM watch_state", [], |r| r.get(0)).unwrap();
    assert!(time > 1000);
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM immersion_daily", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
}

#[test]
fn fractional_recap_does_not_hijack_regular_autoplay_and_advances_after_recap() {
    let conn = mem_db();
    conn.execute_batch(
        "INSERT INTO media VALUES (50, 'TV', '2020-01-01', 2020);
         INSERT INTO local_files (anilist_id, ep_key, path) VALUES
           (50, '11', '/anime/ep11.mkv'),
           (50, '12.5', '/anime/a_ep12.5_recap.mkv'),
           (50, '12', '/anime/z_ep12.mkv'),
           (50, '13', '/anime/ep13.mkv');",
    )
    .unwrap();

    // After Ep 11, autoplay must pick Ep 12 (never 12.5 even if 12.5 sorts alphabetically earlier)
    let after_11 = next_episode(&conn, &Ep { anilist_id: 50, ep_key: "11".into(), path: String::new() }).unwrap();
    assert_eq!(after_11.ep_key, "12");

    // After Ep 12, autoplay picks Ep 13 (skipping fractional 12.5)
    let after_12 = next_episode(&conn, &Ep { anilist_id: 50, ep_key: "12".into(), path: String::new() }).unwrap();
    assert_eq!(after_12.ep_key, "13");

    // After watching Ep 12.5 directly, autoplay still advances cleanly to Ep 13
    let after_recap = next_episode(&conn, &Ep { anilist_id: 50, ep_key: "12.5".into(), path: String::new() }).unwrap();
    assert_eq!(after_recap.ep_key, "13");

    // Multi-digit decimal recap 12.25 also advances cleanly to Ep 13 and keeps its own local resume/watched rows.
    let full_db = Connection::open_in_memory().unwrap();
    crate::db::migrate_for_tests(&full_db).unwrap();
    let ep12 = Ep { anilist_id: 50, ep_key: "12".into(), path: "/anime/ep12.mkv".into() };
    let ep12_25 = Ep { anilist_id: 50, ep_key: "12.25".into(), path: "/anime/ep12.25.mkv".into() };
    save_progress(&full_db, &ep12, 400.0, 1440.0);
    save_progress(&full_db, &ep12_25, 620.0, 1440.0);
    assert_eq!(saved_progress(&full_db, 50, "12"), Some((400.0, 1440.0)));
    assert_eq!(saved_progress(&full_db, 50, "12.25"), Some((620.0, 1440.0)));
    mark_watched(&full_db, &ep12_25);
    assert!(saved_progress(&full_db, 50, "12.25").is_none());
    assert_eq!(saved_progress(&full_db, 50, "12"), Some((400.0, 1440.0)));
    assert_eq!(next_episode(&conn, &ep12_25).unwrap().ep_key, "13");
}
