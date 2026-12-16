use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedTorrent {
    pub info_hash: String,
    pub name: String,
    pub state: String,
    pub is_complete: bool,
    pub partial_batch: bool,
    pub matched_file_count: usize,
    pub total_file_count: usize,
}

struct MatchedTorrentDetail {
    info: AffectedTorrent,
    matched_indices: Vec<usize>,
    remaining_eps: Vec<i64>,
}

fn is_torrent_complete_state(progress: f64, state: &str) -> bool {
    progress >= 0.999
        || matches!(
            state,
            "uploading"
                | "stalledUP"
                | "queuedUP"
                | "pausedUP"
                | "stoppedUP"
                | "forcedUP"
                | "checkingUP"
        )
}

fn is_torrent_actively_transferring(progress: f64, state: &str) -> bool {
    !is_torrent_complete_state(progress, state)
        || matches!(
            state,
            "downloading"
                | "metaDL"
                | "forcedDL"
                | "queuedDL"
                | "stalledDL"
                | "checkingDL"
                | "allocating"
                | "uploading"
                | "forcedUP"
        )
}

fn save_path_contains_any_target(save_path: &str, target_keys: &HashSet<String>) -> bool {
    let norm_sp = crate::service::normalize_disk_path_key(Path::new(save_path));
    if norm_sp.is_empty() {
        return false;
    }
    let prefix = format!("{norm_sp}/");
    target_keys
        .iter()
        .any(|k| k == &norm_sp || k.starts_with(&prefix))
}

async fn inspect_torrents_for_paths(
    st: &AppState,
    paths: &[PathBuf],
    timeout_ms: u64,
) -> Option<(String, String, String, Vec<MatchedTorrentDetail>)> {
    if paths.is_empty() {
        return Some((String::new(), String::new(), String::new(), Vec::new()));
    }
    let target_keys: HashSet<String> = paths
        .iter()
        .map(|p| crate::service::normalize_disk_path_key(p))
        .collect();

    let (base_url, username, password) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, _) = qbit_credentials(&conn);
        (base, u, p)
    };

    let info_url = format!("{base_url}/api/v2/torrents/info");
    let resp = qbit_get_with_relogin(&base_url, &info_url, &username, &password, timeout_ms).await?;
    let raw_list: Vec<RawQbitTorrentInfo> = resp.json().await.unwrap_or_default();

    let mut matched = Vec::new();
    for item in raw_list {
        if !save_path_contains_any_target(&item.save_path, &target_keys) {
            continue;
        }
        let h_low = item.hash.to_ascii_lowercase();
        let Some(raw_files) =
            fetch_qbit_torrent_files(&base_url, &h_low, &username, &password).await
        else {
            continue;
        };
        let classified = classify_torrent_files(&raw_files, 0, None);
        let save_base = Path::new(&item.save_path);

        let mut matched_indices: Vec<usize> = Vec::new();
        let mut active_video_total = 0usize;
        let mut active_video_matched = 0usize;
        let mut remaining_eps_set: BTreeSet<i64> = BTreeSet::new();

        for cf in &classified {
            let clean_rel = cf.rel_name.strip_suffix(".!qB").unwrap_or(&cf.rel_name);
            let disk_path = save_base.join(clean_rel);
            let disk_key = crate::service::normalize_disk_path_key(&disk_path);
            let is_match = target_keys.contains(&disk_key);

            if cf.is_video && (cf.priority > 0 || cf.progress > 0.0) {
                active_video_total += 1;
                if is_match {
                    active_video_matched += 1;
                } else if let TorrentFileRole::Episode { episode, .. } = cf.role {
                    remaining_eps_set.insert(episode);
                }
            }
            if is_match {
                matched_indices.push(cf.index);
            }
        }

        if matched_indices.is_empty() {
            continue;
        }

        let is_complete = is_torrent_complete_state(item.progress, &item.state);
        let partial_batch = active_video_total > active_video_matched;

        matched.push(MatchedTorrentDetail {
            info: AffectedTorrent {
                info_hash: h_low,
                name: item.name,
                state: item.state,
                is_complete,
                partial_batch,
                matched_file_count: matched_indices.len(),
                total_file_count: classified.len(),
            },
            matched_indices,
            remaining_eps: remaining_eps_set.into_iter().collect(),
        });
    }

    Some((base_url, username, password, matched))
}

/// Inspect live qBittorrent torrents (non-blocking 1.5s timeout) to warn before manual deletion.
pub async fn find_torrents_for_paths(st: &AppState, paths: &[PathBuf]) -> Vec<AffectedTorrent> {
    inspect_torrents_for_paths(st, paths, 1500)
        .await
        .map(|(_, _, _, list)| list.into_iter().map(|m| m.info).collect())
        .unwrap_or_default()
}

