use super::*;

/// Determine the user's next unwatched episode (`1`-based) for `anilist_id` from local `watch_state` + `anilist_entries`.
pub fn next_unwatched_episode_for_media(conn: &Connection, anilist_id: i64) -> i64 {
    if anilist_id <= 0 {
        return 1;
    }
    let local_max: i64 = conn
        .prepare("SELECT ep_key FROM watch_state WHERE anilist_id = ?1")
        .and_then(|mut s| {
            let rows = s.query_map([anilist_id], |r| r.get::<_, String>(0))?;
            let mut max_ep = 0i64;
            for k in rows.flatten() {
                if let Ok(n) = k.trim().parse::<i64>() {
                    if n > max_ep {
                        max_ep = n;
                    }
                }
            }
            Ok(max_ep)
        })
        .unwrap_or(0);

    let remote_prog: i64 = conn
        .query_row(
            "SELECT progress FROM anilist_entries WHERE anilist_id = ?1",
            [anilist_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let total_eps: Option<i64> = conn
        .query_row(
            "SELECT episodes FROM media WHERE anilist_id = ?1",
            [anilist_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let watched = local_max.max(remote_prog);
    if watched <= 0 {
        return 1;
    }
    if let Some(tot) = total_eps {
        if tot > 0 && watched >= tot {
            return 1;
        }
    }
    watched + 1
}

pub(super) fn compute_prequel_offset_for_media(conn: &Connection, anilist_id: i64) -> i64 {
    if anilist_id <= 0 {
        return 0;
    }
    let from_eps: Option<i64> = conn
        .query_row(
            "SELECT absolute_number - number FROM episodes
             WHERE anilist_id = ?1 AND is_special = 0 AND absolute_number IS NOT NULL AND absolute_number > number
             ORDER BY number LIMIT 1",
            [anilist_id],
            |r| r.get(0),
        )
        .ok();
    if let Some(off) = from_eps.filter(|&o| o > 0) {
        return off;
    }

    let mut offset = 0i64;
    let mut cur = anilist_id;
    let mut visited = HashSet::new();
    visited.insert(cur);
    while let Ok((pre_id, pre_eps)) = conn.query_row(
        "SELECT r.related_id, COALESCE(m.episodes, r.episodes, 0)
         FROM media_relations r
         LEFT JOIN media m ON m.anilist_id = r.related_id
         WHERE r.anilist_id = ?1 AND r.relation_type = 'PREQUEL'
           AND COALESCE(r.format, '') IN ('TV', 'TV_SHORT', 'ONA')
         LIMIT 1",
        [cur],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    ) {
        if !visited.insert(pre_id) {
            break;
        }
        if pre_eps > 0 {
            offset += pre_eps;
        }
        cur = pre_id;
    }
    offset
}

fn is_extra_or_bonus_dir_segment(seg: &str) -> bool {
    if matches!(
        crate::parser::classify_subfolder(seg),
        Some(crate::parser::SubfolderKind::Extras | crate::parser::SubfolderKind::Specials)
    ) {
        return true;
    }
    let low = seg.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "scans"
            | "scan"
            | "booklet"
            | "booklets"
            | "ost"
            | "soundtrack"
            | "soundtracks"
            | "cd"
            | "cds"
            | "menus"
            | "menu"
            | "bonus"
            | "extras"
            | "extra"
            | "nc"
            | "pv"
            | "cm"
            | "op_ed"
            | "oped"
            | "specials"
            | "ova"
            | "ovas"
    ) || low.starts_with("cd ")
        || low.starts_with("disc ")
        || low.contains("soundtrack")
        || low.contains("booklet")
        || low.contains("scans")
}

fn is_companion_sub_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "srt" | "ass" | "ssa" | "vtt" | "mks" | "sup"
            )
        })
        .unwrap_or(false)
}

/// Read already-cached mainline TV season chain (`Season 1`, `Season 2`, ...) from SQLite without blocking on HTTP.
pub(super) fn cached_season_chain_from_db(conn: &Connection, base: i64) -> Vec<i64> {
    if base <= 0 {
        return Vec::new();
    }
    let base_format = db::media_lite(conn, base)
        .ok()
        .flatten()
        .and_then(|m| m.format)
        .unwrap_or_default();

    let mut visited: HashSet<i64> = HashSet::new();
    let mut queue: std::collections::VecDeque<i64> = std::collections::VecDeque::new();
    queue.push_back(base);
    visited.insert(base);

    while let Some(cur) = queue.pop_front() {
        if visited.len() > 40 {
            break;
        }
        let Ok(rels) = db::relations(conn, cur) else { continue };
        for r in rels {
            if r.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                continue;
            }
            let is_mainline = matches!(r.relation_type.as_str(), "PREQUEL" | "SEQUEL")
                || (r.relation_type == "SUMMARY" && r.format.as_deref() == Some("MOVIE"));
            if is_mainline && visited.insert(r.related_id) {
                queue.push_back(r.related_id);
            }
        }
    }

    let mut entries = Vec::new();
    for id in &visited {
        if let Ok(Some(m)) = db::media_lite(conn, *id) {
            let fmt = m.format.as_deref().unwrap_or("");
            if matches!(fmt, "TV" | "TV_SHORT" | "ONA") || fmt == base_format {
                let start = m.start_date.unwrap_or_else(|| "9999".into());
                let year = m.season_year.unwrap_or(9999);
                entries.push((*id, start, year));
            }
        }
    }
    entries.sort_by(|a, b| (&a.1, a.2, a.0).cmp(&(&b.1, b.2, b.0)));
    let mut chain: Vec<i64> = entries.into_iter().map(|(id, ..)| id).collect();
    if !chain.contains(&base) {
        chain.insert(0, base);
    }
    chain
}

