use super::*;
use std::sync::Mutex;

#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<MobileTransferProgress>>>);

impl TransferEvents for Recorder {
    fn progress(&self, event: MobileTransferProgress) {
        self.0.lock().unwrap().push(event);
    }
    fn library_changed(&self) {}
    fn watched(&self, _: &Arc<AppState>, _: i64, _: i64) {}
}

fn state(dir: &Path) -> Arc<AppState> {
    let db = db::open(&dir.join("kyomi.db")).unwrap();
    Arc::new(AppState::new(
        db,
        dir.into(),
        crate::watcher::WatcherHandle::new().0,
    ))
}

// The peer is started by Kyomi Mobile's sync_integrity_test.dart. Only accept
// a loopback port. A fresh database keeps real accounts and libraries out.
#[tokio::test]
#[ignore = "run by the Flutter loopback transfer test"]
async fn resend_with_active_retime() {
    let port: u16 = std::env::var("KYOMI_TEST_PORT").unwrap().parse().unwrap();
    let url = format!("http://127.0.0.1:{port}");
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    let video = dir.path().join("Show S02E01.mkv");
    let sub = video.with_extension("ja.srt");
    std::fs::write(&video, "original").unwrap();
    let events = Recorder::default();
    let status = probe_kyomi_mobile(&url).await.unwrap();
    assert_eq!(
        status.series[0].episodes[0].subtitle_name.as_deref(),
        Some("Show S02E01.ja.retimed.srt")
    );
    let edited = std::env::var("KYOMI_TEST_EDIT").is_ok();
    std::fs::write(&sub, if edited { "01:10" } else { "01:00" }).unwrap();
    let report = transfer_episodes(
        &events,
        &st,
        &url,
        None,
        "Show",
        vec![MobileEpisodeTransferItem {
            ep_key: "1".into(),
            video_path: video.to_string_lossy().into_owned(),
            subtitle_path: Some(sub.to_string_lossy().into_owned()),
        }],
        true,
    )
    .await
    .unwrap();
    assert_eq!(report.uploaded_files, usize::from(edited));
    assert_eq!(report.skipped_files, if edited { 1 } else { 2 });
    let log = events.0.lock().unwrap();
    assert!(log.iter().any(|p| p.file_name.ends_with(".ja.srt")
        && p.stage == if edited { "completed" } else { "skipped" }));
}

