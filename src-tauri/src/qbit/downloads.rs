use super::*;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDownloadReq {
    pub anilist_id: i64,
    pub ep_key: Option<String>,
    pub title: String,
    pub magnet_or_url: String,
    #[serde(default)]
    pub fallback_magnet: Option<String>,
    pub info_hash: Option<String>,
    pub library_id: Option<i64>,
    pub custom_save_folder: Option<String>,
    /// `"all"` (default) or `"range"` for partial episode selection on batch torrents.
    #[serde(default)]
    pub batch_mode: Option<String>,
    /// Anchor starting episode (or range start when `batch_mode == "range"`).
    #[serde(default)]
    pub ep_start: Option<i64>,
    /// Inclusive range end when `batch_mode == "range"`.
    #[serde(default)]
    pub ep_end: Option<i64>,
    /// Optional explicit list of episode numbers to download.
    #[serde(default)]
    pub selected_episodes: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpandBatchReq {
    pub anilist_id: i64,
    #[serde(default)]
    pub info_hash: Option<String>,
    /// `"next_n"` | `"all_remaining"` | `"episodes"`
    pub mode: String,
    #[serde(default)]
    pub count: Option<usize>,
    #[serde(default)]
    pub episodes: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpandBatchReport {
    pub info_hash: String,
    pub unpaused_episodes: Vec<i64>,
    pub prioritized_episode: Option<i64>,
    pub batch_mode: String,
}

enum ResolvedTorrentInput {
    TorrentBytes(Vec<u8>),
    MagnetOrUrl(String),
}

/// Resolve an indexer download URL into either raw `.torrent` file bytes or a `magnet:?` URI.
/// Handles Torznab `301/302 Location: magnet:?...` redirects without failing on non-HTTP redirect schemes!
async fn resolve_torrent_input(primary: &str, fallback_magnet: Option<&str>) -> ResolvedTorrentInput {
    let trimmed = primary.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return ResolvedTorrentInput::MagnetOrUrl(trimmed.to_string());
    }

    let no_redir_client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Kyomi/1.0")
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut current_url = trimmed.to_string();
    for _ in 0..6 {
        let Ok(resp) = no_redir_client.get(&current_url).send().await else {
            break;
        };
        let status = resp.status();
        if status.is_redirection() {
            if let Some(loc) = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()) {
                let loc_trimmed = loc.trim();
                if loc_trimmed.to_ascii_lowercase().starts_with("magnet:?") {
                    return ResolvedTorrentInput::MagnetOrUrl(loc_trimmed.to_string());
                }
                if let Ok(joined) = reqwest::Url::parse(&current_url).and_then(|u| u.join(loc_trimmed)) {
                    current_url = joined.to_string();
                    continue;
                }
            }
            break;
        }
        if status.is_success() {
            if let Ok(bytes) = resp.bytes().await {
                // Valid bencoded `.torrent` files always start with `d` (dictionary)
                if bytes.first() == Some(&b'd') {
                    return ResolvedTorrentInput::TorrentBytes(bytes.to_vec());
                }
                if let Ok(as_text) = std::str::from_utf8(&bytes) {
                    let t = as_text.trim();
                    if t.to_ascii_lowercase().starts_with("magnet:?") {
                        return ResolvedTorrentInput::MagnetOrUrl(t.to_string());
                    }
                }
            }
        }
        break;
    }

    if let Some(m) = fallback_magnet.map(str::trim).filter(|m| !m.is_empty()) {
        return ResolvedTorrentInput::MagnetOrUrl(m.to_string());
    }
    ResolvedTorrentInput::MagnetOrUrl(trimmed.to_string())
}