static WARMED_FRANCHISE_CHAINS: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();

pub(super) fn spawn_franchise_chain_warmup_once(st: &AppState, base: i64) {
    if base <= 0 {
        return;
    }
    let set = WARMED_FRANCHISE_CHAINS.get_or_init(|| Mutex::new(HashSet::new()));
    let should_spawn = set
        .lock()
        .map(|mut g| g.insert(base))
        .unwrap_or(false);
    if !should_spawn {
        return;
    }
    // Warm sequel metadata via a lightweight async task using Providers + db
    let db_path = st.data_dir.join("kyomi.db");
    tauri::async_runtime::spawn(async move {
        let http_providers = crate::providers::Providers::new();
        let Ok(conn) = db::open(&db_path) else { return };
        let token = db::get_setting(&conn, "anilist.token")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
        let mut visited: HashSet<i64> = HashSet::new();
        let mut queue: std::collections::VecDeque<i64> = std::collections::VecDeque::new();
        queue.push_back(base);
        visited.insert(base);
        while let Some(cur) = queue.pop_front() {
            if visited.len() > 24 {
                break;
            }
            if db::media_lite(&conn, cur).ok().flatten().is_none() {
                if let Ok(m) = http_providers.anilist_media_authed(cur, token.as_deref()).await {
                    let _ = crate::store::upsert_media(&conn, &m);
                }
            }
            if let Ok(rels) = db::relations(&conn, cur) {
                for r in rels {
                    if r.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                        continue;
                    }
                    if matches!(r.relation_type.as_str(), "PREQUEL" | "SEQUEL" | "SUMMARY")
                        && visited.insert(r.related_id)
                    {
                        queue.push_back(r.related_id);
                    }
                }
            }
        }
    });
}

