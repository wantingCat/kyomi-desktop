//! qBittorrent companion manager (`qbit.rs`):
//! - Detects local `qbittorrent.exe` and launches it minimized/headless without stealing focus
//! - 1-click localhost WebUI configuration (`qBittorrent.ini` non-destructive patcher)
//! - Adds magnets / `.torrent` URLs directly into `<LibraryRoot>/<Sanitized Show Title>/` tagged `kyomi`
//! - Polls `/api/v2/torrents/info?tag=kyomi` every 2s ONLY while downloads are incomplete
//! - Respects qBittorrent's own seeding ratio/time settings (never pauses or deletes completed torrents!)

use crate::db::{self, now};
use crate::service::AppState;
use anyhow::{anyhow, bail, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

mod configuration;
pub use configuration::*;
mod session;
pub use session::*;
mod downloads;
pub use downloads::*;
mod selection;
pub use selection::*;
mod removal;
pub use removal::*;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QbitStatus {
    pub installed: bool,
    pub exe_path: Option<String>,
    pub reachable: bool,
    pub version: Option<String>,
    pub webui_url: String,
    pub auth_required: bool,
    pub ini_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QbitEpisodeProgress {
    pub anilist_id: i64,
    pub season: i64,
    pub episode: i64,
    pub progress: f64,
    pub size: i64,
    pub priority: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QbitDownloadLive {
    pub info_hash: String,
    pub anilist_id: i64,
    pub related_anilist_ids: Vec<i64>,
    pub ep_key: Option<String>,
    pub name: String,
    pub state: String,
    pub progress: f64,
    pub dlspeed: i64,
    pub upspeed: i64,
    pub eta: i64,
    pub size: i64,
    pub num_seeds: i64,
    pub num_leechs: i64,
    pub save_path: String,
    pub completed: bool,
    pub is_batch: bool,
    pub batch_mode: String,
    pub ep_start: Option<i64>,
    pub ep_end: Option<i64>,
    pub total_episodes_in_torrent: usize,
    pub selected_episodes_count: usize,
    pub completed_episodes_count: usize,
    pub paused_episodes: Vec<i64>,
    pub active_episodes: Vec<i64>,
    pub next_priority_episode: Option<i64>,
    pub next_priority_season: Option<i64>,
    pub episode_progress: Vec<QbitEpisodeProgress>,
}

#[derive(Debug, Deserialize)]
struct RawQbitTorrentInfo {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    progress: f64,
    #[serde(default)]
    dlspeed: i64,
    #[serde(default)]
    upspeed: i64,
    #[serde(default)]
    eta: i64,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    num_seeds: i64,
    #[serde(default)]
    num_leechs: i64,
    #[serde(default)]
    save_path: String,
    #[serde(default)]
    f_l_piece_prio: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawQbitTorrentFile {
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub progress: f64,
    #[serde(default)]
    pub priority: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorrentFileRole {
    Episode { season: i64, episode: i64 },
    Movie { number: i64 },
    Extra,
}

#[derive(Debug, Clone)]
pub struct ClassifiedTorrentFile {
    pub index: usize,
    pub rel_name: String,
    pub role: TorrentFileRole,
    pub is_video: bool,
    pub size: i64,
    pub progress: f64,
    pub priority: i32,
}

static QBIT_SID_COOKIE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn qbit_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Sanitize an anime series title into a safe, portable Windows/POSIX directory name.
pub fn sanitize_save_folder_name(raw_title: &str) -> String {
    let mut cleaned = String::with_capacity(raw_title.len());
    for ch in raw_title.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let collapsed = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();

    let base = if collapsed.is_empty() {
        "Anime".to_string()
    } else {
        collapsed
    };

    let upper = base.to_ascii_uppercase();
    let stem_upper = upper.split('.').next().unwrap_or(&upper);
    let is_win_reserved = matches!(
        stem_upper,
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if is_win_reserved {
        format!("{base}_")
    } else {
        base
    }
}

pub fn build_series_save_path(library_root: &Path, series_title: &str) -> PathBuf {
    library_root.join(sanitize_save_folder_name(series_title))
}

#[derive(Debug, Clone)]
struct TrackedDbRow {
    info_hash: String,
    anilist_id: i64,
    ep_key: Option<String>,
    save_path: String,
    batch_mode: String,
    ep_start: Option<i64>,
    ep_end: Option<i64>,
    selected_eps: Option<BTreeSet<i64>>,
    priorities_applied: bool,
}

fn parse_selected_eps_json(raw: Option<&str>, ep_start: Option<i64>, ep_end: Option<i64>) -> Option<BTreeSet<i64>> {
    if let Some(s) = raw.filter(|s| !s.trim().is_empty()) {
        if let Ok(vec) = serde_json::from_str::<Vec<i64>>(s) {
            let set: BTreeSet<i64> = vec.into_iter().filter(|&e| e >= 1).collect();
            if !set.is_empty() {
                return Some(set);
            }
        }
    }
    if let (Some(s), Some(e)) = (ep_start, ep_end) {
        if s >= 1 && e >= s {
            return Some((s..=e).collect());
        }
    }
    None
}

static NOTIFIED_COMPLETED_FILES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn notified_completed_files() -> &'static Mutex<HashSet<String>> {
    NOTIFIED_COMPLETED_FILES.get_or_init(|| Mutex::new(HashSet::new()))
}

async fn qbit_get_with_relogin(
    base_url: &str,
    url: &str,
    username: &str,
    password: &str,
    timeout_ms: u64,
) -> Option<reqwest::Response> {
    let mut resp = attach_qbit_headers(qbit_http().get(url), base_url)
        .timeout(Duration::from_millis(timeout_ms))
        .send()
        .await
        .ok()?;
    if matches!(
        resp.status(),
        reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::UNAUTHORIZED
    ) && (!username.is_empty() || !password.is_empty())
    {
        if login_if_needed(base_url, username, password).await.is_ok() {
            resp = attach_qbit_headers(qbit_http().get(url), base_url)
                .timeout(Duration::from_millis(timeout_ms))
                .send()
                .await
                .ok()?;
        }
    }
    if resp.status().is_success() {
        Some(resp)
    } else {
        None
    }
}

async fn fetch_qbit_torrent_files(
    base_url: &str,
    hash: &str,
    username: &str,
    password: &str,
) -> Option<Vec<RawQbitTorrentFile>> {
    let url = format!("{base_url}/api/v2/torrents/files?hash={hash}");
    let resp = qbit_get_with_relogin(base_url, &url, username, password, 4000).await?;
    resp.json::<Vec<RawQbitTorrentFile>>().await.ok()
}

async fn apply_qbit_file_priority_diff(
    base_url: &str,
    hash: &str,
    username: &str,
    password: &str,
    files: &[ClassifiedTorrentFile],
    desired: &HashMap<usize, i32>,
) -> bool {
    let mut by_prio: BTreeMap<i32, Vec<String>> = BTreeMap::new();
    for f in files {
        if let Some(&target_p) = desired.get(&f.index) {
            if f.priority != target_p {
                by_prio.entry(target_p).or_default().push(f.index.to_string());
            }
        }
    }
    if by_prio.is_empty() {
        return false;
    }

    let prio_url = format!("{base_url}/api/v2/torrents/filePrio");
    let mut all_ok = true;
    for (prio, ids) in by_prio {
        let id_str = ids.join("|");
        let prio_str = prio.to_string();
        let mut res = attach_qbit_headers(qbit_http().post(&prio_url), base_url)
            .form(&[
                ("hash", hash),
                ("id", id_str.as_str()),
                ("priority", prio_str.as_str()),
            ])
            .timeout(Duration::from_millis(3000))
            .send()
            .await;
        if let Ok(ref r) = res {
            if matches!(
                r.status(),
                reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::UNAUTHORIZED
            ) && (!username.is_empty() || !password.is_empty())
            {
                if login_if_needed(base_url, username, password).await.is_ok() {
                    res = attach_qbit_headers(qbit_http().post(&prio_url), base_url)
                        .form(&[
                            ("hash", hash),
                            ("id", id_str.as_str()),
                            ("priority", prio_str.as_str()),
                        ])
                        .timeout(Duration::from_millis(3000))
                        .send()
                        .await;
                }
            }
        }
        if !matches!(res, Ok(r) if r.status().is_success()) {
            all_ok = false;
        }
    }
    all_ok
}

pub async fn list_kyomi_downloads(st: &AppState) -> Result<Vec<QbitDownloadLive>> {
    let (list, _, _) = reconcile_and_list_downloads(st, false).await?;
    Ok(list)
}

async fn reconcile_and_list_downloads(
    st: &AppState,
    collect_completed_videos: bool,
) -> Result<(Vec<QbitDownloadLive>, bool, Vec<PathBuf>)> {
    let (base_url, username, password, smart_enabled, db_rows, media_meta) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, _) = qbit_credentials(&conn);
        let smart = db::get_setting(&conn, "pref.smart_download_priority")
            .ok()
            .flatten()
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let mut stmt = conn.prepare(
            "SELECT info_hash, anilist_id, ep_key, save_path, batch_mode, ep_start, ep_end, selected_eps_json, priorities_applied
             FROM qbit_downloads ORDER BY added_at DESC",
        )?;
        let rows: Vec<TrackedDbRow> = stmt
            .query_map([], |r| {
                let bm: String = r.get::<_, Option<String>>(4)?.unwrap_or_else(|| "all".into());
                let ep_s: Option<i64> = r.get(5)?;
                let ep_e: Option<i64> = r.get(6)?;
                let sel_raw: Option<String> = r.get(7)?;
                let sel = if bm.eq_ignore_ascii_case("range") {
                    parse_selected_eps_json(sel_raw.as_deref(), ep_s, ep_e)
                } else {
                    None
                };
                Ok(TrackedDbRow {
                    info_hash: r.get(0)?,
                    anilist_id: r.get(1)?,
                    ep_key: r.get(2)?,
                    save_path: r.get(3)?,
                    batch_mode: bm,
                    ep_start: ep_s,
                    ep_end: ep_e,
                    selected_eps: sel,
                    priorities_applied: r.get::<_, i64>(8).unwrap_or(0) != 0,
                })
            })?
            .flatten()
            .collect();

        let mut meta_map: HashMap<i64, (i64, Option<i64>, Vec<i64>)> = HashMap::new();
        for row in &rows {
            if row.anilist_id > 0 && !meta_map.contains_key(&row.anilist_id) {
                let pre = compute_prequel_offset_for_media(&conn, row.anilist_id);
                let tot: Option<i64> = conn
                    .query_row(
                        "SELECT episodes FROM media WHERE anilist_id = ?1",
                        [row.anilist_id],
                        |r| r.get(0),
                    )
                    .ok()
                    .flatten();
                let chain = cached_season_chain_from_db(&conn, row.anilist_id);
                meta_map.insert(row.anilist_id, (pre, tot, chain));
            }
        }
        (base, u, p, smart, rows, meta_map)
    };

    let mut by_hash: HashMap<String, TrackedDbRow> = HashMap::new();
    let mut by_save_path: HashMap<String, TrackedDbRow> = HashMap::new();
    for r in db_rows {
        let norm_sp = r
            .save_path
            .trim_end_matches(['/', '\\'])
            .replace('\\', "/")
            .to_ascii_lowercase();
        by_save_path.entry(norm_sp).or_insert_with(|| r.clone());
        by_hash.insert(r.info_hash.to_ascii_lowercase(), r);
    }

    let info_url = format!("{base_url}/api/v2/torrents/info");
    let Some(resp) = qbit_get_with_relogin(&base_url, &info_url, &username, &password, 4000).await
    else {
        return Ok((Vec::new(), false, Vec::new()));
    };
    let raw_list: Vec<RawQbitTorrentInfo> = resp.json().await.unwrap_or_default();

    let mut out = Vec::new();
    let mut incomplete_paths: HashSet<String> = HashSet::new();
    let mut newly_completed_videos: Vec<PathBuf> = Vec::new();
    let mut applied_any_priorities = false;

    for item in raw_list {
        let h_low = item.hash.to_ascii_lowercase();
        let norm_sp = item
            .save_path
            .trim_end_matches(['/', '\\'])
            .replace('\\', "/")
            .to_ascii_lowercase();
        let has_kyomi_tag = item
            .tags
            .split(',')
            .any(|t| t.trim().eq_ignore_ascii_case("kyomi"));

        let tracked_opt = if let Some(t) = by_hash.get(&h_low).cloned() {
            Some(t)
        } else if let Some(t) = by_save_path.get(&norm_sp).cloned() {
            if t.info_hash.starts_with("pending-") && h_low.len() >= 32 {
                let conn = st.db();
                let _ = conn.execute(
                    "UPDATE OR IGNORE qbit_downloads SET info_hash = ?1 WHERE info_hash = ?2",
                    params![h_low, t.info_hash],
                );
                let _ = conn.execute(
                    "DELETE FROM qbit_downloads WHERE info_hash = ?1 AND EXISTS(SELECT 1 FROM qbit_downloads WHERE info_hash = ?2)",
                    params![t.info_hash, h_low],
                );
            }
            Some(TrackedDbRow {
                info_hash: h_low.clone(),
                ..t
            })
        } else if has_kyomi_tag {
            Some(TrackedDbRow {
                info_hash: h_low.clone(),
                anilist_id: 0,
                ep_key: None,
                save_path: item.save_path.clone(),
                batch_mode: "all".into(),
                ep_start: Some(1),
                ep_end: None,
                selected_eps: None,
                priorities_applied: false,
            })
        } else {
            None
        };

        let Some(tracked) = tracked_opt else {
            continue;
        };

        let mut completed = item.progress >= 0.999
            || matches!(
                item.state.as_str(),
                "uploading" | "stalledUP" | "queuedUP" | "pausedUP" | "stoppedUP" | "forcedUP" | "checkingUP"
            );

        let is_range_mode = tracked.batch_mode.eq_ignore_ascii_case("range");
        let should_inspect_files = !completed || is_range_mode || !tracked.priorities_applied;

        let mut is_batch = tracked.ep_key.is_none();
        let mut total_eps = 0usize;
        let mut selected_eps_count = 0usize;
        let mut completed_eps_count = 0usize;
        let mut paused_episodes: Vec<i64> = Vec::new();
        let mut active_episodes: Vec<i64> = Vec::new();
        let mut next_priority_episode: Option<i64> = None;
        let mut next_priority_season: Option<i64> = None;
        let mut episode_progress: Vec<QbitEpisodeProgress> = Vec::new();
        let mut related_ids_set: BTreeSet<i64> = BTreeSet::new();
        if tracked.anilist_id > 0 {
            related_ids_set.insert(tracked.anilist_id);
        }
        let mut effective_progress = item.progress.clamp(0.0, 1.0);

        if should_inspect_files && !h_low.is_empty() {
            if let Some(raw_files) =
                fetch_qbit_torrent_files(&base_url, &h_low, &username, &password).await
            {
                if !raw_files.is_empty() {
                    let (prequel_off, series_tot, season_chain) = media_meta
                        .get(&tracked.anilist_id)
                        .cloned()
                        .unwrap_or_else(|| (0, None, Vec::new()));
                    let mut classified =
                        classify_torrent_files(&raw_files, prequel_off, series_tot);

                    let mut distinct_keys: BTreeSet<(i64, i64)> = BTreeSet::new();
                    let mut max_season_seen = 1i64;
                    for f in &classified {
                        if let TorrentFileRole::Episode { season, episode } = f.role {
                            distinct_keys.insert((season, episode));
                            if season > max_season_seen {
                                max_season_seen = season;
                            }
                        }
                    }
                    if distinct_keys.len() > 1 {
                        is_batch = true;
                    }
                    if max_season_seen > 1 && season_chain.len() < max_season_seen as usize {
                        spawn_franchise_chain_warmup_once(st, tracked.anilist_id);
                    }
                    for s in 1..=max_season_seen {
                        if let Some(&sid) = season_chain.get((s - 1) as usize) {
                            if sid > 0 {
                                related_ids_set.insert(sid);
                            }
                        }
                    }

                    if (is_batch || is_range_mode) && (smart_enabled || is_range_mode) {
                        let anchor = tracked.ep_start.unwrap_or(1).max(1);
                        let (desired, max_key) = compute_smart_file_priorities(
                            &classified,
                            smart_enabled,
                            &tracked.batch_mode,
                            anchor,
                            tracked.selected_eps.as_ref(),
                        );
                        if let Some((ms, me)) = max_key {
                            next_priority_season = Some(ms);
                            next_priority_episode = Some(me);
                        }

                        if smart_enabled && !item.f_l_piece_prio && !completed {
                            let fl_url = format!("{base_url}/api/v2/torrents/toggleFirstLastPiecePrio");
                            let _ = attach_qbit_headers(qbit_http().post(&fl_url), &base_url)
                                .form(&[("hashes", h_low.as_str())])
                                .timeout(Duration::from_millis(1500))
                                .send()
                                .await;
                        }

                        if apply_qbit_file_priority_diff(
                            &base_url,
                            &h_low,
                            &username,
                            &password,
                            &classified,
                            &desired,
                        )
                        .await
                        {
                            for cf in &mut classified {
                                if let Some(&p) = desired.get(&cf.index) {
                                    cf.priority = p;
                                }
                            }
                            applied_any_priorities = true;
                        }

                        if !tracked.priorities_applied {
                            let conn = st.db();
                            let _ = conn.execute(
                                "UPDATE qbit_downloads SET priorities_applied = 1 WHERE lower(info_hash) = ?1",
                                [&h_low],
                            );
                            applied_any_priorities = true;
                        }
                    }

                    let save_base = Path::new(&item.save_path);
                    // `(season, ep)` -> `(any_selected, all_done, weighted_done_bytes, total_bytes, max_prio)`
                    let mut ep_states: BTreeMap<(i64, i64), (bool, bool, f64, i64, i32)> =
                        BTreeMap::new();
                    let mut sel_done_bytes: f64 = 0.0;
                    let mut sel_total_bytes: f64 = 0.0;

                    for cf in &classified {
                        if cf.priority > 0 && cf.size > 0 {
                            let sz = cf.size as f64;
                            sel_total_bytes += sz;
                            sel_done_bytes += sz * cf.progress.clamp(0.0, 1.0);
                        }

                        let clean_rel = cf.rel_name.strip_suffix(".!qB").unwrap_or(&cf.rel_name);
                        let disk_path = save_base.join(clean_rel);
                        let disk_key = crate::service::normalize_disk_path_key(&disk_path);

                        if cf.progress < 0.9999 {
                            incomplete_paths.insert(disk_key);
                        } else if collect_completed_videos
                            && cf.is_video
                            && cf.priority > 0
                            && matches!(
                                cf.role,
                                TorrentFileRole::Episode { .. } | TorrentFileRole::Movie { .. }
                            )
                        {
                            let qb_part = PathBuf::from(format!("{}.!qB", disk_path.display()));
                            if disk_path.is_file() && !qb_part.exists() {
                                let is_new = {
                                    let mut guard = notified_completed_files()
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    guard.insert(disk_key)
                                };
                                if is_new {
                                    newly_completed_videos.push(disk_path);
                                }
                            }
                        }

                        if let TorrentFileRole::Episode { season, episode } = cf.role {
                            if cf.is_video {
                                let sel = cf.priority > 0;
                                let done = cf.progress >= 0.9999;
                                let sz = cf.size.max(0);
                                let done_b = (sz as f64) * cf.progress.clamp(0.0, 1.0);
                                ep_states
                                    .entry((season, episode))
                                    .and_modify(|(any_s, all_d, acc_done, acc_sz, max_p)| {
                                        *any_s |= sel;
                                        *all_d &= done;
                                        *acc_done += done_b;
                                        *acc_sz += sz;
                                        if cf.priority > *max_p {
                                            *max_p = cf.priority;
                                        }
                                    })
                                    .or_insert((sel, done, done_b, sz, cf.priority));
                            }
                        }
                    }

                    if sel_total_bytes > 0.0 {
                        effective_progress = (sel_done_bytes / sel_total_bytes).clamp(0.0, 1.0);
                        if effective_progress >= 0.9995 {
                            completed = true;
                            effective_progress = 1.0;
                        }
                    }

                    let primary_season = ep_states.keys().next().map(|(s, _)| *s).unwrap_or(1);
                    total_eps = ep_states.len();
                    for ((season, ep), (sel, done, done_b, tot_sz, max_p)) in ep_states {
                        let ep_prog = if done {
                            1.0
                        } else if tot_sz > 0 {
                            (done_b / (tot_sz as f64)).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let resolved_aid = season_chain
                            .get((season - 1) as usize)
                            .copied()
                            .unwrap_or(if season == primary_season {
                                tracked.anilist_id
                            } else {
                                0
                            });
                        episode_progress.push(QbitEpisodeProgress {
                            anilist_id: resolved_aid,
                            season,
                            episode: ep,
                            progress: ep_prog,
                            size: tot_sz,
                            priority: max_p,
                        });

                        if done {
                            completed_eps_count += 1;
                            if sel {
                                selected_eps_count += 1;
                            }
                        } else if sel {
                            selected_eps_count += 1;
                            if season == primary_season || max_season_seen == 1 {
                                active_episodes.push(ep);
                            }
                        } else if season == primary_season || max_season_seen == 1 {
                            paused_episodes.push(ep);
                        }
                    }
                }
            }
        }

        out.push(QbitDownloadLive {
            info_hash: h_low,
            anilist_id: tracked.anilist_id,
            related_anilist_ids: related_ids_set.into_iter().collect(),
            ep_key: tracked.ep_key,
            name: item.name,
            state: item.state,
            progress: effective_progress,
            dlspeed: item.dlspeed,
            upspeed: item.upspeed,
            eta: item.eta,
            size: item.size,
            num_seeds: item.num_seeds,
            num_leechs: item.num_leechs,
            save_path: item.save_path,
            completed,
            is_batch,
            batch_mode: tracked.batch_mode,
            ep_start: tracked.ep_start,
            ep_end: tracked.ep_end,
            total_episodes_in_torrent: total_eps,
            selected_episodes_count: selected_eps_count,
            completed_episodes_count: completed_eps_count,
            paused_episodes,
            active_episodes,
            next_priority_episode,
            next_priority_season,
            episode_progress,
        });
    }

    st.set_incomplete_qbit_paths(incomplete_paths);

    Ok((out, applied_any_priorities, newly_completed_videos))
}

/// Unpause / expand episodes on an existing tracked batch torrent in qBittorrent (or bump an active episode to Maximal priority!)
/// without re-searching indexers.
pub async fn expand_or_unpause_batch(st: &AppState, req: ExpandBatchReq) -> Result<ExpandBatchReport> {
    let base_url = ensure_qbit_running(st).await?;
    let current_list = list_kyomi_downloads(st).await?;

    let target_dl = if let Some(ref h) = req.info_hash.as_ref().filter(|s| !s.trim().is_empty()) {
        let h_low = h.trim().to_ascii_lowercase();
        current_list.iter().find(|d| d.info_hash == h_low)
    } else {
        current_list.iter().find(|d| {
            (d.anilist_id == req.anilist_id || d.related_anilist_ids.contains(&req.anilist_id))
                && (!d.paused_episodes.is_empty() || d.is_batch)
        })
    }
    .ok_or_else(|| anyhow!("No active or partial batch torrent found in qBittorrent for this anime."))?;

    let hash = target_dl.info_hash.clone();
    let mode_low = req.mode.trim().to_ascii_lowercase();

    let (existing_bm, existing_s, existing_e, existing_sel_raw): (String, Option<i64>, Option<i64>, Option<String>) = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT batch_mode, ep_start, ep_end, selected_eps_json FROM qbit_downloads WHERE lower(info_hash) = ?1",
            [&hash],
            |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_else(|| "all".into()), r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap_or_else(|_| (target_dl.batch_mode.clone(), target_dl.ep_start, target_dl.ep_end, None))
    };

    let mut sel_set: BTreeSet<i64> = parse_selected_eps_json(existing_sel_raw.as_deref(), existing_s, existing_e)
        .unwrap_or_else(|| target_dl.active_episodes.iter().copied().collect());

    let mut unpaused: Vec<i64> = Vec::new();
    let next_batch_mode: String;
    let next_anchor: i64;
    let next_end: Option<i64>;
    let next_sel_json: Option<String>;

    match mode_low.as_str() {
        "all_remaining" | "all" => {
            unpaused = target_dl.paused_episodes.clone();
            next_anchor = unpaused
                .first()
                .copied()
                .or_else(|| target_dl.active_episodes.first().copied())
                .unwrap_or(1);
            next_batch_mode = "all".to_string();
            next_end = None;
            next_sel_json = None;
        }
        "next_n" => {
            let count = req.count.unwrap_or(10).max(1);
            let to_add: Vec<i64> = target_dl.paused_episodes.iter().take(count).copied().collect();
            if to_add.is_empty() {
                bail!("All episodes in this batch torrent are already queued or completed.");
            }
            for &ep in &to_add {
                sel_set.insert(ep);
            }
            unpaused = to_add;
            next_anchor = unpaused[0];
            next_end = sel_set.iter().next_back().copied();
            next_batch_mode = if sel_set.len() >= target_dl.total_episodes_in_torrent && target_dl.total_episodes_in_torrent > 0 {
                "all".to_string()
            } else {
                "range".to_string()
            };
            next_sel_json = if next_batch_mode == "range" {
                serde_json::to_string(&sel_set.into_iter().collect::<Vec<_>>()).ok()
            } else {
                None
            };
        }
        "episodes" => {
            let requested: Vec<i64> = req
                .episodes
                .unwrap_or_default()
                .into_iter()
                .filter(|&e| e >= 1)
                .collect();
            if requested.is_empty() {
                bail!("No episode number specified.");
            }
            next_anchor = requested[0];
            if existing_bm.eq_ignore_ascii_case("range") {
                for &ep in &requested {
                    if target_dl.paused_episodes.contains(&ep) {
                        unpaused.push(ep);
                    }
                    sel_set.insert(ep);
                }
                next_batch_mode = "range".to_string();
                next_end = sel_set.iter().next_back().copied();
                next_sel_json = serde_json::to_string(&sel_set.into_iter().collect::<Vec<_>>()).ok();
            } else {
                next_batch_mode = "all".to_string();
                next_end = None;
                next_sel_json = None;
            }
        }
        other => bail!("Unsupported batch expand mode '{other}'"),
    }

    {
        let conn = st.db();
        conn.execute(
            "UPDATE qbit_downloads
             SET batch_mode = ?2, ep_start = ?3, ep_end = ?4, selected_eps_json = ?5, priorities_applied = 0
             WHERE lower(info_hash) = ?1",
            params![hash, next_batch_mode, next_anchor, next_end, next_sel_json],
        )?;
    }
    crate::backup::mark_dirty();

    // Ensure torrent is started/resumed in qBittorrent in case user had stopped it after partial completion
    for resume_ep in ["/api/v2/torrents/start", "/api/v2/torrents/resume"] {
        let _ = attach_qbit_headers(qbit_http().post(format!("{base_url}{resume_ep}")), &base_url)
            .form(&[("hashes", hash.as_str())])
            .timeout(Duration::from_millis(1000))
            .send()
            .await;
    }

    let (updated_list, _, _) = reconcile_and_list_downloads(st, false).await?;
    let prio_ep = updated_list
        .iter()
        .find(|d| d.info_hash == hash)
        .and_then(|d| d.next_priority_episode)
        .or(Some(next_anchor));

    Ok(ExpandBatchReport {
        info_hash: hash,
        unpaused_episodes: unpaused,
        prioritized_episode: prio_ep,
        batch_mode: next_batch_mode,
    })
}

/// Background poller: polls qBittorrent every 2s ONLY when there are tracked `qbit_downloads`,
/// backing off to 6s idle checks when all downloads have completed!
/// Never pauses or removes completed torrents — qBittorrent's seeding rules stay in full control.
pub fn start_progress_poller(app: AppHandle, st: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut had_active = false;
        loop {
            let tracked_count: i64 = {
                let conn = st.db_read();
                conn.query_row("SELECT COUNT(*) FROM qbit_downloads", [], |r| r.get(0))
                    .unwrap_or(0)
            };

            if tracked_count == 0 {
                st.set_incomplete_qbit_paths(HashSet::new());
                tokio::time::sleep(Duration::from_secs(6)).await;
                continue;
            }

            let (list, _, newly_completed_videos) =
                reconcile_and_list_downloads(&st, true).await.unwrap_or_default();

            if !newly_completed_videos.is_empty() {
                crate::watcher::ingest_completed_paths(&app, &st, newly_completed_videos).await;
            }

            let any_incomplete = list.iter().any(|d| !d.completed);

            if any_incomplete || had_active {
                let _ = app.emit("qbit-progress", &list);
            }
            had_active = any_incomplete;

            let sleep_dur = if any_incomplete {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(6)
            };
            tokio::time::sleep(sleep_dur).await;
        }
    });
}
