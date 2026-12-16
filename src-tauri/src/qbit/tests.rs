use super::*;

#[test]
fn patches_qbittorrent_ini_non_destructively() {
    let sample = "[LegalNotice]\r\nAccepted=true\r\n\r\n[Preferences]\r\nDownloads\\SavePath=D:/Anime\r\nWebUI\\Enabled=false\r\nWebUI\\Port=9090\r\n\r\n[BitTorrent]\r\nSession\\MaxRatio=2.0\r\n";
    let patched = patch_qbit_ini_content(sample, 8080);

    // Existing unrelated sections & seeding ratio settings MUST be preserved untouched!
    assert!(patched.contains("[LegalNotice]\r\nAccepted=true"));
    assert!(patched.contains("Downloads\\SavePath=D:/Anime"));
    assert!(patched.contains("[BitTorrent]\r\nSession\\MaxRatio=2.0"));

    // Localhost WebUI settings MUST be applied cleanly
    assert!(patched.contains("WebUI\\Enabled=true"));
    assert!(patched.contains("WebUI\\Address=127.0.0.1"));
    assert!(patched.contains("WebUI\\Port=8080"));
    assert!(patched.contains("WebUI\\LocalHostAuth=false"));
    assert!(patched.contains("WebUI\\HostHeaderValidation=false"));
    assert!(!patched.contains("WebUI\\Enabled=false"));
    assert!(!patched.contains("WebUI\\Port=9090"));
}

#[test]
fn generates_exact_qbittorrent_pbkdf2_hmac_sha512_hash() {
    // Official qBittorrent `src/base/utils/password.cpp` test vector for `"adminadmin"`
    // Salt `ARQ77eY1NUZaQsuDHbIMCA==` = [0x01, 0x14, 0x3b, 0xed, 0xe6, 0x35, 0x35, 0x46, 0x5a, 0x42, 0xcb, 0x83, 0x1d, 0xb2, 0x0c, 0x08]
    let salt: [u8; 16] = [
        0x01, 0x14, 0x3b, 0xed, 0xe6, 0x35, 0x35, 0x46,
        0x5a, 0x42, 0xcb, 0x83, 0x1d, 0xb2, 0x0c, 0x08,
    ];
    let formatted = format_qbit_password_pbkdf2("adminadmin", &salt);
    assert_eq!(
        formatted,
        "\"@ByteArray(ARQ77eY1NUZaQsuDHbIMCA==:0WMRkYTUWVT9wVvdDtHAjU9b3b7uB8NR1Gur2hmQCvCDpm39Q+PsJRJPaCU51dEiz+dTzh8qbPsL8WkFljQYFQ==)\""
    );
}

#[test]
fn sanitizes_windows_save_paths_cleanly() {
    assert_eq!(
        sanitize_save_folder_name("Re:ZERO -Starting Life in Another World- Season 3?"),
        "Re ZERO -Starting Life in Another World- Season 3"
    );
    assert_eq!(sanitize_save_folder_name("CON"), "CON_");
    assert_eq!(sanitize_save_folder_name("Frieren: Beyond Journey's End..."), "Frieren Beyond Journey's End");
    let full = build_series_save_path(Path::new(r"D:\Anime"), "Oshi no Ko: Season 2");
    assert_eq!(full, PathBuf::from(r"D:\Anime\Oshi no Ko Season 2"));
}

#[test]
fn reads_existing_webui_port_from_ini() {
    let ini = "[Preferences]\nWebUI\\Enabled=true\nWebUI\\Port=18080\n";
    assert_eq!(read_existing_webui_port(ini), Some(18080));
    assert_eq!(read_existing_webui_port("[Preferences]\nDownloads\\SavePath=C:/Anime\n"), None);
}

#[test]
fn builds_valid_multipart_torrent_upload_without_uncreated_category() {
    let fake_torrent = b"d8:announce27:http://127.0.0.1:9000/tr4:infod4:name8:test.mkvee";
    let (ct, body) = build_qbit_add_multipart(fake_torrent, r"D:\Anime\Sousou no Frieren");
    assert!(ct.starts_with("multipart/form-data; boundary=----KyomiQbitForm"));
    let body_str = String::from_utf8_lossy(&body);
    assert!(body_str.contains("name=\"savepath\"\r\n\r\nD:\\Anime\\Sousou no Frieren\r\n"));
    assert!(body_str.contains("name=\"tags\"\r\n\r\nkyomi\r\n"));
    assert!(body_str.contains("name=\"autoTMM\"\r\n\r\nfalse\r\n"));
    assert!(!body_str.contains("name=\"category\""), "must omit uncreated category so qBittorrent never returns Fails.");
    assert!(body.windows(fake_torrent.len()).any(|w| w == fake_torrent));
}

