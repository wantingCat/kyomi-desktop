use super::*;

fn database() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    crate::db::migrate_for_tests(&conn).unwrap();
    conn
}

fn history() -> Backup {
    parse(r#"{"updated_at":101,"version":2,"progress":[{"anilist_id":9,"ep_key":"12.5","position":10.5,
        "duration":90,"updated_at":100,"updated_at_ms":100500}]}"#).unwrap()
}

#[test]
fn legacy_backup_without_ms_is_readable() {
    let b = parse(r#"{"updated_at":101,"app":"kura","version":1,"watched":[{"anilist_id":1,"ep_key":"1","watched_at":100}]}"#).unwrap();
    let conn = database();
    assert_eq!(
        apply(&conn, &b, &ImportOptions::ALL).unwrap().watched_added,
        1
    );
    assert_eq!(
        apply(&conn, &b, &ImportOptions::ALL).unwrap().watched_added,
        0
    );
}

#[test]
fn malformed_and_future_backups_are_rejected() {
    for bad in [
        "{",
        "{}",
        r#"{"updated_at":101,"app":"other","version":2}"#,
        r#"{"updated_at":101,"version":0}"#,
        r#"{"updated_at":101,"version":999}"#,
    ] {
        assert!(parse(bad).is_err());
    }
}

#[test]
fn file_round_trip_keeps_fractional_key_position_and_precision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.json");
    write_file(&path, &history()).unwrap();
    let restored = read_file(&path).unwrap();
    assert_eq!(restored.progress[0].ep_key, "12.5");
    assert_eq!(restored.progress[0].position, 10.5);
    assert_eq!(restored.progress[0].updated_at_ms, Some(100500));
}

#[test]
fn export_never_truncates_an_unrelated_staging_file() {
    let dir = tempfile::tempdir().unwrap();
    let other = dir.path().join("history.json.tmp");
    std::fs::write(&other, "keep").unwrap();
    write_file(&dir.path().join("history.json"), &history()).unwrap();
    assert_eq!(std::fs::read_to_string(other).unwrap(), "keep");
}

#[test]
fn failed_export_does_not_leave_partial_files() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("blocked.json");
    std::fs::create_dir(&dest).unwrap();
    assert!(write_file(&dest, &history()).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn failed_query_cannot_replace_last_good_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = safety_paths(dir.path()).remove(0);
    write_file(&path, &history()).unwrap();
    let conn = database();
    conn.execute_batch("DROP TABLE watch_progress").unwrap();
    write_safety_copy_conn(&conn, dir.path());
    assert_eq!(read_file(&path).unwrap().progress.len(), 1);
}

#[test]
fn failed_restore_rolls_back_settings_too() {
    let conn = database();
    conn.execute_batch(
        "CREATE TRIGGER failed_write BEFORE INSERT ON watch_progress
        BEGIN SELECT RAISE(ABORT, 'simulated write failure'); END;",
    )
    .unwrap();
    let mut b = history();
    b.settings.insert("pref.test".into(), "changed".into());
    assert!(apply(&conn, &b, &ImportOptions::ALL).is_err());
    assert_eq!(crate::db::get_setting(&conn, "pref.test").unwrap(), None);
}

#[test]
fn restore_does_not_ignore_failed_protection_writes() {
    let conn = database();
    conn.execute_batch("DROP TABLE storage_protected_media")
        .unwrap();
    let mut b = history();
    b.protected_media.push(9);
    assert!(apply(&conn, &b, &ImportOptions::ALL).is_err());
    assert!(crate::player::saved_progress(&conn, 9, "12.5").is_none());
}

#[test]
fn only_newer_progress_wins_within_the_same_second() {
    let conn = database();
    let mut b = history();
    apply(&conn, &b, &ImportOptions::ALL).unwrap();
    for (ts, expected) in [
        (None, 0),
        (Some(100499), 0),
        (Some(100500), 0),
        (Some(100501), 1),
    ] {
        b.progress[0].updated_at_ms = ts;
        assert_eq!(
            apply(&conn, &b, &ImportOptions::ALL)
                .unwrap()
                .progress_added,
            expected
        );
    }
}