/// Build an RFC 7578 `multipart/form-data` payload uploading raw `.torrent` bytes to `/api/v2/torrents/add`.
/// Intentionally omits `category` because qBittorrent rejects `/torrents/add` with `"Fails."` when a category isn't pre-created!
pub fn build_qbit_add_multipart(torrent_bytes: &[u8], save_path: &str) -> (String, Vec<u8>) {
    let boundary = format!("----KyomiQbitForm{}", db::random_hex_token(8));
    let mut body = Vec::with_capacity(torrent_bytes.len() + 512);

    let mut write_field = |name: &str, val: &str| {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n").as_bytes(),
        );
    };

    write_field("savepath", save_path);
    write_field("tags", "kyomi");
    write_field("autoTMM", "false");
    write_field("firstLastPiecePrio", "true");

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"torrents\"; filename=\"release.torrent\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: application/x-bittorrent\r\n\r\n");
    body.extend_from_slice(torrent_bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn queue_via_qbit_cli(
    st: &AppState,
    resolved: &ResolvedTorrentInput,
    save_path_str: &str,
) -> Result<()> {
    let exe = detect_qbit_exe(Some(&st.db_read())).ok_or_else(|| {
        anyhow!("qBittorrent executable not found. Install qBittorrent or locate qbittorrent.exe in Settings → Downloader.")
    })?;

    let target_arg = match resolved {
        ResolvedTorrentInput::TorrentBytes(bytes) => {
            let tmp_dir = st.data_dir.join("tmp_torrents");
            std::fs::create_dir_all(&tmp_dir)?;
            let tmp_file = tmp_dir.join(format!("kyomi-{}.torrent", db::random_hex_token(8)));
            std::fs::write(&tmp_file, bytes)?;
            tmp_file.to_string_lossy().to_string()
        }
        ResolvedTorrentInput::MagnetOrUrl(u) => u.clone(),
    };

    let cli_args = vec![
        "--skip-dialog=true".to_string(),
        format!("--save-path={save_path_str}"),
        target_arg,
    ];
    spawn_qbit_process(&exe, &cli_args)
}

/// Queue a magnet or `.torrent` URL in qBittorrent directly into `<LibraryRoot>/<Sanitized Show Title>/`
/// with `tags=kyomi` and `autoTMM=false`, falling back to direct `qbittorrent.exe` CLI handoff if WebUI is unavailable!
pub async fn add_download(st: &AppState, req: AddDownloadReq) -> Result<String> {
    let raw_trimmed = req.magnet_or_url.trim();
    if raw_trimmed.is_empty() {
        bail!("Empty magnet or torrent URL");
    }

    // Resolve target save path: explicit folder -> existing show folder -> `<LibraryRoot>/<Sanitized Show Title>`
    let save_dir: PathBuf = {
        let conn = st.db_read();
        if let Some(ref custom) = req.custom_save_folder.as_ref().filter(|s| !s.trim().is_empty()) {
            PathBuf::from(custom.trim())
        } else {
            let existing_show_dir: Option<String> = conn
                .query_row(
                    "SELECT g.folder_path FROM match_groups g WHERE g.anilist_id = ?1 AND g.folder_path IS NOT NULL LIMIT 1",
                    [req.anilist_id],
                    |r| r.get(0),
                )
                .ok();
            if let Some(dir) = existing_show_dir {
                PathBuf::from(dir)
            } else {
                let lib_root: String = if let Some(lid) = req.library_id {
                    conn.query_row(
                        "SELECT path FROM library_folders WHERE library_id = ?1 ORDER BY id LIMIT 1",
                        [lid],
                        |r| r.get(0),
                    )
                    .map_err(|_| anyhow!("Selected library has no folders configured."))?
                } else {
                    conn.query_row(
                        "SELECT path FROM library_folders ORDER BY id LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(|_| anyhow!("Add an Anime Library folder first in Settings → Library."))?
                };
                let show_title: String = conn
                    .query_row(
                        "SELECT COALESCE(title_english, title_romaji, title_native) FROM media WHERE anilist_id = ?1",
                        [req.anilist_id],
                        |r| r.get(0),
                    )
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| req.title.clone());
                build_series_save_path(Path::new(&lib_root), &show_title)
            }
        }
    };

    std::fs::create_dir_all(&save_dir)
        .with_context(|| format!("Failed creating target folder {}", save_dir.display()))?;
    let save_path_str = save_dir.to_string_lossy().to_string();

    let resolved = resolve_torrent_input(raw_trimmed, req.fallback_magnet.as_deref()).await;

    let mut handed_off = false;
    let mut webui_err: Option<String> = None;

    match ensure_qbit_running(st).await {
        Ok(base_url) => {
            // Best-effort ensure `kyomi` tag exists on older qBittorrent WebAPI versions
            let _ = attach_qbit_headers(
                qbit_http().post(format!("{base_url}/api/v2/torrents/createTags")),
                &base_url,
            )
            .form(&[("tags", "kyomi")])
            .send()
            .await;

            let add_url = format!("{base_url}/api/v2/torrents/add");
            let send_res = match &resolved {
                ResolvedTorrentInput::TorrentBytes(bytes) => {
                    let (content_type, body) = build_qbit_add_multipart(bytes, &save_path_str);
                    attach_qbit_headers(qbit_http().post(&add_url), &base_url)
                        .header(reqwest::header::CONTENT_TYPE, content_type)
                        .body(body)
                        .send()
                        .await
                }
                ResolvedTorrentInput::MagnetOrUrl(u) => {
                    let form_params = [
                        ("urls", u.as_str()),
                        ("savepath", save_path_str.as_str()),
                        ("tags", "kyomi"),
                        ("autoTMM", "false"),
                        ("firstLastPiecePrio", "true"),
                    ];
                    attach_qbit_headers(qbit_http().post(&add_url), &base_url)
                        .form(&form_params)
                        .send()
                        .await
                }
            };

            match send_res {
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    // Note: qBittorrent returns HTTP 200 with body `"Fails."` when rejecting an add request
                    if status.is_success() && !body.trim().eq_ignore_ascii_case("fails.") {
                        handed_off = true;
                    } else {
                        webui_err = Some(format!("WebUI returned {status} ({})", body.trim()));
                    }
                }
                Err(e) => {
                    webui_err = Some(format!("WebUI request error: {}", e.without_url()));
                }
            }
        }
        Err(e) => {
            webui_err = Some(e.to_string());
        }
    }

    if !handed_off {
        crate::klog!(
            "[kyomi-qbit] WebUI handoff unavailable ({:?}), falling back to native qbittorrent CLI",
            webui_err
        );
        queue_via_qbit_cli(st, &resolved, &save_path_str).with_context(|| {
            format!(
                "Could not hand torrent to qBittorrent via WebUI ({}) or CLI",
                webui_err.unwrap_or_else(|| "unreachable".into())
            )
        })?;
    }

    let hash_key = req
        .info_hash
        .clone()
        .or_else(|| match &resolved {
            ResolvedTorrentInput::MagnetOrUrl(u) => crate::indexers::extract_btih_from_magnet(u),
            ResolvedTorrentInput::TorrentBytes(_) => None,
        })
        .or_else(|| req.fallback_magnet.as_deref().and_then(crate::indexers::extract_btih_from_magnet))
        .unwrap_or_else(|| format!("pending-{}", db::random_hex_token(8)))
        .to_ascii_lowercase();

    let (batch_mode, anchor_ep, ep_end, selected_eps_json) = {
        let conn = st.db_read();
        let default_anchor = next_unwatched_episode_for_media(&conn, req.anilist_id);
        let raw_mode = req
            .batch_mode
            .as_deref()
            .unwrap_or("all")
            .trim()
            .to_ascii_lowercase();
        if raw_mode == "range" {
            let mut set: BTreeSet<i64> = BTreeSet::new();
            if let Some(ref explicit) = req.selected_episodes {
                for &e in explicit {
                    if e >= 1 {
                        set.insert(e);
                    }
                }
            }
            if set.is_empty() {
                let s = req.ep_start.unwrap_or(default_anchor).max(1);
                let e = req.ep_end.unwrap_or(s).max(s);
                for ep in s..=e {
                    set.insert(ep);
                }
            }
            let first_sel = set.iter().next().copied().unwrap_or(default_anchor);
            let last_sel = set.iter().next_back().copied().unwrap_or(first_sel);
            let json_str = serde_json::to_string(&set.into_iter().collect::<Vec<_>>()).ok();
            ("range".to_string(), Some(first_sel), Some(last_sel), json_str)
        } else {
            let anchor = req.ep_start.unwrap_or(default_anchor).max(1);
            ("all".to_string(), Some(anchor), None, None)
        }
    };

    {
        let conn = st.db();
        let _ = conn.execute(
            "INSERT INTO qbit_downloads (info_hash, anilist_id, ep_key, title, save_path, added_at, batch_mode, ep_start, ep_end, selected_eps_json, priorities_applied)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)
             ON CONFLICT(info_hash) DO UPDATE SET
                anilist_id = excluded.anilist_id,
                ep_key = COALESCE(excluded.ep_key, qbit_downloads.ep_key),
                title = excluded.title,
                save_path = excluded.save_path,
                batch_mode = excluded.batch_mode,
                ep_start = excluded.ep_start,
                ep_end = excluded.ep_end,
                selected_eps_json = excluded.selected_eps_json,
                priorities_applied = 0",
            params![
                hash_key,
                req.anilist_id,
                req.ep_key,
                req.title,
                save_path_str,
                now(),
                batch_mode,
                anchor_ep,
                ep_end,
                selected_eps_json
            ],
        );
    }

    // Apply initial smart file priorities immediately (within ~200-600ms for `.torrent` files; magnets apply automatically once metadata resolves)
    if handed_off {
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(160)).await;
            if let Ok((_, applied_any, _)) = reconcile_and_list_downloads(st, false).await {
                if applied_any {
                    break;
                }
            }
        }
    }

    Ok(save_path_str)
}