#[test]
fn classifies_batch_episodes_and_extras_accurately() {
    let mut raw = Vec::new();
    for ep in 1..=15 {
        raw.push(RawQbitTorrentFile {
            index: Some(ep - 1),
            name: format!("Sousou no Frieren (BD 1080p)/[StudioEncode] Sousou no Frieren - {ep:02} (BD 1080p).mkv"),
            size: 500_000_000,
            progress: if ep == 1 { 1.0 } else { 0.0 },
            priority: 1,
        });
    }
    raw.push(RawQbitTorrentFile {
        index: Some(15),
        name: "Sousou no Frieren (BD 1080p)/Extras/NCOP1.mkv".into(),
        size: 80_000_000,
        progress: 0.0,
        priority: 1,
    });
    raw.push(RawQbitTorrentFile {
        index: Some(16),
        name: "Sousou no Frieren (BD 1080p)/Scans/Booklet_01.png".into(),
        size: 25_000_000,
        progress: 0.0,
        priority: 1,
    });

    let classified = classify_torrent_files(&raw, 0, Some(15));
    assert_eq!(classified[0].role, TorrentFileRole::Episode { season: 1, episode: 1 });
    assert_eq!(classified[14].role, TorrentFileRole::Episode { season: 1, episode: 15 });
    assert_eq!(classified[15].role, TorrentFileRole::Extra);
    assert_eq!(classified[16].role, TorrentFileRole::Extra);

    let (prios_all, max_ep) = compute_smart_file_priorities(&classified, true, "all", 5, None);
    assert_eq!(max_ep, Some((1, 5)));
    assert_eq!(prios_all.get(&4), Some(&7)); // index 4 == Ep 5 -> Maximal (7)
    assert_eq!(prios_all.get(&5), Some(&6)); // index 5 == Ep 6 -> High (6)
    assert_eq!(prios_all.get(&14), Some(&6)); // index 14 == Ep 15 -> High (6)
    assert_eq!(prios_all.get(&15), Some(&1)); // Extras kept at Normal (1) on "all"
    assert_eq!(prios_all.get(&16), Some(&1)); // Scans kept at Normal (1) on "all"

    let sel: BTreeSet<i64> = [1, 2, 3].into_iter().collect();
    let (prios_range, max_ep_range) =
        compute_smart_file_priorities(&classified, true, "range", 1, Some(&sel));
    assert_eq!(max_ep_range, Some((1, 2)));
    assert_eq!(prios_range.get(&0), Some(&1)); // Ep 1 already 100% done -> 1
    assert_eq!(prios_range.get(&1), Some(&7)); // Ep 2 -> Maximal (7)
    assert_eq!(prios_range.get(&2), Some(&6)); // Ep 3 -> High (6)
    assert_eq!(prios_range.get(&3), Some(&0)); // Ep 4 -> Do Not Download (0)
    assert_eq!(prios_range.get(&15), Some(&0)); // Extras -> Do Not Download (0) on partial range!
    assert_eq!(prios_range.get(&16), Some(&0)); // Scans -> Do Not Download (0) on partial range!
}

#[test]
fn prioritizes_multi_season_packs_sequentially() {
    let mut raw = Vec::new();
    let mut idx = 0usize;
    raw.push(RawQbitTorrentFile {
        index: Some(idx),
        name: "Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - Extras/[StudioEncode] Show S1 - Opening.mkv".into(),
        size: 30_000_000,
        progress: 0.0,
        priority: 1,
    });
    idx += 1;
    raw.push(RawQbitTorrentFile {
        index: Some(idx),
        name: "Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - Movies/[StudioEncode] Show Movie 01.mkv".into(),
        size: 800_000_000,
        progress: 0.0,
        priority: 1,
    });
    idx += 1;
    for ep in 1..=12 {
        raw.push(RawQbitTorrentFile {
            index: Some(idx),
            name: format!("Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - S1/[StudioEncode] Show S1 - {ep:02}.mkv"),
            size: 250_000_000,
            progress: 0.0,
            priority: 1,
        });
        idx += 1;
    }
    for ep in 1..=12 {
        raw.push(RawQbitTorrentFile {
            index: Some(idx),
            name: format!("Pack (Seasons 1-2 + Movies 1-2)/[StudioEncode] Show - S2/[StudioEncode] Show S2 - {ep:02}.mkv"),
            size: 250_000_000,
            progress: 0.0,
            priority: 1,
        });
        idx += 1;
    }

    let classified = classify_torrent_files(&raw, 0, Some(12));
    assert_eq!(classified[0].role, TorrentFileRole::Extra);
    assert_eq!(classified[1].role, TorrentFileRole::Movie { number: 1 });
    assert_eq!(classified[2].role, TorrentFileRole::Episode { season: 1, episode: 1 });
    assert_eq!(classified[14].role, TorrentFileRole::Episode { season: 2, episode: 1 });

    // Season 1 Ep 1 gets Maximal (7), Season 1 Eps 2..=11 get High (6), and Season 2 stays at Normal (1) until Season 1 progresses!
    let (prios, max_key) = compute_smart_file_priorities(&classified, true, "all", 1, None);
    assert_eq!(max_key, Some((1, 1)));
    assert_eq!(prios.get(&2), Some(&7));  // S1 Ep 1 -> Maximal (7)
    assert_eq!(prios.get(&3), Some(&6));  // S1 Ep 2 -> High (6)
    assert_eq!(prios.get(&12), Some(&6)); // S1 Ep 11 -> High (6)
    assert_eq!(prios.get(&13), Some(&1)); // S1 Ep 12 -> Normal (1)
    assert_eq!(prios.get(&14), Some(&1)); // S2 Ep 1 -> Normal (1) (not competing with S1!)
}
