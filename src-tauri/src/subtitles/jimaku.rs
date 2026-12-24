use super::*;

struct PendingUpsert {
    originals: Option<tempfile::TempDir>,
    staged: Option<tempfile::TempPath>,
    video: Option<PathBuf>,
    ep_key: String,
    path: String,
    lang: String,
    cc: bool,
    was_retimed: bool,
    offset_ms: Option<i64>,
}

fn stage_for(dest: &Path) -> Result<tempfile::TempPath> {
    let dir = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Ok(tempfile::NamedTempFile::new_in(dir)?.into_temp_path())
}

// Back up even empty files. The normal subtitle writer rightly rejects
// empty downloads, but rollback must restore the exact previous contents.
#[derive(Default)]
struct InstalledFiles(Vec<(PathBuf, Option<tempfile::TempPath>)>);

impl InstalledFiles {
    fn install(&mut self, staged: tempfile::TempPath, dest: &Path) -> Result<()> {
        let previous = if dest.try_exists()? {
            let backup = stage_for(dest)?;
            std::fs::copy(dest, &backup)?;
            Some(backup)
        } else {
            None
        };
        staged.persist(dest).context("Installing downloaded subtitle")?;
        self.0.push((dest.to_owned(), previous));
        Ok(())
    }

    fn restore(self, original_error: anyhow::Error) -> anyhow::Error {
        let mut errors = vec![original_error.to_string()];
        for (dest, previous) in self.0.into_iter().rev() {
            let result = match previous {
                Some(backup) => {
                    if let Err(mut failure) = backup.persist(&dest) {
                        // The error owns the only remaining copy. Do not let TempPath
                        // unlink it when the error is dropped.
                        failure.path.disable_cleanup(true);
                        errors.push(format!("Could not restore {}: {}. Original saved at {}",
                            dest.display(), failure.error, failure.path.display()));
                    }
                    continue;
                }
                None => std::fs::remove_file(&dest),
            };
            if let Err(error) = result {
                errors.push(format!("Could not restore {}: {error}", dest.display()));
            }
        }
        anyhow::anyhow!("{}", errors.join("; "))
    }
}

// Keep each episode independent. A failed replacement must leave the old link intact.
fn link_downloads(conn: &Connection, id: i64, requested: &str, updates: Vec<PendingUpsert>,
    mut failures: Vec<String>) -> Result<Option<String>> {
    if updates.is_empty() && failures.is_empty() {
        bail!("No subtitles in the archive matched an owned episode.");
    }
    let mut selected = None;
    let mut linked = 0;
    for u in updates {
        let result = (|| -> Result<()> {
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM linked_subtitles WHERE anilist_id = ?1 AND ep_key = ?2 AND lang IN ('ja', 'jpn') AND path != ?3",
                params![id, u.ep_key, u.path],
            )?;
            upsert_linked_subtitle(&tx, id, &u.ep_key, &u.path, &u.lang, u.cc, "jimaku", u.was_retimed, u.offset_ms)?;
            let dest = Path::new(&u.path);
            let mut installed = InstalledFiles::default();
            let publish = (|| -> Result<()> {
                if let Some(dir) = u.originals {
                    let parent = dir.path().parent().context("Missing originals directory")?;
                    for file in std::fs::read_dir(dir.path())? {
                        let file = file?;
                        let target = parent.join(file.file_name());
                        let staged = stage_for(&target)?;
                        std::fs::rename(file.path(), &staged)?;
                        installed.install(staged, &target)?;
                    }
                }
                if let Some(staged) = u.staged {
                    installed.install(staged, dest)?;
                }
                tx.commit()?;
                Ok(())
            })();
            if let Err(error) = publish {
                return Err(installed.restore(error));
            }
            if let Some(video) = &u.video {
                remove_stale_ja_sidecars_on_disk(video, dest);
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                linked += 1;
                if u.ep_key == requested {
                    selected = Some(u.path);
                }
            }
            Err(e) => failures.push(format!("Episode {}: {e}", u.ep_key)),
        }
    }
    if !failures.is_empty() {
        anyhow::bail!("Linked {linked} subtitles. {} failed. {}", failures.len(), failures.join("; "));
    }
    Ok(selected)
}

mod identity;
pub(super) use identity::SeriesIdentity;

#[cfg(test)]
fn single_matches(stem: &str, key: &str, season: Option<i64>, titles: &[String]) -> bool {
    SeriesIdentity::for_test(titles, season, false).accepts(stem, key)
}

#[test]
fn single_archive_respects_episode_identity_and_title_numbers() {
    for stem in ["Show S01E05", "Show OVA 01", "Show 3.5", "Show - 05", "Show S02E01"] {
        assert!(!single_matches(stem, "1", Some(1), &[]), "{stem}");
    }
    for stem in ["Look Back (2024) [1080p].ja", "Kimi no Na wa [2016]",
        "Mob Psycho 100", "Steins;Gate 0", "Japanese [6FA123AB]", "Show - 01"] {
        assert!(single_matches(stem, "1", None, &[]), "{stem}");
    }
    assert!(single_matches("86.ja", "1", None, &["86".into()]));
    assert!(single_matches("Show S1", "S1", None, &[]));
    assert!(single_matches("Show 12.5", "12.5", None, &[]));
}

#[test]
fn pack_links_are_independent_and_never_substitute_another_episode() {
    let db = Connection::open_in_memory().unwrap();
    crate::db::migrate_for_tests(&db).unwrap();
    let item = |key: &str, path: &str| PendingUpsert {
        originals: None,
        staged: None, video: None,
        ep_key: key.into(), path: path.into(), lang: "ja".into(), cc: false,
        was_retimed: false, offset_ms: None,
    };
    assert!(link_downloads(&db, 1, "1", vec![], vec![]).is_err());
    assert_eq!(link_downloads(&db, 1, "2", vec![item("1", "old")], vec![]).unwrap(), None);
    db.execute_batch("CREATE TRIGGER fail_link BEFORE INSERT ON linked_subtitles WHEN NEW.path='bad'
        BEGIN SELECT RAISE(ABORT, 'failed'); END;").unwrap();
    let err = link_downloads(&db, 1, "1", vec![item("1","bad"),item("2","good")],
        vec!["Episode 3: disk full".into()]).unwrap_err().to_string();
    assert!(err.contains("2 failed") && err.contains("Episode 1") && err.contains("Episode 3"));
    assert_eq!(db.query_row("SELECT COUNT(*) FROM linked_subtitles WHERE path IN ('old','good')",
        [], |r| r.get::<_,i64>(0)).unwrap(), 2);
}

#[test]
fn failed_restore_keeps_the_original_at_the_reported_path() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("episode.ja.srt");
    std::fs::write(&dest, b"original").unwrap();
    let staged = stage_for(&dest).unwrap();
    write_subtitle(&staged, b"replacement").unwrap();
    let mut files = InstalledFiles::default();
    files.install(staged, &dest).unwrap();
    // Make rename-over-destination fail on every platform.
    std::fs::remove_file(&dest).unwrap();
    std::fs::create_dir(&dest).unwrap();
    let error = files.restore(anyhow::anyhow!("commit failed")).to_string();
    assert!(error.contains("commit failed"));
    let backup = error.split_once("Original saved at ").unwrap().1;
    assert_eq!(std::fs::read(backup).unwrap(), b"original");
}