/// Classify raw qBittorrent file entries into season-aware episodes, movies, and non-episode extras.
pub fn classify_torrent_files(
    raw_files: &[RawQbitTorrentFile],
    prequel_offset: i64,
    total_series_episodes: Option<i64>,
) -> Vec<ClassifiedTorrentFile> {
    let mut prelim: Vec<(usize, String, bool, i64, TorrentFileRole, f64, i32)> =
        Vec::with_capacity(raw_files.len());
    let mut unnumbered_videos = 0usize;
    let mut total_non_extra_videos = 0usize;

    for (pos, rf) in raw_files.iter().enumerate() {
        let idx = rf.index.unwrap_or(pos);
        let norm_rel = rf.name.replace('\\', "/");
        let clean_rel = norm_rel.strip_suffix(".!qB").unwrap_or(&norm_rel);
        let rel_path = Path::new(clean_rel);

        let parts: Vec<&str> = clean_rel.split('/').collect();
        let file_name = parts.last().copied().unwrap_or(clean_rel);
        // Ignore top-level torrent root folder name (`parts[0]` when `parts.len() >= 2`) when checking for Extras subfolders
        let sub_dirs = if parts.len() > 2 {
            &parts[1..parts.len() - 1]
        } else {
            &[][..]
        };
        let in_extra_dir = sub_dirs.iter().any(|d| is_extra_or_bonus_dir_segment(d));
        let is_vid = crate::parser::is_video_file(rel_path);
        let is_sub = is_companion_sub_extension(rel_path);

        if in_extra_dir || (!is_vid && !is_sub) {
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Extra,
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        let sub_season = sub_dirs
            .iter()
            .rev()
            .find_map(|d| crate::parser::parse_folder(d).season);
        let parsed = crate::parser::parse_filename(file_name);

        if parsed.extra {
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Extra,
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        if parsed.special == Some(crate::parser::SpecialKind::Movie) {
            let m_num = parsed.special_number.unwrap_or(1).max(1) as i64;
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Movie { number: m_num },
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        if parsed.special.is_some() || parsed.episode_fraction {
            prelim.push((
                idx,
                rf.name.clone(),
                is_vid,
                rf.size,
                TorrentFileRole::Extra,
                rf.progress,
                rf.priority,
            ));
            continue;
        }

        if is_vid {
            total_non_extra_videos += 1;
        }

        let raw_season = parsed.season.or(sub_season).map(|s| s as i64);
        let mut ep_num = parsed.episode.map(|e| e as i64);
        if let Some(ep) = ep_num {
            if raw_season.is_none() && prequel_offset > 0 && ep > prequel_offset {
                let shifted = ep - prequel_offset;
                if total_series_episodes
                    .map(|tot| tot <= 0 || shifted <= tot + 4)
                    .unwrap_or(true)
                {
                    ep_num = Some(shifted);
                }
            }
        } else if is_vid {
            unnumbered_videos += 1;
        }

        let role = if let Some(ep) = ep_num.filter(|&e| e > 0) {
            let season = raw_season.unwrap_or(1).max(1);
            TorrentFileRole::Episode { season, episode: ep }
        } else {
            TorrentFileRole::Extra
        };

        prelim.push((idx, rf.name.clone(), is_vid, rf.size, role, rf.progress, rf.priority));
    }

    // Single-movie torrent fallback: if there is exactly 1 non-extra video file and no episode number in its title, treat it as Episode 1
    let single_movie = total_non_extra_videos == 1 && unnumbered_videos == 1;

    prelim
        .into_iter()
        .map(|(index, rel_name, is_video, size, mut role, progress, priority)| {
            if single_movie && is_video && role == TorrentFileRole::Extra {
                role = TorrentFileRole::Episode {
                    season: 1,
                    episode: 1,
                };
            }
            ClassifiedTorrentFile {
                index,
                rel_name,
                role,
                is_video,
                size,
                progress,
                priority,
            }
        })
        .collect()
}

/// Compute target qBittorrent `filePrio` (`0` = skip, `1` = normal, `6` = high, `7` = maximal)
/// across single-season or multi-season (`S1 -> S2 -> Movies -> Extras`) batch torrents!
pub fn compute_smart_file_priorities(
    files: &[ClassifiedTorrentFile],
    smart_enabled: bool,
    batch_mode: &str,
    anchor_ep: i64,
    selected_eps: Option<&BTreeSet<i64>>,
) -> (HashMap<usize, i32>, Option<(i64, i64)>) {
    let is_range = batch_mode.eq_ignore_ascii_case("range") && selected_eps.is_some();

    let mut ep_incomplete: BTreeMap<(i64, i64), bool> = BTreeMap::new();
    for f in files {
        if let TorrentFileRole::Episode { season, episode } = f.role {
            let inc = f.progress < 0.9999;
            ep_incomplete
                .entry((season, episode))
                .and_modify(|v| *v |= inc)
                .or_insert(inc);
        }
    }

    let primary_season = ep_incomplete.keys().next().map(|(s, _)| *s).unwrap_or(1);

    let allowed_keys: Vec<(i64, i64)> = ep_incomplete
        .keys()
        .copied()
        .filter(|&(season, ep)| {
            if let Some(sel) = selected_eps.filter(|_| is_range) {
                season == primary_season && sel.contains(&ep)
            } else {
                true
            }
        })
        .collect();

    let anchor_key = (primary_season, anchor_ep.max(1));
    let mut ordered_incomplete: Vec<(i64, i64)> = Vec::new();
    for &key in &allowed_keys {
        if key >= anchor_key && ep_incomplete.get(&key).copied().unwrap_or(false) {
            ordered_incomplete.push(key);
        }
    }
    for &key in &allowed_keys {
        if key < anchor_key && ep_incomplete.get(&key).copied().unwrap_or(false) {
            ordered_incomplete.push(key);
        }
    }

    let maximal_key: Option<(i64, i64)> = if smart_enabled {
        ordered_incomplete.first().copied()
    } else {
        None
    };
    let high_keys: HashSet<(i64, i64)> = if smart_enabled {
        ordered_incomplete.iter().skip(1).take(10).copied().collect()
    } else {
        HashSet::new()
    };

    let mut desired: HashMap<usize, i32> = HashMap::with_capacity(files.len());
    for f in files {
        let target_prio = match f.role {
            TorrentFileRole::Extra | TorrentFileRole::Movie { .. } => {
                if is_range {
                    if f.progress >= 0.9999 { 1 } else { 0 }
                } else {
                    1
                }
            }
            TorrentFileRole::Episode { season, episode } => {
                let key = (season, episode);
                let selected = if let Some(sel) = selected_eps.filter(|_| is_range) {
                    season == primary_season && sel.contains(&episode)
                } else {
                    true
                };
                if !selected {
                    if f.progress >= 0.9999 { 1 } else { 0 }
                } else if !smart_enabled || f.progress >= 0.9999 {
                    1
                } else if maximal_key == Some(key) {
                    7
                } else if high_keys.contains(&key) {
                    6
                } else {
                    1
                }
            }
        };
        desired.insert(f.index, target_prio);
    }

    (desired, maximal_key)
}
