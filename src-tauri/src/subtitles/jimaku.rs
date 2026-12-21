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

// A single archive may be selected for an episode with no local video.
// Remove a known series title before looking for conflicting episode markers.
fn single_matches(stem: &str, key: &str, season: Option<i64>, titles: &[String]) -> bool {
    let lower = stem.to_lowercase();
    let stem = titles.iter().filter_map(|title| {
        let stripped = lower.strip_prefix(&title.to_lowercase())?;
        (!stripped.starts_with(char::is_alphanumeric)).then_some(stripped)
    }).min_by_key(|s| s.len()).unwrap_or(&lower);
    static SPECIAL: OnceLock<Regex> = OnceLock::new();
    let special = SPECIAL.get_or_init(|| Regex::new(
        r"(?i)(?:^|[\s._\-\[(])(?:ova|oad|sp|special|s)[\s._-]*0*(\d{1,3})(?:v\d+)?(?:$|[\s._\-\[\]()])"
    ).unwrap());
    static RECAP: OnceLock<Regex> = OnceLock::new();
    let recap = RECAP.get_or_init(|| Regex::new(
        r"(?i)(?:^|[\s._\-\[(]|e)0*(\d{1,3}\.\d{1,2})(?:v\d+)?(?:$|[\s._\-\[\]()])"
    ).unwrap());
    if let Some(c) = recap.captures(stem) {
        return key == &c[1];
    }
    let (parsed_season, episode) = extract_sub_episode(stem);
    if parsed_season == Some(0) {
        return episode.is_some_and(|n| key == format!("S{n}"));
    }
    if parsed_season.is_none() {
        if let Some(c) = special.captures(stem) {
            return key == format!("S{}", &c[1]);
        }
    }
    if let Some(ep) = episode {
        return key.parse::<i64>() == Ok(ep)
            && !matches!((season, parsed_season), (Some(a), Some(b)) if a != b);
    }
    // A bare dotted release number may escape the general parser. Don't
    // treat an explicit conflicting number as an unnumbered selection.
    static DOTTED: OnceLock<Regex> = OnceLock::new();
    let dotted = DOTTED.get_or_init(|| Regex::new(
        r"(?i)^[._](\d{1,4})(?:v\d+)?(?:[._\s\[(]|$)"
    ).unwrap());
    for start in stem.match_indices(['.', '_']).map(|(i, _)| i) {
        if let Some(c) = dotted.captures(&stem[start..]) {
            let n = c[1].parse::<i64>().unwrap_or_default();
            if !matches!(n, 264 | 265 | 480 | 576 | 720 | 1080 | 1440 | 2160 | 1970..=2099) {
                return key.parse::<i64>() == Ok(n);
            }
        }
    }
    true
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

    let (_, prequel_offset, _) = load_series_targets(&st.db(), anilist_id).unwrap_or_default();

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
        let (_, raw_ep) = extract_sub_episode(stem);
        let detected_episode = raw_ep.map(|e| {
            if prequel_offset > 0 && e > prequel_offset {
                e - prequel_offset
            } else {
                e
            }
        });

        let mut match_score: i64 = 0;
        if let Some(target_ep) = episode {
            if detected_episode == Some(target_ep) || raw_ep == Some(target_ep) {
                match_score += 100;
            } else if is_zip && detected_episode.is_none() {
                // Season pack archive
                match_score += 40;
            } else if detected_episode.is_some() {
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
            let titles = conn.query_row(
                "SELECT title_romaji, title_english, title_native FROM media WHERE anilist_id = ?1",
                [anilist_id], |r| Ok([r.get::<_, Option<String>>(0)?, r.get(1)?, r.get(2)?])
            ).optional()?.into_iter().flatten().flatten().collect::<Vec<_>>();
            let season = conn.query_row(
                "SELECT tvdb_season FROM episodes WHERE anilist_id = ?1 AND ep_key = ?2",
                params![anilist_id, ep_key], |r| r.get::<_, Option<i64>>(0)
            ).optional()?.flatten();
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            let selected = single_matches(stem, ep_key, season, &titles);
            // A single download belongs only to the selected episode.
            // A preview may misinterpret the title or an S00 special as a regular episode.
            preview.matches.retain(|m| m.ep_key == ep_key);
            if ep_key.starts_with('S') || ep_key.contains('.') {
                preview.matches.clear();
            }
            selected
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
    let Some(best) = resp
        .files
        .iter()
        .find(|f| !f.is_rar && !f.is_bilingual && f.detected_episode == Some(episode) && f.match_score >= 90)
        .or_else(|| {
            resp.files
                .iter()
                .find(|f| !f.is_rar && !f.is_bilingual && f.is_archive && f.detected_episode.is_none())
        })
        .or_else(|| {
            // Only fall back to a bilingual file if zero pure-Japanese files exist on Jimaku
            // (`strip_bilingual_chinese_lines` will automatically clean out the Chinese lines!)
            resp.files
                .iter()
                .find(|f| !f.is_rar && f.detected_episode == Some(episode))
        })
        .or_else(|| {
            resp.files
                .iter()
                .find(|f| !f.is_rar && f.is_archive && f.detected_episode.is_none())
        })
    else {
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