// Each reply consumes the complete request, including a streaming upload.
async fn phone(replies: Vec<(u64, u16)>, cancel: Option<Arc<AtomicBool>>) -> String {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        for (index, (delay, status)) in replies.into_iter().enumerate() {
            let (socket, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(socket);
            let mut length = 0;
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            assert!(line.starts_with(if index == 0 {
                "GET /api/status "
            } else {
                "POST /api/upload-dictionary?"
            }));
            loop {
                line.clear();
                if stream.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse::<usize>().unwrap();
                }
            }
            stream.read_exact(&mut vec![0; length]).await.unwrap();
            if index > 0 {
                assert!(length > 0);
                if let Some(flag) = &cancel {
                    flag.store(true, Ordering::SeqCst);
                }
            }
            tokio::time::sleep(Duration::from_millis(delay)).await;
            let body = r#"{"app":"Kyomi","protocolVersion":2}"#;
            let response = format!(
                "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    url
}

#[tokio::test]
async fn cached_and_udp_lookups_do_not_wait_for_bonjour() {
    use std::future::{pending, ready};
    for cached in [true, false] {
        let url = phone(vec![(0, 200)], None).await;
        let known = if cached { vec![url.clone()] } else { vec![] };
        let found = tokio::time::timeout(
            Duration::from_secs(2),
            discovery::resolve(
                known,
                ready(vec![url.clone()]),
                pending(),
                None,
                &MOBILE_HTTP_PORTS,
                |_, _| panic!("unexpected scan"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(found[0].base_url, url);
    }
}

#[tokio::test]
async fn picker_preserves_priority_and_includes_later_ports() {
    use std::future::ready;
    let first = phone(vec![(70, 200)], None).await;
    let second = phone(vec![(0, 200)], None).await;
    let third = phone(vec![(0, 200)], None).await;
    let early = Mutex::new(Vec::new());
    let record = |devices: &[MobileStatus]| {
        *early.lock().unwrap() = devices
            .iter()
            .map(|d| d.base_url.clone())
            .collect::<Vec<_>>();
    };
    let found = discovery::resolve(
        vec![first.clone(), second.clone()],
        ready(vec![first.clone()]),
        async {
            assert_eq!(*early.lock().unwrap(), [first.clone(), second.clone()]);
            vec![third.clone()]
        },
        Some(&record),
        &MOBILE_HTTP_PORTS,
        |_, tried| {
            assert!(tried.contains(&first) && tried.contains(&third));
            vec![]
        },
    )
    .await;
    assert_eq!(
        found.into_iter().map(|d| d.base_url).collect::<Vec<_>>(),
        [first, second, third]
    );

    let a = phone(vec![(0, 200)], None).await;
    let b = phone(vec![(0, 200)], None).await;
    let found = discovery::resolve(
        vec![],
        ready(vec![]),
        ready(vec![]),
        Some(&record),
        &MOBILE_HTTP_PORTS,
        |port, _| match port {
            8080 => vec![a.clone()],
            8765 => vec![b.clone()],
            _ => vec![],
        },
    )
    .await;
    assert_eq!(
        found.into_iter().map(|d| d.base_url).collect::<Vec<_>>(),
        [a, b]
    );
}

#[tokio::test]
async fn bonjour_devices_appear_before_delayed_fallback_completes() {
    use std::future::ready;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::sync::Notify;

    let bonjour = phone(vec![(0, 200)], None).await;

    // Silent fallback peer holds its /api/status response until the picker
    // callback has already received the verified Bonjour device.
    let release_fallback = Arc::new(Notify::new());
    let release_peer = release_fallback.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent = format!("http://{}", listener.local_addr().unwrap());
    let peer = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(socket);
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        assert!(line.starts_with("GET /api/status "), "{line}");
        loop {
            line.clear();
            if stream.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        release_peer.notified().await;
        let body = r#"{"app":"Kyomi","protocolVersion":2}"#;
        let response = format!(
            "HTTP/1.1 200 Test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });

    let snapshots: Mutex<Vec<Vec<String>>> = Mutex::new(Vec::new());
    let record = |devices: &[MobileStatus]| {
        let urls: Vec<String> = devices.iter().map(|d| d.base_url.clone()).collect();
        if urls == [bonjour.clone()] {
            release_fallback.notify_one();
        }
        snapshots.lock().unwrap().push(urls);
    };

    let found = tokio::time::timeout(
        Duration::from_secs(2),
        discovery::resolve(
            vec![],
            ready(vec![]),
            ready(vec![format!("{bonjour}/"), bonjour.clone()]),
            Some(&record),
            &MOBILE_HTTP_PORTS,
            |port, tried| {
                assert!(tried.contains(&bonjour));
                if port == 8080 {
                    [bonjour.clone(), silent.clone()]
                        .into_iter()
                        .filter(|url| tried.insert(url.clone()))
                        .collect()
                } else {
                    vec![]
                }
            },
        ),
    )
    .await
    .expect("picker must deliver verified Bonjour device before fallback completes");

    peer.await.unwrap();
    assert_eq!(
        *snapshots.lock().unwrap(),
        vec![vec![bonjour.clone()], vec![bonjour.clone(), silent.clone()]]
    );
    assert_eq!(
        found.into_iter().map(|d| d.base_url).collect::<Vec<_>>(),
        vec![bonjour.clone(), silent]
    );

    // Quick lookup (no callback) still stops after verifying Bonjour without fallback.
    let quick_bonjour = phone(vec![(0, 200)], None).await;
    let quick = discovery::resolve(
        vec![],
        ready(vec![]),
        ready(vec![quick_bonjour.clone()]),
        None,
        &MOBILE_HTTP_PORTS,
        |_, _| panic!("quick lookup must not run fallback after Bonjour succeeds"),
    )
    .await;
    assert_eq!(
        quick.into_iter().map(|d| d.base_url).collect::<Vec<_>>(),
        vec![quick_bonjour]
    );
}

#[tokio::test]
async fn rejected_or_cancelled_dictionary_batches_finish_once_without_rewinding() {
    for cancel in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let st = state(dir.path());
        for title in ["First", "Second"] {
            crate::dictionary::persist_shared_dict_zip(&st.data_dir, title, b"test archive");
        }
        let events = Recorder::default();
        let url = phone(
            vec![(0, 200), (0, 400), (0, 200)],
            cancel.then(|| st.mobile_transfer_cancel.clone()),
        )
        .await;
        let error = transfer_dictionaries(&events, &st, &url)
            .await
            .unwrap_err()
            .to_string();
        let log = events.0.lock().unwrap();
        assert!(log
            .windows(2)
            .all(|pair| pair[0].batch_pct <= pair[1].batch_pct
                && pair[0].batch_bytes_sent <= pair[1].batch_bytes_sent));
        assert_eq!(
            log.iter()
                .filter(|p| matches!(p.stage.as_str(), "cancelled" | "error" | "done"))
                .count(),
            1
        );
        let last = log.last().unwrap();
        assert_eq!(last.message.as_deref(), Some(error.as_str()));
        if cancel {
            assert_eq!(last.stage, "cancelled");
            assert_eq!(last.file_index, 1);
            assert!(last.batch_pct < 100.0);
            assert!(log.iter().all(|p| p.file_index < 2));
        } else {
            assert_eq!(last.stage, "error");
            assert_eq!(last.batch_bytes_sent, last.batch_total_bytes);
            assert!(
                error.contains("Synced 1") && error.contains("1 failed") && error.contains("400")
            );
            assert!(log
                .iter()
                .any(|p| p.file_index == 2 && p.stage == "completed"));
        }
    }
}

#[tokio::test]
async fn cold_status_scan_can_take_longer_than_tcp_connect() {
    let url = phone(vec![(1100, 200)], None).await;
    assert!(probe_kyomi_mobile(&url).await.is_some());
}

#[tokio::test]
async fn discovery_includes_uncached_devices_without_changing_the_last_used_phone() {
    use std::future::ready;
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    let a = phone(vec![(0, 200)], None).await;
    let b = phone(vec![(0, 200)], None).await;
    let c = phone(vec![(0, 200)], None).await;
    let select = |devices: &[MobileStatus]| {
        if devices.len() == 2 {
            remember_mobile_device(&st.db(), &devices[1].base_url);
        }
    };
    let found = discovery::resolve(
        vec![a.clone(), b.clone()],
        ready(vec![]),
        ready(vec![]),
        Some(&select),
        &MOBILE_HTTP_PORTS,
        |port, _| {
            if port == 8765 {
                vec![c.clone()]
            } else {
                vec![]
            }
        },
    )
    .await;
    remember_discovery(&st, &found);
    assert_eq!(read_saved_last_url(&st.db()).as_deref(), Some(b.as_str()));
    assert_eq!(found.len(), 3);
    assert_eq!(found[2].base_url, c);
}

#[tokio::test]
async fn late_status_and_discovery_probes_do_not_overwrite_saved_destination() {
    use std::future::ready;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::sync::Notify;

    async fn gated_status_peer() -> (String, Arc<Notify>, Arc<Notify>) {
        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let started_tx = started.clone();
        let release_rx = release.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let mut gated = true;
            while let Ok((socket, _)) = listener.accept().await {
                let mut stream = BufReader::new(socket);
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                    continue;
                }
                assert!(line.starts_with("GET /api/status "), "{line}");
                loop {
                    line.clear();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                if gated {
                    gated = false;
                    started_tx.notify_one();
                    release_rx.notified().await;
                }
                let body = r#"{"app":"Kyomi","protocolVersion":2,"deviceName":"Device A"}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        (url, started, release)
    }

    async fn syncable_peer_b() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let mut stream = BufReader::new(socket);
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                    continue;
                }
                let req_line = line.clone();
                let mut length = 0usize;
                loop {
                    line.clear();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse::<usize>().unwrap();
                    }
                }
                if length > 0 {
                    let _ = stream.read_exact(&mut vec![0; length]).await;
                }
                let body = if req_line.starts_with("GET /api/status ") {
                    r#"{"app":"Kyomi","protocolVersion":2,"deviceName":"Device B","anilistConnected":true}"#
                } else if req_line.starts_with("GET /api/sync/progress") {
                    r#"{"items":[]}"#
                } else if req_line.starts_with("POST /api/sync/progress") {
                    r#"{"ok":true,"updated":0}"#
                } else if req_line.starts_with("GET /api/sync/words") {
                    r#"{"words":[]}"#
                } else if req_line.starts_with("POST /api/sync/words") {
                    r#"{"ok":true,"inserted":0}"#
                } else {
                    panic!("unexpected request on Device B: {req_line}");
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        url
    }

    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    let (a, a_started, a_release) = gated_status_peer().await;
    let (a_disc, disc_started, disc_release) = gated_status_peer().await;
    let b = syncable_peer_b().await;

    // Session starts with Device A as the saved destination.
    remember_mobile_device(&st.db(), &a);

    // Start delayed passive status and single-device discovery probes for A / A2.
    let st_status = st.clone();
    let a_for_status = a.clone();
    let late_status = tokio::spawn(async move {
        check_mobile_status(&st_status, Some(a_for_status)).await
    });
    let st_disc = st.clone();
    let a_for_disc = a_disc.clone();
    let late_discover = tokio::spawn(async move {
        discover_mobile(&st_disc, Some(a_for_disc)).await.unwrap()
    });
    a_started.notified().await;
    disc_started.notified().await;

    // While both probes are in flight, the user explicitly uses Device B.
    sync_mobile_state(&Recorder::default(), &st, &b)
        .await
        .unwrap();
    assert_eq!(read_saved_last_url(&st.db()).as_deref(), Some(b.as_str()));

    // Now the late probes for A and A2 complete.
    a_release.notify_one();
    disc_release.notify_one();
    assert_eq!(late_status.await.unwrap().unwrap().base_url, a);
    assert_eq!(late_discover.await.unwrap().unwrap().base_url, a_disc);

    // Persisted destination must still be Device B, while A remains a recent candidate.
    assert_eq!(read_saved_last_url(&st.db()).as_deref(), Some(b.as_str()));
    let recent = read_recent_device_urls(&st.db());
    assert_eq!(recent.first().map(String::as_str), Some(b.as_str()));
    assert!(recent.contains(&a));
    assert!(recent.contains(&a_disc));

    // Next-session reopen against the same SQLite database still resolves Device B first.
    drop(st);
    let reopened = state(dir.path());
    assert_eq!(
        read_saved_last_url(&reopened.db_read()).as_deref(),
        Some(b.as_str())
    );
    assert_eq!(
        check_mobile_status(&reopened, None).await.unwrap().base_url,
        b
    );
    assert_eq!(
        discover_mobile(&reopened, None)
            .await
            .unwrap()
            .unwrap()
            .base_url,
        b
    );
    let ordered = discovery::resolve(
        read_recent_device_urls(&reopened.db_read()),
        ready(vec![]),
        ready(vec![]),
        None,
        &MOBILE_HTTP_PORTS,
        |_, _| vec![],
    )
    .await;
    assert_eq!(ordered[0].base_url, b);
}

#[tokio::test]
async fn cancelling_after_the_last_body_waits_for_actual_import_result() {
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    crate::dictionary::persist_shared_dict_zip(&st.data_dir, "Only", b"test archive");
    let events = Recorder::default();
    let url = phone(
        vec![(0, 200), (350, 200)],
        Some(st.mobile_transfer_cancel.clone()),
    )
    .await;
    assert_eq!(transfer_dictionaries(&events, &st, &url).await.unwrap(), 1);
    assert_eq!(events.0.lock().unwrap().last().unwrap().stage, "done");
}

#[tokio::test]
async fn cancelling_during_import_counts_the_receipt_and_stops_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    for name in ["One", "Two"] {
        crate::dictionary::persist_shared_dict_zip(&st.data_dir, name, b"test archive");
    }
    let events = Recorder::default();
    let url = phone(
        vec![(0, 200), (350, 200)],
        Some(st.mobile_transfer_cancel.clone()),
    )
    .await;
    let error = transfer_dictionaries(&events, &st, &url).await.unwrap_err();
    assert!(error.to_string().contains("1 confirmed"));
    let log = events.0.lock().unwrap();
    assert_eq!(log.last().unwrap().stage, "cancelled");
    assert!(log.iter().all(|event| event.file_index <= 1));
}

#[tokio::test]
async fn partial_sync_reports_both_failures_and_progress() {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let st = state(dir.path());
    db::set_setting(&st.db(), "anilist.token", "test").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let peer = tokio::spawn(async move {
        for (method, status, body) in [
            (
                "GET /api/status",
                200,
                r#"{"app":"Kyomi","protocolVersion":2}"#,
            ),
            ("GET /api/sync/progress", 200, r#"{"items":[]}"#),
            ("POST /api/sync/progress", 200, r#"{"updated":3}"#),
            ("GET /api/sync/words", 500, "{}"),
            ("POST /api/sync/anilist-auth", 503, "{}"),
        ] {
            let (socket, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(socket);
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            assert!(line.starts_with(method), "{line}");
            let mut length = 0;
            loop {
                line.clear();
                if stream.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse::<usize>().unwrap();
                }
            }
            stream.read_exact(&mut vec![0; length]).await.unwrap();
            let response = format!(
                "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let result = sync_mobile_state(&Recorder::default(), &st, &url).await;
    peer.await.unwrap();
    let wire = serde_json::to_value(result.unwrap()).unwrap();
    assert_eq!(wire["pushedProgress"], 3);
    assert!(wire["anilistWarning"].as_str().unwrap().contains("AniList"));
    assert!(wire["syncError"].as_str().unwrap().contains("words"));
}