#[test]
fn history_opt_out_does_not_change_the_library() {
    let conn = database();
    let opts = ImportOptions {
        history: false,
        ..ImportOptions::ALL
    };
    apply(&conn, &history(), &opts).unwrap();
    assert!(crate::player::saved_progress(&conn, 9, "12.5").is_none());
}

#[test]
fn older_progress_does_not_resurrect_completed_episodes() {
    let conn = database();
    conn.execute(
        "INSERT INTO watch_state(anilist_id,ep_key,watched_at) VALUES(9,'12.5',120)",
        [],
    )
    .unwrap();
    assert_eq!(
        apply(&conn, &history(), &ImportOptions::ALL)
            .unwrap()
            .progress_added,
        0
    );
}

#[test]
fn invalid_progress_is_rejected_before_import() {
    for bad in ["-1", "-9.5"] {
        let data = serde_json::to_string(&history())
            .unwrap()
            .replace("10.5", bad);
        assert!(parse(&data).is_err());
    }
}

#[test]
fn sensitive_settings_cannot_be_restored_from_a_hand_edited_file() {
    let conn = database();
    let mut b = history();
    for key in [
        "pref.qbit_password",
        "anilist.token",
        "pref.jimaku_api_key",
        "pref.ApiKey",
    ] {
        b.settings.insert(key.to_string(), "private".into());
    }
    b.settings.insert("pref.resume".into(), "0".into());
    assert_eq!(apply(&conn, &b, &ImportOptions::ALL).unwrap().settings, 1);
}

#[test]
fn safety_restore_requires_an_empty_database() {
    let conn = database();
    let dir = tempfile::tempdir().unwrap();
    write_file(&safety_paths(dir.path())[0], &history()).unwrap();
    assert!(restore_if_needed(&conn, dir.path()).unwrap());
    assert!(!restore_if_needed(&conn, dir.path()).unwrap());
}

#[test]
fn damaged_safety_copy_does_not_populate_empty_db() {
    let conn = database();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(&safety_paths(dir.path())[0], "{").unwrap();
    assert!(!restore_if_needed(&conn, dir.path()).unwrap());
}

#[test]
fn redacts_url_credentials_and_keeps_search_template() {
    let clean =
        strip_sensitive_url_params("https://user:private@example.org/search?key=private&q={query}");
    assert!(!clean.contains("private"));
    assert!(clean.contains("{query}"));
}

#[test]
fn snapshot_preserves_progress_after_a_rewatch() {
    let conn = database();
    conn.execute(
        "INSERT INTO watch_state(anilist_id,ep_key,watched_at) VALUES(9,'12.5',100)",
        [],
    )
    .unwrap();
    apply(&conn, &history(), &ImportOptions::ALL).unwrap();
    let copy = snapshot(&conn).unwrap();
    assert_eq!(copy.progress[0].updated_at_ms, Some(100500));
    let restored = database();
    assert_eq!(
        apply(&restored, &copy, &ImportOptions::ALL)
            .unwrap()
            .progress_added,
        1
    );
}

#[test]
fn protection_alone_survives_safety_restore() {
    let conn = database();
    let dir = tempfile::tempdir().unwrap();
    let mut b = history();
    b.progress.clear();
    b.protected_media.push(42);
    assert!(meaningful(&b));
    write_safety_copy_from(&b, dir.path()).unwrap();
    assert!(restore_if_needed(&conn, dir.path()).unwrap());
    assert_eq!(snapshot(&conn).unwrap().protected_media, vec![42]);
    assert!(!restore_if_needed(&conn, dir.path()).unwrap());
}

#[test]
fn restoring_a_completion_only_clears_superseded_progress() {
    let db = database();
    apply(&db, &history(), &ImportOptions::ALL).unwrap();
    let mut backup = history();
    backup.progress.clear();
    for (ms, remaining, latest) in [
        (100100, 1, 100100), (100700, 0, 100700), (100200, 0, 100700)
    ] {
        backup.watched = vec![WatchedRow {
            anilist_id: 9, ep_key: "12.5".into(), watched_at: 100, watched_at_ms: Some(ms),
        }];
        apply(&db, &backup, &ImportOptions::ALL).unwrap();
        let snap = snapshot(&db).unwrap();
        assert_eq!(snap.progress.len(), remaining);
        assert_eq!(snap.watched[0].watched_at_ms, Some(latest));
    }
}