/// Used by background auto-delete to safely skip any file belonging to an active or incomplete qBittorrent download.
pub async fn is_active_or_incomplete_torrent_path(st: &AppState, path: &Path) -> bool {
    if st.is_incomplete_qbit_path(path) {
        return true;
    }
    let qb_part = PathBuf::from(format!("{}.!qB", path.display()));
    if qb_part.exists() {
        return true;
    }
    if let Some((_, _, _, matched)) =
        inspect_torrents_for_paths(st, &[path.to_path_buf()], 1500).await
    {
        return matched
            .iter()
            .any(|m| is_torrent_actively_transferring(if m.info.is_complete { 1.0 } else { 0.0 }, &m.info.state));
    }
    false
}

/// Stop/update matching qBittorrent torrents before Kyomi deletes files from disk:
/// - For partial batches: sets deleted file indices to priority `0` (Do Not Download) and updates `qbit_downloads`
///   so Kyomi's smart-priority poller will not re-enable them.
/// - For torrents where all remaining active videos are being deleted: removes the torrent entry (`deleteFiles=false`)
///   so Kyomi handles file removal cleanly via Recycle Bin or Permanent mode without qBittorrent showing missing files.
pub async fn handle_torrents_before_delete(st: &AppState, paths: &[PathBuf]) -> Result<usize> {
    let Some((base_url, username, password, matched)) =
        inspect_torrents_for_paths(st, paths, 2500).await
    else {
        return Ok(0);
    };

    let mut handled = 0usize;
    for m in matched {
        let hash = m.info.info_hash.as_str();
        if m.info.partial_batch {
            let id_str = m
                .matched_indices
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join("|");
            if id_str.is_empty() {
                continue;
            }
            let prio_url = format!("{base_url}/api/v2/torrents/filePrio");
            let mut res = attach_qbit_headers(qbit_http().post(&prio_url), &base_url)
                .form(&[("hash", hash), ("id", id_str.as_str()), ("priority", "0")])
                .timeout(Duration::from_millis(3000))
                .send()
                .await;
            if matches!(&res, Ok(r) if r.status() == reqwest::StatusCode::FORBIDDEN)
                && !username.is_empty()
            {
                if login_if_needed(&base_url, &username, &password).await.is_ok() {
                    res = attach_qbit_headers(qbit_http().post(&prio_url), &base_url)
                        .form(&[("hash", hash), ("id", id_str.as_str()), ("priority", "0")])
                        .timeout(Duration::from_millis(3000))
                        .send()
                        .await;
                }
            }
            if matches!(res, Ok(r) if r.status().is_success()) {
                handled += 1;
                // Update tracked range in `qbit_downloads` so smart priority won't re-enable deleted episodes!
                let sel_json = serde_json::to_string(&m.remaining_eps).unwrap_or_else(|_| "[]".into());
                let ep_s = m.remaining_eps.first().copied();
                let ep_e = m.remaining_eps.last().copied();
                let conn = st.db();
                let _ = conn.execute(
                    "UPDATE qbit_downloads
                     SET batch_mode = 'range', ep_start = ?2, ep_end = ?3, selected_eps_json = ?4, priorities_applied = 1
                     WHERE lower(info_hash) = ?1",
                    params![hash, ep_s, ep_e, sel_json],
                );
            }
        } else {
            let del_url = format!("{base_url}/api/v2/torrents/delete");
            let mut res = attach_qbit_headers(qbit_http().post(&del_url), &base_url)
                .form(&[("hashes", hash), ("deleteFiles", "false")])
                .timeout(Duration::from_millis(3000))
                .send()
                .await;
            if matches!(&res, Ok(r) if r.status() == reqwest::StatusCode::FORBIDDEN)
                && !username.is_empty()
            {
                if login_if_needed(&base_url, &username, &password).await.is_ok() {
                    res = attach_qbit_headers(qbit_http().post(&del_url), &base_url)
                        .form(&[("hashes", hash), ("deleteFiles", "false")])
                        .timeout(Duration::from_millis(3000))
                        .send()
                        .await;
                }
            }
            if matches!(res, Ok(r) if r.status().is_success()) {
                handled += 1;
                let conn = st.db();
                let _ = conn.execute(
                    "DELETE FROM qbit_downloads WHERE lower(info_hash) = ?1",
                    [hash],
                );
            }
        }
    }

    Ok(handled)
}