#[tokio::test]
async fn single_zip_uses_the_selected_episode_through_extraction_preview_and_publish() {
    // A stored ZIP with a single entry and central directory.
    fn archive(name: &str) -> Vec<u8> {
        let mut local = vec![0u8; 30];
        local[..4].copy_from_slice(b"PK\x03\x04");
        local[4] = 20;
        local[14..18].copy_from_slice(&0x6be34445u32.to_le_bytes()); // CRC32 of "new"
        local[18] = 3;
        local[22] = 3;
        local[26] = name.len() as u8;
        let mut central = vec![0u8; 46];
        central[..4].copy_from_slice(b"PK\x01\x02");
        central[6..30].copy_from_slice(&local[4..28]);
        central.extend_from_slice(name.as_bytes());
        local.extend_from_slice(name.as_bytes());
        local.extend_from_slice(b"new");
        let mut end = vec![0u8; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[8] = 1;
        end[10] = 1;
        end[12] = central.len() as u8;
        end[16] = local.len() as u8;
        [local, central, end].concat()
    }
    let dir = tempfile::tempdir().unwrap();
    let db = crate::db::open(&dir.path().join("kyomi.db")).unwrap();
    db.execute_batch("INSERT INTO libraries(id,name,created_at) VALUES(1,'test',0);
        INSERT INTO media(anilist_id,title_romaji,format,fetched_at) VALUES(1,'Show','TV',0);").unwrap();
    for key in ["1", "5", "S1"] {
        let video = dir.path().join(format!("{key}.mkv"));
        std::fs::write(&video, b"video").unwrap();
        std::fs::write(video.with_extension("ja.srt"), b"old").unwrap();
        db.execute("INSERT INTO local_files(library_id,path,size,mtime,parsed,anilist_id,ep_key,added_at)
            VALUES(1,?,5,0,'{}',1,?,0)", params![video.to_string_lossy(),key]).unwrap();
    }
    let state = AppState::new(db, dir.path().into(), crate::watcher::WatcherHandle::new().0);
    for name in ["Show.05.ja.srt", "Show - 05.srt", "Show S00E01.srt", "Show 1x1080.srt"] {
        let result = process_download(&state, 1, "1", "test.zip", None, archive(name), false, false).await;
        assert!(result.is_err(), "{name}");
        assert!(list_linked_subtitles(&state.db(), 1).unwrap().is_empty());
    }
    for name in ["Show OVA \u{2013} 02.srt", "Show [OVA] - 01.srt"] {
        let result = process_download(&state, 1, "1", "test.zip", None, archive(name), false, false).await;
        assert!(result.is_err(), "{name}");
    }
    process_download(&state, 1, "S1", "test.zip", None, archive("Show S00E01.srt"), false, false).await.unwrap();
    assert_eq!(std::fs::read(dir.path().join("S1.ja.srt")).unwrap(), b"new");
    for key in ["1","5"] {
        assert_eq!(std::fs::read(dir.path().join(format!("{key}.ja.srt"))).unwrap(), b"old");
    }
    process_download(&state, 1, "1", "test.zip", None, archive("Show.2024.1080p.ja.srt"), false, false).await.unwrap();
    assert_eq!(std::fs::read(dir.path().join("1.ja.srt")).unwrap(), b"new");
}

#[test]
fn failed_pack_link_preserves_existing_files() {
    let db = Connection::open_in_memory().unwrap();
    crate::db::migrate_for_tests(&db).unwrap();
    db.execute_batch("CREATE TRIGGER fail_insert BEFORE INSERT ON linked_subtitles
        BEGIN SELECT RAISE(ABORT, 'failed'); END;").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("show.mkv");
    let path = dir.path().join("show.ja.srt");
    let other = dir.path().join("show.ja.ass");
    std::fs::write(&path, b"old").unwrap();
    std::fs::write(&other, b"other").unwrap();
    let staged = stage_for(&path).unwrap();
    write_subtitle(&staged, b"new").unwrap();
    let item = PendingUpsert {
        originals: None,
        staged: Some(staged), video: Some(video), ep_key: "1".into(),
        path: path.to_string_lossy().into_owned(), lang: "ja".into(),
        cc: false, was_retimed: false, offset_ms: None,
    };
    assert!(link_downloads(&db, 1, "1", vec![item], vec![]).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(std::fs::read(&other).unwrap(), b"other");

    // A deferred constraint fails at commit, after the new sidecar was installed.
    db.execute_batch("DROP TRIGGER fail_insert;
        PRAGMA foreign_keys = ON;
        CREATE TABLE parents(id INTEGER PRIMARY KEY);
        CREATE TABLE children(parent INTEGER REFERENCES parents(id) DEFERRABLE INITIALLY DEFERRED);
        CREATE TRIGGER fail_commit AFTER INSERT ON linked_subtitles
        BEGIN INSERT INTO children VALUES (1); END;").unwrap();
    std::fs::write(&path, []).unwrap();
    let backup = dir.path().join("ep1.orig.srt");
    std::fs::write(&backup, b"prior original").unwrap();
    let originals = tempfile::tempdir_in(dir.path()).unwrap();
    std::fs::write(originals.path().join("ep1.orig.srt"), b"replacement").unwrap();
    let staged = stage_for(&path).unwrap();
    write_subtitle(&staged, b"replacement").unwrap();
    let item = PendingUpsert {
        originals: Some(originals),
        staged: Some(staged), video: Some(dir.path().join("show.mkv")), ep_key: "1".into(),
        path: path.to_string_lossy().into_owned(), lang: "ja".into(),
        cc: false, was_retimed: false, offset_ms: None,
    };
    let error = link_downloads(&db, 1, "1", vec![item], vec![]).unwrap_err();
    assert!(error.to_string().contains("FOREIGN KEY"));
    assert!(std::fs::read(path).unwrap().is_empty());
    assert_eq!(std::fs::read(backup).unwrap(), b"prior original");
    assert_eq!(std::fs::read(other).unwrap(), b"other");
}

pub async fn jimaku_search_files(
    st: &AppState,
    anilist_id: i64,
    episode: Option<i64>,
) -> Result<JimakuSearchResponse> {
    jimaku_search_files_opts(st, anilist_id, episode, false).await
}

pub async fn jimaku_search_files_opts(
    st: &AppState,
    anilist_id: i64,
    episode: Option<i64>,
    force_refresh: bool,
) -> Result<JimakuSearchResponse> {
    let ep_key = episode.map(|e| e.to_string());
    jimaku_search_files_for_key(st, anilist_id, ep_key.as_deref(), force_refresh).await
}

pub async fn jimaku_search_files_for_key(
    st: &AppState,
    anilist_id: i64,
    ep_key: Option<&str>,
    force_refresh: bool,
) -> Result<JimakuSearchResponse> {
    let api_key = {
        let conn = st.db_read();
        get_jimaku_api_key(&conn)
    };
    let Some(key) = api_key else {
        return Ok(JimakuSearchResponse {
            configured: false,
            entry: None,
            files: Vec::new(),
        });
    };

    // 1. Resolve Jimaku entry for `anilist_id` (cached for 6 hours; negative lookup cached for 1 hour)
    let entry_cache_key = format!("entry:{anilist_id}");
    let cached_lookup: Option<Option<JimakuEntry>> = if force_refresh {
        None
    } else {
        let conn = st.db();
        conn.query_row(
            "SELECT payload, fetched_at FROM jimaku_cache WHERE cache_key = ?1",
            [&entry_cache_key],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()
        .ok()
        .flatten()
        .and_then(|(payload, ts)| {
            let age = now() - ts;
            if payload == "null" {
                if age < 3600 {
                    Some(None)
                } else {
                    None
                }
            } else if age < 6 * 3600 {
                serde_json::from_str::<JimakuEntry>(&payload)
                    .ok()
                    .map(Some)
            } else {
                None
            }
        })
    };

    let entry = match cached_lookup {
        Some(opt) => opt,
        None => {
            let url = format!("https://jimaku.cc/api/entries/search?anilist_id={anilist_id}");
            let resp = st
                .providers
                .http
                .get(&url)
                .header("Authorization", &key)
                .timeout(Duration::from_secs(10))
                .send()
                .await?;
            if resp.status() == reqwest::StatusCode::UNAUTHORIZED
                || resp.status() == reqwest::StatusCode::FORBIDDEN
            {
                bail!("Invalid Jimaku API key — check Settings → Integrations.");
            }
            if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                bail!("Jimaku rate limit reached. Please wait a few seconds and try again.");
            }
            if !resp.status().is_success() {
                bail!("Jimaku API returned {}", resp.status());
            }
            let entries: Vec<JimakuEntry> = resp.json().await.unwrap_or_default();
            let first = entries.into_iter().next();
            let payload_str = match first {
                Some(ref e) => serde_json::to_string(e).unwrap_or_else(|_| "null".to_string()),
                None => "null".to_string(),
            };
            let _ = st.db().execute(
                "INSERT OR REPLACE INTO jimaku_cache (cache_key, payload, fetched_at) VALUES (?1, ?2, ?3)",
                params![entry_cache_key, payload_str, now()],
            );
            first
        }
    };

    let Some(entry) = entry else {
        return Ok(JimakuSearchResponse {
            configured: true,
            entry: None,
            files: Vec::new(),
        });
    };

    // 2. Fetch all files for this Jimaku entry (cached for 10 minutes unless force_refresh)
    let files_cache_key = format!("files:{}", entry.id);
    let raw_files: Vec<serde_json::Value> = {
        let cached: Option<Vec<serde_json::Value>> = if force_refresh {
            None
        } else {
            let conn = st.db();
            conn.query_row(
                "SELECT payload, fetched_at FROM jimaku_cache WHERE cache_key = ?1",
                [&files_cache_key],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
            .filter(|(_, ts)| now() - *ts < 600)
            .and_then(|(p, _)| serde_json::from_str(&p).ok())
        };
        match cached {
            Some(v) => v,
            None => {
                let url = format!("https://jimaku.cc/api/entries/{}/files", entry.id);
                let resp = st
                    .providers
                    .http
                    .get(&url)
                    .header("Authorization", &key)
                    .timeout(Duration::from_secs(10))
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    bail!("Jimaku files endpoint returned {}", resp.status());
                }
                let list: Vec<serde_json::Value> = resp.json().await.unwrap_or_default();
                if let Ok(json_str) = serde_json::to_string(&list) {
                    let _ = st.db().execute(
                        "INSERT OR REPLACE INTO jimaku_cache (cache_key, payload, fetched_at) VALUES (?1, ?2, ?3)",
                        params![files_cache_key, json_str, now()],
                    );
                }
                list
            }
        }
    };

    let identity = SeriesIdentity::load(&st.db_read(), anilist_id)?;

    let mut items: Vec<JimakuFileItem> = Vec::new();
    for f in raw_files {
        let name = f
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let url = f
            .get("url")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() || url.is_empty() {
            continue;
        }
        let size = f.get("size").and_then(|x| x.as_i64()).unwrap_or(0);
        let last_modified = f
            .get("last_modified")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        let lower = name.to_ascii_lowercase();
        let is_zip = lower.ends_with(".zip");
        let is_rar = lower.ends_with(".rar") || lower.ends_with(".7z");
        let is_archive = is_zip || is_rar;
        let is_bilingual = is_likely_bilingual_or_chinese_filename(&name);

        let stem = Path::new(&name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&name);
        let detected_key = identity.key(stem);
        let detected_episode = detected_key
            .as_deref()
            .and_then(|k| k.parse::<f64>().ok())
            .filter(|n| n.is_finite());

        let mut match_score: i64 = 0;
        if let Some(target_key) = ep_key {
            if detected_key.as_deref() == Some(target_key) {
                match_score += 100;
            } else if is_zip && detected_key.is_none() {
                // Season pack archive (only genuinely unnumbered archives)
                match_score += 40;
            } else if detected_key.is_some() {
                match_score -= 50;
            }
        }
        if lower.ends_with(".srt") {
            match_score += 15;
        } else if lower.ends_with(".ass") || lower.ends_with(".ssa") {
            match_score += 14;
        } else if is_zip {
            match_score += 5;
        } else if is_rar {
            match_score -= 20;
        }
        if is_bilingual {
            // Strongly prefer pure Japanese subtitles over Chinese+Japanese bilingual fansubs!
            match_score -= 90;
        }
        if lower.contains("webfs") || lower.contains("webrip") || lower.contains("netflix") {
            match_score += 3;
        }

        items.push(JimakuFileItem {
            name,
            url,
            size,
            last_modified,
            is_archive,
            is_rar,
            is_bilingual,
            detected_episode,
            match_score,
        });
    }

    items.sort_by(|a, b| b.match_score.cmp(&a.match_score).then(a.name.cmp(&b.name)));

    Ok(JimakuSearchResponse {
        configured: true,
        entry: Some(entry),
        files: items,
    })
}

const MAX_SUBTITLE_DOWNLOAD_BYTES: usize = 32 * 1024 * 1024;

pub async fn jimaku_download_and_process(
    st: &AppState,
    anilist_id: i64,
    ep_key: &str,
    file_name: &str,
    file_url: &str,
    auto_retime: bool,
) -> Result<JimakuDownloadResult> {
    jimaku_download_and_process_opts(st, anilist_id, ep_key, file_name, file_url, auto_retime, true)
        .await
}

pub async fn jimaku_download_and_process_opts(
    st: &AppState,
    anilist_id: i64,
    ep_key: &str,
    file_name: &str,
    file_url: &str,
    auto_retime: bool,
    strip_bilingual: bool,
) -> Result<JimakuDownloadResult> {
    let lower_name = file_name.to_ascii_lowercase();
    let single_ext = if !lower_name.ends_with(".zip") {
        let ext = Path::new(file_name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt") {
            bail!("Unsupported subtitle file extension: .{ext}");
        }
        Some(ext)
    } else {
        None
    };

    let parsed_url =
        reqwest::Url::parse(file_url).map_err(|_| anyhow!("Invalid Jimaku download URL"))?;
    if !matches!(parsed_url.scheme(), "https" | "http") {
        bail!("Unsupported subtitle URL scheme: {}", parsed_url.scheme());
    }

    let api_key = get_jimaku_api_key(&st.db_read());
    let mut header_pairs: Vec<(String, String)> = Vec::new();
    if parsed_url.scheme() == "https" && parsed_url.host_str() == Some("jimaku.cc") {
        if let Some(k) = api_key {
            header_pairs.push(("Authorization".to_string(), k));
        }
    }

    let bytes = crate::net_util::fetch_public_bytes_limited(
        file_url,
        &header_pairs,
        MAX_SUBTITLE_DOWNLOAD_BYTES,
        30,
    )
    .await
    .map_err(|e| anyhow!(e))?;

    process_download(st, anilist_id, ep_key, file_name, single_ext, bytes, auto_retime, strip_bilingual).await
}

async fn process_download(
    st: &AppState, anilist_id: i64, ep_key: &str, file_name: &str,
    single_ext: Option<String>, bytes: Vec<u8>, auto_retime: bool, strip_bilingual: bool,
) -> Result<JimakuDownloadResult> {
    if single_ext.is_some() {
        let stem = Path::new(file_name).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if !SeriesIdentity::load(&st.db_read(), anilist_id)?.accepts(stem, ep_key) {
            bail!("This subtitle belongs to a different episode. No files were changed.");
        }
    }
    let local_video_path: Option<PathBuf> = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT path FROM local_files WHERE anilist_id = ?1 AND ep_key = ?2 ORDER BY id LIMIT 1",
            params![anilist_id, ep_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    };
    let data_dir = st.data_dir.clone();
    let ep_key_owned = ep_key.to_string();
    let file_name_owned = file_name.to_string();

    let (
        mut saved_paths,
        mut linked_count,
        mut stripped_bilingual_lines,
        mut retime_report,
        mut pending_upserts,
        extracted_pack,
    ) = tokio::task::spawn_blocking(
        move || -> Result<(
            Vec<String>,
            usize,
            usize,
            Option<RetimeReport>,
            Vec<PendingUpsert>,
            Option<(PathBuf, Vec<PathBuf>)>,
        )> {
            let orig_dir = sub_originals_dir(&data_dir, anilist_id);
            std::fs::create_dir_all(&orig_dir)?;

            let mut saved_paths = Vec::new();
            let mut linked_count = 0usize;
            let mut stripped_total = 0usize;
            let mut retime_report: Option<RetimeReport> = None;
            let mut upserts = Vec::new();

            if let Some(ext) = single_ext {
                let cc = detect_cc_tag(&file_name_owned);
                let safe_ep: String = ep_key_owned
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                    .collect();

                // Always keep an untouched lossless original in `<AppData>/sub_originals/<anilist_id>/`
                let originals = tempfile::tempdir_in(&orig_dir)?;
                let orig_backup = originals.path().join(format!("ep{safe_ep}.orig.{ext}"));
                write_subtitle(&orig_backup, &bytes)?;

                // Optionally strip Chinese lines from bilingual `ZH+JA` subs into a clean working file
                let working_src = if strip_bilingual {
                    if let Ok(raw_txt) = std::str::from_utf8(&bytes) {
                        let (cleaned, n_strip) = strip_bilingual_chinese_lines(raw_txt, &ext);
                        if n_strip > 0 {
                            stripped_total += n_strip;
                            let clean_path = originals.path().join(format!("ep{safe_ep}.ja_clean.{ext}"));
                            write_subtitle(&clean_path, cleaned.as_bytes())?;
                            clean_path
                        } else {
                            orig_backup.clone()
                        }
                    } else {
                        orig_backup.clone()
                    }
                } else {
                    orig_backup.clone()
                };

                let dest_path = if let Some(ref vpath) = local_video_path {
                    build_target_sub_path(vpath, "ja", cc, &ext)
                } else {
                    let safe_name: String = file_name_owned
                        .chars()
                        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
                        .collect();
                    orig_dir.join(format!("ep{safe_ep}_{safe_name}"))
                };

                let staged = stage_for(&dest_path)?;
                let mut was_retimed = false;
                let mut offset_ms = None;

                if auto_retime {
                    if let Some(ref vpath) = local_video_path {
                        if let Ok(mut rt) = retime_subtitle_file(&working_src, vpath, &staged) {
                            rt.subtitle_path = orig_dir.join(working_src.file_name().unwrap()).to_string_lossy().into_owned();
                            rt.output_path = dest_path.to_string_lossy().into_owned();
                            was_retimed = true;
                            offset_ms = Some(rt.offset_ms);
                            retime_report = Some(rt);
                        }
                    }
                }
                if !was_retimed {
                    write_subtitle(&staged, &std::fs::read(&working_src)?)?;
                }

                let p_str = dest_path.to_string_lossy().to_string();
                upserts.push(PendingUpsert {
                    originals: Some(originals),
                    staged: Some(staged),
                    video: local_video_path,
                    ep_key: ep_key_owned,
                    path: p_str.clone(),
                    lang: "ja".to_string(),
                    cc,
                    was_retimed,
                    offset_ms,
                });
                saved_paths.push(p_str);
                linked_count = 1;
                Ok((saved_paths, linked_count, stripped_total, retime_report, upserts, None))
            } else {
                let pack_dir = orig_dir.join("pack");
                let _ = std::fs::remove_dir_all(&pack_dir);
                let extracted = extract_subtitles_from_zip(&bytes, &pack_dir)?;
                if extracted.is_empty() {
                    bail!("No .srt/.ass/.vtt subtitle files were found inside the .zip archive.");
                }
                Ok((
                    saved_paths,
                    linked_count,
                    stripped_total,
                    retime_report,
                    upserts,
                    Some((pack_dir, extracted)),
                ))
            }
        },
    )
    .await??;

    let mut failures = Vec::new();
    if let Some((pack_dir, extracted)) = extracted_pack {
        let mut preview = preview_subtitle_matches(&st.db_read(), anilist_id, Some(&pack_dir), "ja")?;
        // The general preview also searches sidecars in the library.
        preview.matches.retain(|item| extracted.iter().any(|p| p == Path::new(&item.source_path)));
        let single_selected = if let [file] = extracted.as_slice() {
            let conn = st.db_read();
            let identity = SeriesIdentity::load(&conn, anilist_id)?;
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            let archive_stem = Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            let matches_target = match identity.key(stem).as_deref() {
                Some(k) => k == ep_key,
                None => identity.accepts(archive_stem, ep_key),
            };
            if !matches_target {
                bail!("This archive belongs to a different episode. No files were changed.");
            }
            preview.matches.retain(|m| m.ep_key == ep_key);
            true
        } else {
            false
        };
        let orig_dir = sub_originals_dir(&st.data_dir, anilist_id);
        let ep_key_owned = ep_key.to_string();
        let video_path: Option<PathBuf> = {
            let conn = st.db_read();
            conn.query_row(
                "SELECT path FROM local_files WHERE anilist_id = ?1 AND ep_key = ?2 ORDER BY id LIMIT 1",
                params![anilist_id, ep_key],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(PathBuf::from)
            .filter(|p| p.is_file())
        };

        let (pack_paths, pack_count, pack_stripped, pack_rt, pack_upserts, errors) = tokio::task::spawn_blocking(
            move || -> Result<(Vec<String>, usize, usize, Option<RetimeReport>, Vec<PendingUpsert>, Vec<String>)> {
                let mut sp = Vec::new();
                let mut lc = 0usize;
                let mut st_cnt = 0usize;
                let mut rt_rep = None;
                let mut ups = Vec::new();
                let mut errors = Vec::new();

                if !preview.matches.is_empty() {
                    for m in preview.matches {
                        let key = m.ep_key.clone();
                        let ep_res: Result<()> = (|| {
                            let src_pb = PathBuf::from(&m.source_path);
                            let ext = src_pb
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("srt")
                                .to_ascii_lowercase();
                            let safe_ep: String = m
                                .ep_key
                                .chars()
                                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                                .collect();
                            let originals = tempfile::tempdir_in(&orig_dir)?;
                            let orig_backup = originals.path().join(format!("ep{safe_ep}.orig.{ext}"));
                            write_subtitle(&orig_backup, &std::fs::read(&src_pb)?)?;

                            let working_src = if strip_bilingual {
                                if let Ok(raw_txt) = std::fs::read_to_string(&orig_backup) {
                                    let (cleaned, n_strip) = strip_bilingual_chinese_lines(&raw_txt, &ext);
                                    if n_strip > 0 {
                                        st_cnt += n_strip;
                                        let clean_path = originals.path().join(format!("ep{safe_ep}.ja_clean.{ext}"));
                                        write_subtitle(&clean_path, cleaned.as_bytes())?;
                                        clean_path
                                    } else {
                                        orig_backup.clone()
                                    }
                                } else {
                                    orig_backup.clone()
                                }
                            } else {
                                orig_backup.clone()
                            };

                            let vpath = Path::new(&m.video_path);
                            let sidecar_dest = if vpath.is_file() {
                                build_target_sub_path(vpath, "ja", m.cc, &ext)
                            } else {
                                PathBuf::from(&m.target_path)
                            };

                            let staged = stage_for(&sidecar_dest)?;
                            let mut was_retimed = false;
                            let mut offset_ms = None;

                            if auto_retime && vpath.is_file() {
                                if let Ok(mut rt) = retime_subtitle_file(&working_src, vpath, &staged) {
                                    rt.subtitle_path = orig_dir.join(working_src.file_name().unwrap()).to_string_lossy().into_owned();
                                    rt.output_path = sidecar_dest.to_string_lossy().into_owned();
                                    was_retimed = true;
                                    offset_ms = Some(rt.offset_ms);
                                    if m.ep_key == ep_key_owned {
                                        rt_rep = Some(rt);
                                    }
                                }
                            }
                            if !was_retimed {
                                write_subtitle(&staged, &std::fs::read(&working_src)?)?;
                            }
                            let p_str = sidecar_dest.to_string_lossy().to_string();
                            ups.push(PendingUpsert {
                                originals: Some(originals),
                                staged: Some(staged),
                                video: vpath.is_file().then(|| vpath.to_path_buf()),
                                ep_key: m.ep_key,
                                path: p_str.clone(),
                                lang: "ja".to_string(),
                                cc: m.cc,
                                was_retimed,
                                offset_ms,
                            });
                            sp.push(p_str);
                            lc += 1;
                            Ok(())
                        })();
                        if let Err(e) = ep_res {
                            errors.push(format!("Episode {key}: {e}"));
                        }
                    }
                } else if single_selected {
                    let first = &extracted[0];
                    let ext = first
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("srt")
                        .to_ascii_lowercase();
                    let fname = first
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let cc = detect_cc_tag(&fname);
                    let safe_ep: String = ep_key_owned
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                        .collect();
                    let originals = tempfile::tempdir_in(&orig_dir)?;
                    let orig_backup = originals.path().join(format!("ep{safe_ep}.orig.{ext}"));
                    write_subtitle(&orig_backup, &std::fs::read(first)?)?;

                    let working_src = if strip_bilingual {
                        if let Ok(raw_txt) = std::fs::read_to_string(&orig_backup) {
                            let (cleaned, n_strip) = strip_bilingual_chinese_lines(&raw_txt, &ext);
                            if n_strip > 0 {
                                st_cnt += n_strip;
                                let clean_path = originals.path().join(format!("ep{safe_ep}.ja_clean.{ext}"));
                                write_subtitle(&clean_path, cleaned.as_bytes())?;
                                clean_path
                            } else {
                                orig_backup.clone()
                            }
                        } else {
                            orig_backup.clone()
                        }
                    } else {
                        orig_backup.clone()
                    };

                    let staged;
                    let mut final_path = orig_dir.join(format!("ep{safe_ep}.ja.{ext}"));
                    let mut was_retimed = false;
                    let mut offset_ms = None;

                    if let Some(ref vpath) = video_path {
                        let sidecar_dest = build_target_sub_path(vpath, "ja", cc, &ext);
                        let temp = stage_for(&sidecar_dest)?;
                        if auto_retime {
                            if let Ok(mut rt) = retime_subtitle_file(&working_src, vpath, &temp) {
                                rt.subtitle_path = orig_dir.join(working_src.file_name().unwrap()).to_string_lossy().into_owned();
                                rt.output_path = sidecar_dest.to_string_lossy().into_owned();
                                was_retimed = true;
                                offset_ms = Some(rt.offset_ms);
                                rt_rep = Some(rt);
                            }
                        }
                        if !was_retimed {
                            write_subtitle(&temp, &std::fs::read(&working_src)?)?;
                        }
                        final_path = sidecar_dest;
                        staged = temp;
                    } else {
                        staged = stage_for(&final_path)?;
                        write_subtitle(&staged, &std::fs::read(&working_src)?)?;
                    }

                    let p_str = final_path.to_string_lossy().to_string();
                    ups.push(PendingUpsert {
                        originals: Some(originals),
                        staged: Some(staged),
                        video: video_path,
                        ep_key: ep_key_owned,
                        path: p_str.clone(),
                        lang: "ja".to_string(),
                        cc,
                        was_retimed,
                        offset_ms,
                    });
                    sp.push(p_str);
                    lc += 1;
                }
                Ok((sp, lc, st_cnt, rt_rep, ups, errors))
            },
        )
        .await??;

        failures = errors;
        saved_paths.extend(pack_paths);
        linked_count += pack_count;
        stripped_bilingual_lines += pack_stripped;
        if pack_rt.is_some() {
            retime_report = pack_rt;
        }
        pending_upserts.extend(pack_upserts);
    }

    let ep_sub = link_downloads(&st.db(), anilist_id, ep_key, pending_upserts, failures)?;

    let mut loaded_into_mpv = false;
    if let Some(ref sub_to_load) = ep_sub {
        loaded_into_mpv =
            crate::player::try_hotload_subtitle_in_mpv(st, anilist_id, ep_key, sub_to_load).await;
        if let Some(ref mut rt) = retime_report {
            rt.loaded_into_mpv = loaded_into_mpv;
        }
    }

    Ok(JimakuDownloadResult {
        saved_paths,
        linked_count,
        stripped_bilingual_lines,
        retime_report,
        loaded_into_mpv,
    })
}

fn select_prefetch_candidate<'a>(
    files: &'a [JimakuFileItem],
    identity: &SeriesIdentity,
    episode: i64,
) -> Option<&'a JimakuFileItem> {
    let target_key = episode.to_string();
    let key_of = |f: &JimakuFileItem| {
        let stem = Path::new(&f.name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&f.name);
        identity.key(stem)
    };
    let is_exact = |f: &JimakuFileItem| key_of(f).as_deref() == Some(target_key.as_str());
    let is_pack = |f: &JimakuFileItem| {
        !f.is_rar && f.is_archive && f.detected_episode.is_none() && key_of(f).is_none()
    };

    files
        .iter()
        .find(|f| !f.is_rar && !f.is_bilingual && is_exact(f) && f.match_score >= 90)
        .or_else(|| files.iter().find(|f| !f.is_bilingual && is_pack(f)))
        .or_else(|| {
            // Only fall back to a bilingual file if zero pure-Japanese files exist on Jimaku
            // (`strip_bilingual_chinese_lines` will automatically clean out the Chinese lines!)
            files.iter().find(|f| !f.is_rar && is_exact(f))
        })
        .or_else(|| files.iter().find(|f| is_pack(f)))
}

/// Check if Japanese subtitles for `(anilist_id, episode)` are available on Jimaku,
/// and if so, prefetch & link them into `linked_subtitles` so they are ready immediately.
pub async fn check_and_prefetch_jimaku_episode(
    st: &AppState,
    anilist_id: i64,
    episode: i64,
) -> bool {
    let ep_key = episode.to_string();
    if has_saved_subtitle(&st.db(), anilist_id, &ep_key) {
        return true;
    }
    let has_key = {
        let conn = st.db();
        get_jimaku_api_key(&conn).is_some()
    };
    if !has_key {
        return false;
    }

    let Ok(resp) = jimaku_search_files(st, anilist_id, Some(episode)).await else {
        return false;
    };
    let identity = SeriesIdentity::load(&st.db_read(), anilist_id).unwrap_or_default();
    let Some(best) = select_prefetch_candidate(&resp.files, &identity, episode) else {
        return false;
    };

    let auto_retime = {
        let conn = st.db_read();
        db::get_setting(&conn, "pref.jimaku_auto_retime")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true)
    };
    jimaku_download_and_process(st, anilist_id, &ep_key, &best.name, &best.url, auto_retime)
        .await
        .map(|r| r.linked_count > 0 || !r.saved_paths.is_empty())
        .unwrap_or(false)
}

#[tokio::test]
async fn direct_download_never_installs_an_unrelated_special() {
    let dir = tempfile::tempdir().unwrap();
    let conn = crate::db::open(&dir.path().join("test.db")).unwrap();
    conn.execute_batch("INSERT INTO media(anilist_id,title_romaji,format,fetched_at) VALUES(1,'Show','TV',0)").unwrap();
    let state = AppState::new(conn, dir.path().into(), crate::watcher::WatcherHandle::new().0);
    for name in ["Show S00E01.srt", "Show OVA 01.srt", "Show - 02.srt"] {
        let result = process_download(&state, 1, "1", name, Some("srt".into()), b"test".to_vec(), false, false).await;
        assert!(result.is_err(), "{name}");
        assert!(list_linked_subtitles(&state.db(), 1).unwrap().is_empty());
    }
}

#[test]
fn season_zero_requires_an_exact_unambiguous_mapping() {
    let ep = KnownEpisodeTarget {
        ep_key: "1".into(), number: 1, tvdb_season: Some(0), tvdb_episode: Some(7),
        absolute_number: None, video_path: "episode.mkv".into(),
    };
    let targets = [ep.clone()];
    assert_eq!(resolve_episode_target(Some(0),7,&targets,0).unwrap().0.number, 1);
    assert!(resolve_episode_target(Some(0),1,&targets,0).is_err());
    assert!(resolve_episode_target(Some(0),7,&[ep.clone(),ep],0).is_err());
}

#[cfg(test)]
fn single_entry_zip(name: &str, payload: &[u8]) -> Vec<u8> {
    let name_bytes = name.as_bytes();
    let mut crc_hasher = flate2::Crc::new();
    crc_hasher.update(payload);
    let crc = crc_hasher.sum();
    let mut local = vec![0u8; 30];
    local[..4].copy_from_slice(b"PK\x03\x04");
    local[4..6].copy_from_slice(&20u16.to_le_bytes());
    local[14..18].copy_from_slice(&crc.to_le_bytes());
    local[18..22].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    local[22..26].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    local[26..28].copy_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    let mut central = vec![0u8; 46];
    central[..4].copy_from_slice(b"PK\x01\x02");
    central[6..30].copy_from_slice(&local[4..28]);
    central.extend_from_slice(name_bytes);
    local.extend_from_slice(name_bytes);
    local.extend_from_slice(payload);
    let mut end = vec![0u8; 22];
    end[..4].copy_from_slice(b"PK\x05\x06");
    end[8..10].copy_from_slice(&1u16.to_le_bytes());
    end[10..12].copy_from_slice(&1u16.to_le_bytes());
    end[12..16].copy_from_slice(&(central.len() as u32).to_le_bytes());
    end[16..20].copy_from_slice(&(local.len() as u32).to_le_bytes());
    [local, central, end].concat()
}

#[tokio::test]
async fn fractional_jimaku_names_never_rank_or_install_as_episode_five_or_wrong_season() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::db::open(&dir.path().join("kyomi.db")).unwrap();
    db.execute_batch(
        "INSERT INTO libraries(id,name,created_at) VALUES(1,'test',0);
         INSERT INTO media(anilist_id,title_romaji,format,fetched_at) VALUES(1,'Show','TV',0);
         INSERT INTO settings(key,value) VALUES('pref.jimaku_api_key','test-key');",
    )
    .unwrap();
    for ep in [1i64, 5, 12, 25] {
        db.execute(
            "INSERT INTO episodes(anilist_id,ep_key,number,tvdb_season,tvdb_episode,is_special)
             VALUES(1,?1,?2,1,?2,0)",
            params![ep.to_string(), ep],
        )
        .unwrap();
    }
    for key in ["5", "25", "12.5", "13.5", "12.25"] {
        let video = dir.path().join(format!("{key}.mkv"));
        std::fs::write(&video, b"video").unwrap();
        let sidecar = video.with_extension("ja.srt");
        std::fs::write(&sidecar, format!("orig-{key}")).unwrap();
        db.execute(
            "INSERT INTO local_files(library_id,path,size,mtime,parsed,anilist_id,ep_key,added_at)
             VALUES(1,?1,5,0,'{}',1,?2,0)",
            params![video.to_string_lossy(), key],
        )
        .unwrap();
        if key == "5" || key == "25" {
            upsert_linked_subtitle(
                &db,
                1,
                key,
                &sidecar.to_string_lossy(),
                "ja",
                false,
                "sidecar",
                false,
                None,
            )
            .unwrap();
        }
    }

    let entry = serde_json::json!({"id": 99, "name": "Show", "anilistId": 1});
    let raw_files = serde_json::json!([
        {"name": "Show S01E05.srt", "url": "https://jimaku.cc/f/ep5", "size": 100},
        {"name": "Show Complete Pack.zip", "url": "https://jimaku.cc/f/pack", "size": 200},
        {"name": "Show EP12.5.srt", "url": "https://jimaku.cc/f/ep12_5", "size": 100},
        {"name": "Show 1x13.5.srt", "url": "https://jimaku.cc/f/1x13_5", "size": 100},
        {"name": "Show #12.5.srt", "url": "https://jimaku.cc/f/hash12_5", "size": 100},
        {"name": "Show EP12.25.srt", "url": "https://jimaku.cc/f/ep12_25", "size": 100},
        {"name": "Show 第12.5話.srt", "url": "https://jimaku.cc/f/kanji12_5", "size": 100},
        {"name": "Show S01E12.5.srt", "url": "https://jimaku.cc/f/s01e12_5", "size": 100},
        {"name": "Show S02E12.5.srt", "url": "https://jimaku.cc/f/s02e12_5", "size": 100},
        {"name": "Show 2x13.5.srt", "url": "https://jimaku.cc/f/2x13_5", "size": 100},
        {"name": "Show S01E12.5.zip", "url": "https://jimaku.cc/f/s01e12_5_zip", "size": 150},
        {"name": "Show S02E12.5.zip", "url": "https://jimaku.cc/f/s02e12_5_zip", "size": 150}
    ]);
    db.execute(
        "INSERT INTO jimaku_cache(cache_key,payload,fetched_at) VALUES('entry:1',?1,?2),('files:99',?3,?2)",
        params![entry.to_string(), now(), raw_files.to_string()],
    )
    .unwrap();

    let state = AppState::new(db, dir.path().into(), crate::watcher::WatcherHandle::new().0);

    // Integer extractor declines all fractional forms without rounding.
    for stem in [
        "Show EP12.5",
        "Show 1x13.5",
        "Show #12.5",
        "Show EP12.25",
        "Show 第12.5話",
        "Show S01E12.5",
        "Show S02E12.5",
    ] {
        assert_eq!(extract_sub_episode(stem), (None, None), "{stem}");
    }

    // Search scoring for episode 5: none of the fractional names or recap ZIPs may match ep 5 or get +40 pack boost.
    let res5 = jimaku_search_files(&state, 1, Some(5)).await.unwrap();
    let score_of = |name: &str| res5.files.iter().find(|f| f.name == name).unwrap();
    assert_eq!(score_of("Show S01E05.srt").match_score, 115);
    assert_eq!(score_of("Show S01E05.srt").detected_episode, Some(5.0));
    assert_eq!(score_of("Show Complete Pack.zip").match_score, 45);
    assert_eq!(score_of("Show Complete Pack.zip").detected_episode, None);
    for (name, expected_ep) in [
        ("Show EP12.5.srt", Some(12.5)),
        ("Show 1x13.5.srt", Some(13.5)),
        ("Show #12.5.srt", Some(12.5)),
        ("Show EP12.25.srt", Some(12.25)),
        ("Show 第12.5話.srt", Some(12.5)),
        ("Show S01E12.5.srt", Some(12.5)),
        ("Show S02E12.5.srt", None),
        ("Show 2x13.5.srt", None),
    ] {
        let item = score_of(name);
        assert_eq!(item.detected_episode, expected_ep, "{name}");
        assert!(
            item.match_score < 0,
            "{name} should be penalized for ep 5, got score={} detected={:?}",
            item.match_score,
            item.detected_episode
        );
    }
    for (zip_name, expected_ep) in [
        ("Show S01E12.5.zip", Some(12.5)),
        ("Show S02E12.5.zip", None),
    ] {
        let recap_zip = score_of(zip_name);
        assert_eq!(recap_zip.detected_episode, expected_ep, "{zip_name}");
        assert!(
            recap_zip.match_score < 0,
            "{zip_name} must not get +40 season-pack boost, got score={}",
            recap_zip.match_score
        );
    }

    // Search scoring for episode 25: EP12.25 must not match episode 25.
    let res25 = jimaku_search_files(&state, 1, Some(25)).await.unwrap();
    let ep12_25_for_25 = res25
        .files
        .iter()
        .find(|f| f.name == "Show EP12.25.srt")
        .unwrap();
    assert_eq!(ep12_25_for_25.detected_episode, Some(12.25));
    assert!(ep12_25_for_25.match_score < 0);

    // Auto-prefetch must never pick fractional files or recap/wrong-season ZIPs for episode 5.
    let identity = SeriesIdentity::load(&state.db_read(), 1).unwrap();
    let only_recaps: Vec<JimakuFileItem> = res5
        .files
        .iter()
        .filter(|f| f.name != "Show S01E05.srt" && f.name != "Show Complete Pack.zip")
        .cloned()
        .collect();
    assert!(select_prefetch_candidate(&only_recaps, &identity, 5).is_none());
    let without_ep5: Vec<JimakuFileItem> = res5
        .files
        .iter()
        .filter(|f| f.name != "Show S01E05.srt")
        .cloned()
        .collect();
    assert_eq!(
        select_prefetch_candidate(&without_ep5, &identity, 5)
            .map(|f| f.name.as_str()),
        Some("Show Complete Pack.zip")
    );

    // Search scoring targeting recap keys ranks matching recaps at top and penalizes conflicting seasons.
    let res_12_5 = jimaku_search_files_for_key(&state, 1, Some("12.5"), false)
        .await
        .unwrap();
    for name in [
        "Show EP12.5.srt",
        "Show #12.5.srt",
        "Show 第12.5話.srt",
        "Show S01E12.5.srt",
        "Show S01E12.5.zip",
    ] {
        let item = res_12_5.files.iter().find(|f| f.name == name).unwrap();
        assert!(
            item.match_score >= 100,
            "{name} should match recap 12.5, got {}",
            item.match_score
        );
    }
    for name in ["Show S02E12.5.srt", "Show S02E12.5.zip", "Show S01E05.srt"] {
        let item = res_12_5.files.iter().find(|f| f.name == name).unwrap();
        assert!(
            item.match_score < 0,
            "{name} must not rank for Season 1 recap 12.5, got {}",
            item.match_score
        );
    }
    let res_13_5 = jimaku_search_files_for_key(&state, 1, Some("13.5"), false)
        .await
        .unwrap();
    assert!(
        res_13_5
            .files
            .iter()
            .find(|f| f.name == "Show 1x13.5.srt")
            .unwrap()
            .match_score
            >= 100
    );
    assert!(
        res_13_5
            .files
            .iter()
            .find(|f| f.name == "Show 2x13.5.srt")
            .unwrap()
            .match_score
            < 0
    );
    let res_12_25 = jimaku_search_files_for_key(&state, 1, Some("12.25"), false)
        .await
        .unwrap();
    assert!(
        res_12_25
            .files
            .iter()
            .find(|f| f.name == "Show EP12.25.srt")
            .unwrap()
            .match_score
            >= 100
    );

    // Direct download and single-file ZIP must reject fractional names for episode 5 and 25, preserving state.
    for name in [
        "Show EP12.5.srt",
        "Show 1x13.5.srt",
        "Show #12.5.srt",
        "Show 第12.5話.srt",
        "Show S01E12.5.srt",
        "Show S02E12.5.srt",
    ] {
        assert!(
            process_download(&state, 1, "5", name, Some("srt".into()), b"bad".to_vec(), false, false)
                .await
                .is_err(),
            "direct {name} must be rejected for ep 5"
        );
        assert!(
            process_download(&state, 1, "5", "recap.zip", None, single_entry_zip(name, b"bad"), false, false)
                .await
                .is_err(),
            "zip {name} must be rejected for ep 5"
        );
    }
    assert!(
        process_download(
            &state,
            1,
            "5",
            "Show S01E12.5.zip",
            None,
            single_entry_zip("sub.ja.srt", b"bad"),
            false,
            false
        )
        .await
        .is_err()
    );
    assert!(
        process_download(&state, 1, "25", "Show EP12.25.srt", Some("srt".into()), b"bad".to_vec(), false, false)
            .await
            .is_err()
    );
    assert!(
        process_download(&state, 1, "25", "recap.zip", None, single_entry_zip("Show EP12.25.srt", b"bad"), false, false)
            .await
            .is_err()
    );

    // Conflicting season S02E12.5 / 2x13.5 must be rejected for Season 1 recaps.
    assert!(
        process_download(&state, 1, "12.5", "Show S02E12.5.srt", Some("srt".into()), b"bad".to_vec(), false, false)
            .await
            .is_err()
    );
    assert!(
        process_download(&state, 1, "12.5", "Show S02E12.5.zip", None, single_entry_zip("Show S02E12.5.srt", b"bad"), false, false)
            .await
            .is_err()
    );
    assert!(
        process_download(&state, 1, "12.5", "Show S02E12.5.zip", None, single_entry_zip("sub.ja.srt", b"bad"), false, false)
            .await
            .is_err()
    );
    assert!(
        process_download(&state, 1, "13.5", "Show 2x13.5.srt", Some("srt".into()), b"bad".to_vec(), false, false)
            .await
            .is_err()
    );

    // Unrelated episode 5 and 25 files and DB links remain completely untouched.
    assert_eq!(std::fs::read(dir.path().join("5.ja.srt")).unwrap(), b"orig-5");
    assert_eq!(std::fs::read(dir.path().join("25.ja.srt")).unwrap(), b"orig-25");
    assert_eq!(
        episode_subtitle_paths(&state.db(), 1, "5"),
        vec![dir.path().join("5.ja.srt").to_string_lossy().to_string()]
    );
    assert_eq!(
        episode_subtitle_paths(&state.db(), 1, "25"),
        vec![dir.path().join("25.ja.srt").to_string_lossy().to_string()]
    );

    // Correct recap targeting across direct download and single-file ZIP.
    for (key, name) in [
        ("12.5", "Show EP12.5.srt"),
        ("12.5", "Show #12.5.srt"),
        ("12.5", "Show 第12.5話.srt"),
        ("12.5", "Show S01E12.5.srt"),
        ("13.5", "Show 1x13.5.srt"),
        ("12.25", "Show EP12.25.srt"),
    ] {
        process_download(&state, 1, key, name, Some("srt".into()), b"direct-ok".to_vec(), false, false)
            .await
            .unwrap_or_else(|e| panic!("direct {name} should target {key}: {e}"));
        assert_eq!(std::fs::read(dir.path().join(format!("{key}.ja.srt"))).unwrap(), b"direct-ok");
        process_download(&state, 1, key, "recap.zip", None, single_entry_zip(name, b"zip-ok"), false, false)
            .await
            .unwrap_or_else(|e| panic!("zip {name} should target {key}: {e}"));
        assert_eq!(std::fs::read(dir.path().join(format!("{key}.ja.srt"))).unwrap(), b"zip-ok");
    }
    assert_eq!(std::fs::read(dir.path().join("5.ja.srt")).unwrap(), b"orig-5");
    assert_eq!(std::fs::read(dir.path().join("25.ja.srt")).unwrap(), b"orig-25");
    assert_eq!(
        episode_subtitle_paths(&state.db(), 1, "5"),
        vec![dir.path().join("5.ja.srt").to_string_lossy().to_string()]
    );
    assert_eq!(
        episode_subtitle_paths(&state.db(), 1, "25"),
        vec![dir.path().join("25.ja.srt").to_string_lossy().to_string()]
    );
}

#[tokio::test]
async fn rejected_season_never_reenters_through_offset_fallback_across_search_download_zip_and_heal() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::db::open(&dir.path().join("kyomi.db")).unwrap();
    db.execute_batch(
        "INSERT INTO libraries(id,name,created_at) VALUES(1,'test',0);
         INSERT INTO media(anilist_id,title_romaji,format,fetched_at) VALUES(10,'Show','TV',0);
         INSERT INTO media(anilist_id,title_romaji,format,fetched_at) VALUES(11,'SpecialShow','OVA',0);
         INSERT INTO settings(key,value) VALUES('pref.jimaku_api_key','test-key');
         INSERT INTO episodes(anilist_id,ep_key,number,tvdb_season,tvdb_episode,absolute_number,is_special)
         VALUES(10,'1',1,2,1,13,0);
         INSERT INTO episodes(anilist_id,ep_key,number,tvdb_season,tvdb_episode,absolute_number,is_special)
         VALUES(11,'1',1,0,1,NULL,0);",
    )
    .unwrap();

    let ep1_video = dir.path().join("s2_ep1.mkv");
    std::fs::write(&ep1_video, b"video").unwrap();
    let ep1_sidecar = ep1_video.with_extension("ja.srt");
    std::fs::write(&ep1_sidecar, b"orig-s2-ep1").unwrap();
    db.execute(
        "INSERT INTO local_files(library_id,path,size,mtime,parsed,anilist_id,ep_key,added_at)
         VALUES(1,?1,5,0,'{}',10,'1',0)",
        params![ep1_video.to_string_lossy()],
    )
    .unwrap();
    upsert_linked_subtitle(
        &db,
        10,
        "1",
        &ep1_sidecar.to_string_lossy(),
        "ja",
        false,
        "sidecar",
        false,
        None,
    )
    .unwrap();

    let s0_video = dir.path().join("s0_ep1.mkv");
    std::fs::write(&s0_video, b"video").unwrap();
    db.execute(
        "INSERT INTO local_files(library_id,path,size,mtime,parsed,anilist_id,ep_key,added_at)
         VALUES(1,?1,5,0,'{}',11,'1',0)",
        params![s0_video.to_string_lossy()],
    )
    .unwrap();

    let entry = serde_json::json!({"id": 100, "name": "Show S2", "anilistId": 10});
    let raw_files = serde_json::json!([
        {"name": "Show.S01E13.srt", "url": "https://jimaku.cc/f/s01e13", "size": 100},
        {"name": "Show.S03E13.srt", "url": "https://jimaku.cc/f/s03e13", "size": 100},
        {"name": "Show.S01E02.srt", "url": "https://jimaku.cc/f/s01e02", "size": 100},
        {"name": "Show.S01E13.zip", "url": "https://jimaku.cc/f/s01e13_zip", "size": 150},
        {"name": "Show.S00E01.srt", "url": "https://jimaku.cc/f/s00e01", "size": 100},
        {"name": "Show.S02E01.srt", "url": "https://jimaku.cc/f/s02e01", "size": 100},
        {"name": "Show - 13.srt", "url": "https://jimaku.cc/f/abs13", "size": 100}
    ]);
    db.execute(
        "INSERT INTO jimaku_cache(cache_key,payload,fetched_at) VALUES('entry:10',?1,?2),('files:100',?3,?2)",
        params![entry.to_string(), now(), raw_files.to_string()],
    )
    .unwrap();

    let state = AppState::new(db, dir.path().into(), crate::watcher::WatcherHandle::new().0);

    // 1. Direct resolver and SeriesIdentity must agree on contradictory seasons and valid forms.
    let target = KnownEpisodeTarget {
        ep_key: "1".into(),
        number: 1,
        tvdb_season: Some(2),
        tvdb_episode: Some(1),
        absolute_number: Some(13),
        video_path: ep1_video.to_string_lossy().into_owned(),
    };
    assert!(resolve_episode_target(Some(1), 13, &[target.clone()], 12).is_err());
    assert!(resolve_episode_target(Some(3), 13, &[target.clone()], 12).is_err());
    assert!(resolve_episode_target(Some(1), 2, &[target.clone()], 12).is_err());
    assert!(resolve_episode_target(Some(0), 1, &[target.clone()], 12).is_err());
    assert_eq!(resolve_episode_target(None, 13, &[target.clone()], 12).unwrap().0.ep_key, "1");
    assert_eq!(resolve_episode_target(Some(2), 1, &[target.clone()], 12).unwrap().0.ep_key, "1");

    let id_s2 = SeriesIdentity::load(&state.db_read(), 10).unwrap();
    assert_eq!(id_s2.key("Show.S01E13").as_deref(), Some("S01E13"));
    assert_eq!(id_s2.key("Show.S03E13").as_deref(), Some("S03E13"));
    assert_eq!(id_s2.key("Show.S01E02").as_deref(), Some("S01E02"));
    assert_eq!(id_s2.key("Show.S00E01").as_deref(), Some("S1"));
    assert_eq!(id_s2.key("Show - 13").as_deref(), Some("1"));
    assert_eq!(id_s2.key("Show.S02E01").as_deref(), Some("1"));
    assert!(!id_s2.accepts("Show.S01E13", "1"));
    assert!(!id_s2.accepts("Show.S03E13", "1"));
    assert!(!id_s2.accepts("Show.S01E02", "1"));
    assert!(!id_s2.accepts("Show.S01E02", "2"));
    assert!(!id_s2.accepts("Show.S00E01", "1"));

    let id_s0 = SeriesIdentity::load(&state.db_read(), 11).unwrap();
    assert_eq!(id_s0.key("SpecialShow.S00E01").as_deref(), Some("1"));
    assert!(id_s0.accepts("SpecialShow.S00E01", "1"));

    // 2. Search ranking and prefetch reject contradictory seasons and preserve valid matches.
    let res = jimaku_search_files(&state, 10, Some(1)).await.unwrap();
    let item = |name: &str| res.files.iter().find(|f| f.name == name).unwrap();
    for bad in ["Show.S01E13.srt", "Show.S03E13.srt", "Show.S01E02.srt", "Show.S01E13.zip", "Show.S00E01.srt"] {
        let f = item(bad);
        assert_eq!(f.detected_episode, None, "{bad}");
        assert!(f.match_score < 0, "{bad} must be penalized for S2 ep 1, got {}", f.match_score);
    }
    for good in ["Show.S02E01.srt", "Show - 13.srt"] {
        let f = item(good);
        assert_eq!(f.detected_episode, Some(1.0), "{good}");
        assert_eq!(f.match_score, 115, "{good}");
    }
    let only_bad: Vec<JimakuFileItem> = res
        .files
        .iter()
        .filter(|f| f.name != "Show.S02E01.srt" && f.name != "Show - 13.srt")
        .cloned()
        .collect();
    assert!(select_prefetch_candidate(&only_bad, &id_s2, 1).is_none());

    // 3. Direct download and single-file ZIP reject contradictory seasons and preserve existing ep 1 sidecar.
    for bad in ["Show.S01E13.srt", "Show.S03E13.srt", "Show.S01E02.srt", "Show.S00E01.srt"] {
        assert!(
            process_download(&state, 10, "1", bad, Some("srt".into()), b"wrong".to_vec(), false, false)
                .await
                .is_err(),
            "direct {bad} must be rejected"
        );
        assert!(
            process_download(&state, 10, "1", "pack.zip", None, single_entry_zip(bad, b"wrong"), false, false)
                .await
                .is_err(),
            "zip {bad} must be rejected"
        );
    }
    assert!(
        process_download(&state, 10, "1", "Show.S01E13.zip", None, single_entry_zip("sub.ja.srt", b"wrong"), false, false)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(&ep1_sidecar).unwrap(), b"orig-s2-ep1");
    assert_eq!(
        episode_subtitle_paths(&state.db(), 10, "1"),
        vec![ep1_sidecar.to_string_lossy().to_string()]
    );

    // 4. Heal prunes contradictory-season and unmapped season-zero pack rows while preserving valid rows.
    let pack_dir = dir.path().join("pack");
    std::fs::create_dir_all(&pack_dir).unwrap();
    for bad in ["Show.S01E13.srt", "Show.S03E13.srt", "Show.S01E02.srt", "Show.S00E01.srt"] {
        let p = pack_dir.join(bad);
        std::fs::write(&p, b"wrong").unwrap();
        upsert_linked_subtitle(&state.db(), 10, "1", &p.to_string_lossy(), "ja", false, "jimaku", false, None)
            .unwrap();
    }
    let valid_abs = pack_dir.join("Show - 13.srt");
    let valid_s2 = pack_dir.join("Show.S02E01.srt");
    std::fs::write(&valid_abs, b"abs").unwrap();
    std::fs::write(&valid_s2, b"s2").unwrap();
    upsert_linked_subtitle(&state.db(), 10, "1", &valid_abs.to_string_lossy(), "ja", false, "jimaku", false, None)
        .unwrap();
    upsert_linked_subtitle(&state.db(), 10, "1", &valid_s2.to_string_lossy(), "ja", false, "jimaku", false, None)
        .unwrap();

    let healed = candidate_subtitle_paths_for_episode(&state.db(), 10, "1");
    for bad in ["Show.S01E13.srt", "Show.S03E13.srt", "Show.S01E02.srt", "Show.S00E01.srt"] {
        assert!(
            !healed.iter().any(|p| p.ends_with(bad)),
            "heal must prune contradictory pack row {bad}, remaining: {healed:?}"
        );
    }
    assert!(healed.iter().any(|p| p.ends_with("Show - 13.srt")));
    assert!(healed.iter().any(|p| p.ends_with("Show.S02E01.srt")));
    assert!(healed.iter().any(|p| p.ends_with("s2_ep1.ja.srt")));

    // Unique TVDB season-zero mapping survives heal, direct download, and single-file ZIP.
    let s0_pack = pack_dir.join("SpecialShow.S00E01.srt");
    std::fs::write(&s0_pack, b"s0-pack").unwrap();
    upsert_linked_subtitle(&state.db(), 11, "1", &s0_pack.to_string_lossy(), "ja", false, "jimaku", false, None)
        .unwrap();
    let healed_s0 = candidate_subtitle_paths_for_episode(&state.db(), 11, "1");
    assert!(healed_s0.iter().any(|p| p.ends_with("SpecialShow.S00E01.srt")));

    // Valid absolute-number, explicit correct season, and unique season-zero downloads still succeed.
    process_download(&state, 10, "1", "Show - 13.srt", Some("srt".into()), b"abs-ok".to_vec(), false, false)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&ep1_sidecar).unwrap(), b"abs-ok");
    process_download(&state, 10, "1", "Show.S02E01.srt", Some("srt".into()), b"s2-ok".to_vec(), false, false)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&ep1_sidecar).unwrap(), b"s2-ok");
    process_download(&state, 10, "1", "pack.zip", None, single_entry_zip("Show - 13.srt", b"zip-abs-ok"), false, false)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&ep1_sidecar).unwrap(), b"zip-abs-ok");
    process_download(&state, 11, "1", "SpecialShow.S00E01.srt", Some("srt".into()), b"s0-ok".to_vec(), false, false)
        .await
        .unwrap();
    assert_eq!(std::fs::read(s0_video.with_extension("ja.srt")).unwrap(), b"s0-ok");
    process_download(&state, 11, "1", "pack.zip", None, single_entry_zip("SpecialShow.S00E01.srt", b"s0-zip-ok"), false, false)
        .await
        .unwrap();
    assert_eq!(std::fs::read(s0_video.with_extension("ja.srt")).unwrap(), b"s0-zip-ok");
}
