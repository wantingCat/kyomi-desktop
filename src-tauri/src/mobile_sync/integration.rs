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
