//! Discover catalog, Seasonal Airing Calendar, and Seiyuu/Staff person work commands.

use crate::commands::{err, json_list, CmdResult, St};
use crate::db::now;
use crate::franchise;
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SeasonalItem {
    pub anilist_id: i64,
    pub link_id: i64,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub title_native: Option<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<i64>,
    pub duration: Option<i64>,
    pub season: Option<String>,
    pub season_year: Option<i64>,
    pub average_score: Option<i64>,
    pub genres: Vec<String>,
    pub studios: Vec<String>,
    pub start_date: Option<String>,
    pub cover_url: Option<String>,
    pub cover_path: Option<String>,
    pub cover_color: Option<String>,
    pub banner_url: Option<String>,
    pub next_airing_episode: Option<i64>,
    pub next_airing_at: Option<i64>,
    pub in_library: bool,
    pub owned_count: i64,
    pub watched_count: i64,
    pub anilist_status: Option<String>,
    pub anilist_progress: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonalCalendar {
    pub season: String,
    pub year: i32,
    pub fetched_at: i64,
    pub items: Vec<SeasonalItem>,
}

fn current_season_and_year() -> (String, i32) {
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    let season = match today.month() {
        1..=3 => "WINTER",
        4..=6 => "SPRING",
        7..=9 => "SUMMER",
        _ => "FALL",
    };
    (season.to_string(), today.year())
}

#[tauri::command]
pub async fn get_seasonal_calendar(
    st: St<'_>,
    season: Option<String>,
    year: Option<i32>,
    refresh: Option<bool>,
) -> CmdResult<SeasonalCalendar> {
    let (cur_season, cur_year) = current_season_and_year();
    let season = season
        .map(|s| s.trim().to_uppercase())
        .filter(|s| matches!(s.as_str(), "WINTER" | "SPRING" | "SUMMER" | "FALL"))
        .unwrap_or_else(|| cur_season.clone());
    let year = year.unwrap_or(cur_year);
    let is_current_season = season == cur_season && year == cur_year;
    let key = format!("{season}_{year}");
    let force = refresh.unwrap_or(false);

    let cached: Option<(String, i64)> = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT payload, fetched_at FROM seasonal_cache WHERE season_key = ?1",
            [&key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(err)?
    };

    let (raw_list, fetched_at): (Vec<crate::providers::AlSeasonalMedia>, i64) = match cached {
        Some((ref payload, ts)) if !force && (now() - ts < 3 * 3600) && payload.len() > 4 => {
            let parsed = serde_json::from_str(payload).unwrap_or_default();
            (parsed, ts)
        }
        _ => match st.providers.anilist_season(&season, year).await {
            Ok(list) => {
                let ts = now();
                if let Ok(json) = serde_json::to_string(&list) {
                    let _ = st.db().execute(
                        "INSERT INTO seasonal_cache (season_key, payload, fetched_at) VALUES (?1, ?2, ?3)
                         ON CONFLICT(season_key) DO UPDATE SET payload = excluded.payload, fetched_at = excluded.fetched_at",
                        params![key, json, ts],
                    );
                }
                (list, ts)
            }
            Err(e) => {
                crate::klog!("[kyomi] seasonal calendar fetch failed for {key}: {e}");
                if let Some((payload, ts)) = cached {
                    (serde_json::from_str(&payload).unwrap_or_default(), ts)
                } else {
                    (Vec::new(), now())
                }
            }
        },
    };

    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || -> CmdResult<SeasonalCalendar> {
        let conn = st_arc.db_read();
        let franchises = franchise::load(&conn).unwrap_or_default();

        let mut local_map: HashMap<i64, (i64, i64, Option<String>, Option<i64>, Option<i64>)> =
            HashMap::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT m.anilist_id,
                            (SELECT COUNT(DISTINCT f.ep_key) FROM local_files f WHERE f.anilist_id = m.anilist_id AND f.ep_key NOT LIKE 'S%' AND f.ep_key NOT LIKE 'extra:%'),
                            (SELECT COUNT(*) FROM watch_state w WHERE w.anilist_id = m.anilist_id AND w.ep_key NOT LIKE 'S%' AND w.ep_key NOT LIKE 'extra:%'),
                            m.cover_path,
                            m.next_airing_episode,
                            m.next_airing_at
                     FROM media m",
                )
                .map_err(err)?;
            for row in stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                    ))
                })
                .map_err(err)?
                .flatten()
            {
                local_map.insert(row.0, (row.1, row.2, row.3, row.4, row.5));
            }
        }

        let mut sub_set: HashSet<i64> = HashSet::new();
        if let Ok(mut s_stmt) = conn.prepare("SELECT anilist_id FROM rss_subscriptions WHERE enabled = 1") {
            if let Ok(rows) = s_stmt.query_map([], |r| r.get::<_, i64>(0)) {
                sub_set.extend(rows.flatten());
            }
        }

        let mut remote_map: HashMap<i64, (String, i64)> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT anilist_id, status, progress FROM anilist_entries")
                .map_err(err)?;
            for row in stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))
                .map_err(err)?
                .flatten()
            {
                remote_map.insert(row.0, (row.1, row.2));
            }
        }

        let mut seen_ids = HashSet::new();
        let mut items: Vec<SeasonalItem> = Vec::new();

        for m in raw_list {
            seen_ids.insert(m.id);
            let loc = local_map.get(&m.id);
            let owned_count = loc.map(|x| x.0).unwrap_or(0);
            let watched_count = loc.map(|x| x.1).unwrap_or(0);
            let cover_path = loc.and_then(|x| x.2.clone());
            let in_library = owned_count > 0 || sub_set.contains(&m.id);
            let link_id = franchises.get(&m.id).map(|f| f.root).unwrap_or(m.id);
            let rem = remote_map.get(&m.id);
            let next_ep = m.next_airing_episode.as_ref().map(|a| a.episode).or_else(|| loc.and_then(|x| x.3));
            let next_at = m.next_airing_episode.as_ref().map(|a| a.airing_at).or_else(|| loc.and_then(|x| x.4));

            items.push(SeasonalItem {
                anilist_id: m.id,
                link_id,
                title_romaji: m.title.romaji,
                title_english: m.title.english,
                title_native: m.title.native,
                format: m.format,
                status: m.status,
                episodes: m.episodes,
                duration: m.duration,
                season: m.season,
                season_year: m.season_year,
                average_score: m.average_score,
                genres: m.genres,
                studios: m.studios.map(|s| s.nodes.into_iter().map(|n| n.name).collect()).unwrap_or_default(),
                start_date: m.start_date.and_then(|d| d.to_string_opt()),
                cover_url: m.cover_image.as_ref().and_then(|c| c.extra_large.clone().or_else(|| c.large.clone())),
                cover_path,
                cover_color: m.cover_image.and_then(|c| c.color),
                banner_url: m.banner_image,
                next_airing_episode: next_ep,
                next_airing_at: next_at,
                in_library,
                owned_count,
                watched_count,
                anilist_status: rem.map(|r| r.0.clone()),
                anilist_progress: rem.map(|r| r.1),
            });
        }

        {
            let mut stmt = conn
                .prepare(
                    "SELECT m.anilist_id, m.title_romaji, m.title_english, m.title_native, m.format, m.status,
                            m.episodes, m.duration, m.season, m.season_year, m.average_score, m.genres, m.studios,
                            m.start_date, m.cover_url, m.cover_path, m.cover_color, m.banner_url,
                            m.next_airing_episode, m.next_airing_at
                     FROM media m
                     WHERE (m.season = ?1 AND m.season_year = ?2)
                        OR (?3 = 1 AND m.status = 'RELEASING' AND (
                            EXISTS(SELECT 1 FROM local_files f WHERE f.anilist_id = m.anilist_id)
                            OR EXISTS(SELECT 1 FROM rss_subscriptions rs WHERE rs.anilist_id = m.anilist_id AND rs.enabled = 1)
                        ))",
                )
                .map_err(err)?;
            let rows = stmt
                .query_map(params![season, year, i64::from(is_current_season)], |r| {
                    let id: i64 = r.get(0)?;
                    let loc = local_map.get(&id);
                    let owned_count = loc.map(|x| x.0).unwrap_or(0);
                    let watched_count = loc.map(|x| x.1).unwrap_or(0);
                    let rem = remote_map.get(&id);
                    let link_id = franchises.get(&id).map(|f| f.root).unwrap_or(id);
                    Ok(SeasonalItem {
                        anilist_id: id,
                        link_id,
                        title_romaji: r.get(1)?,
                        title_english: r.get(2)?,
                        title_native: r.get(3)?,
                        format: r.get(4)?,
                        status: r.get(5)?,
                        episodes: r.get(6)?,
                        duration: r.get(7)?,
                        season: r.get(8)?,
                        season_year: r.get(9)?,
                        average_score: r.get(10)?,
                        genres: json_list(r.get(11)?),
                        studios: json_list(r.get(12)?),
                        start_date: r.get(13)?,
                        cover_url: r.get(14)?,
                        cover_path: r.get(15)?,
                        cover_color: r.get(16)?,
                        banner_url: r.get(17)?,
                        next_airing_episode: r.get(18)?,
                        next_airing_at: r.get(19)?,
                        in_library: owned_count > 0 || sub_set.contains(&id),
                        owned_count,
                        watched_count,
                        anilist_status: rem.map(|x| x.0.clone()),
                        anilist_progress: rem.map(|x| x.1),
                    })
                })
                .map_err(err)?;
            for item in rows.flatten() {
                if seen_ids.insert(item.anilist_id) {
                    items.push(item);
                }
            }
        }

        Ok(SeasonalCalendar {
            season,
            year,
            fetched_at,
            items,
        })
    })
    .await
    .map_err(err)?
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonWorkItem {
    pub anilist_id: i64,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub title_native: Option<String>,
    pub format: Option<String>,
    pub season_year: Option<i64>,
    pub cover_url: Option<String>,
    pub cover_path: Option<String>,
    pub role: String,
    pub character_name: Option<String>,
    pub character_image: Option<String>,
    pub in_library: bool,
    pub owned_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonDetail {
    pub staff_id: i64,
    pub name_full: String,
    pub name_native: Option<String>,
    pub image_url: Option<String>,
    pub occupations: Vec<String>,
    pub works: Vec<PersonWorkItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonSearchResult {
    pub staff_id: i64,
    pub name_full: String,
    pub name_native: Option<String>,
    pub image_url: Option<String>,
    pub occupations: Vec<String>,
}

#[tauri::command]
pub async fn get_person_works(st: St<'_>, staff_id: i64) -> CmdResult<PersonDetail> {
    let st_arc = st.inner().clone();
    let (mut name_full, mut name_native, mut image_url, local_map, mut works) =
        tokio::task::spawn_blocking(move || -> CmdResult<_> {
            let conn = st_arc.db_read();
            let mut local_map: HashMap<i64, (i64, Option<String>)> = HashMap::new();
            {
                let mut stmt = conn
                    .prepare(
                        "SELECT m.anilist_id,
                                (SELECT COUNT(DISTINCT f.ep_key) FROM local_files f WHERE f.anilist_id = m.anilist_id AND f.ep_key NOT LIKE 'S%'),
                                m.cover_path
                         FROM media m",
                    )
                    .map_err(err)?;
                for row in stmt
                    .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<String>>(2)?)))
                    .map_err(err)?
                    .flatten()
                {
                    local_map.insert(row.0, (row.1, row.2));
                }
            }

            let mut nf = String::new();
            let mut nn = None;
            let mut img = None;
            let mut local_works: Vec<PersonWorkItem> = Vec::new();

            {
                let mut stmt = conn
                    .prepare(
                        "SELECT c.anilist_id, m.title_romaji, m.title_english, m.title_native, m.format, m.season_year,
                                m.cover_url, m.cover_path, c.role, c.name_full, c.image_url,
                                c.va_name_full, c.va_name_native, c.va_image_url
                         FROM media_characters c
                         JOIN media m ON m.anilist_id = c.anilist_id
                         WHERE c.va_id = ?1
                         ORDER BY COALESCE(m.season_year, 0) DESC",
                    )
                    .map_err(err)?;
                let rows = stmt
                    .query_map([staff_id], |r| {
                        let aid: i64 = r.get(0)?;
                        let owned = local_map.get(&aid).map(|x| x.0).unwrap_or(0);
                        Ok((
                            PersonWorkItem {
                                anilist_id: aid,
                                title_romaji: r.get(1)?,
                                title_english: r.get(2)?,
                                title_native: r.get(3)?,
                                format: r.get(4)?,
                                season_year: r.get(5)?,
                                cover_url: r.get(6)?,
                                cover_path: r.get(7)?,
                                role: r.get(8)?,
                                character_name: r.get(9)?,
                                character_image: r.get(10)?,
                                in_library: owned > 0,
                                owned_count: owned,
                            },
                            r.get::<_, Option<String>>(11)?,
                            r.get::<_, Option<String>>(12)?,
                            r.get::<_, Option<String>>(13)?,
                        ))
                    })
                    .map_err(err)?;
                for (item, v_nf, v_nn, v_img) in rows.flatten() {
                    if nf.is_empty() {
                        if let Some(s) = v_nf {
                            nf = s;
                        }
                        nn = v_nn;
                        img = v_img;
                    }
                    local_works.push(item);
                }
            }

            {
                let mut stmt = conn
                    .prepare(
                        "SELECT s.anilist_id, m.title_romaji, m.title_english, m.title_native, m.format, m.season_year,
                                m.cover_url, m.cover_path, s.role, s.name_full, s.name_native, s.image_url
                         FROM media_staff s
                         JOIN media m ON m.anilist_id = s.anilist_id
                         WHERE s.staff_id = ?1
                         ORDER BY COALESCE(m.season_year, 0) DESC",
                    )
                    .map_err(err)?;
                let rows = stmt
                    .query_map([staff_id], |r| {
                        let aid: i64 = r.get(0)?;
                        let owned = local_map.get(&aid).map(|x| x.0).unwrap_or(0);
                        Ok((
                            PersonWorkItem {
                                anilist_id: aid,
                                title_romaji: r.get(1)?,
                                title_english: r.get(2)?,
                                title_native: r.get(3)?,
                                format: r.get(4)?,
                                season_year: r.get(5)?,
                                cover_url: r.get(6)?,
                                cover_path: r.get(7)?,
                                role: r.get(8)?,
                                character_name: None,
                                character_image: None,
                                in_library: owned > 0,
                                owned_count: owned,
                            },
                            r.get::<_, String>(9)?,
                            r.get::<_, Option<String>>(10)?,
                            r.get::<_, Option<String>>(11)?,
                        ))
                    })
                    .map_err(err)?;
                for (item, s_nf, s_nn, s_img) in rows.flatten() {
                    if nf.is_empty() {
                        nf = s_nf;
                        nn = s_nn;
                        img = s_img;
                    }
                    if !local_works.iter().any(|w| w.anilist_id == item.anilist_id && w.role == item.role) {
                        local_works.push(item);
                    }
                }
            }

            Ok((nf, nn, img, local_map, local_works))
        })
        .await
        .map_err(err)??;

    let mut occupations = Vec::new();
    if let Ok(remote) = st.providers.anilist_person_detail(staff_id).await {
        if let Some(s) = remote["name"]["full"].as_str() {
            name_full = s.to_string();
        }
        if let Some(s) = remote["name"]["native"].as_str() {
            name_native = Some(s.to_string());
        }
        if let Some(s) = remote["image"]["large"].as_str() {
            image_url = Some(s.to_string());
        }
        if let Some(arr) = remote["primaryOccupations"].as_array() {
            occupations = arr.iter().filter_map(|x| x.as_str().map(String::from)).collect();
        }
        if let Some(edges) = remote["characterMedia"]["edges"].as_array() {
            for e in edges {
                let node = &e["node"];
                let Some(aid) = node["id"].as_i64() else { continue };
                if node["type"].as_str().unwrap_or("ANIME") != "ANIME" {
                    continue;
                }
                if works.iter().any(|w| w.anilist_id == aid) {
                    continue;
                }
                let loc = local_map.get(&aid);
                let owned = loc.map(|x| x.0).unwrap_or(0);
                let ch = e["characters"].as_array().and_then(|a| a.first());
                works.push(PersonWorkItem {
                    anilist_id: aid,
                    title_romaji: node["title"]["romaji"].as_str().map(String::from),
                    title_english: node["title"]["english"].as_str().map(String::from),
                    title_native: node["title"]["native"].as_str().map(String::from),
                    format: node["format"].as_str().map(String::from),
                    season_year: node["seasonYear"].as_i64(),
                    cover_url: node["coverImage"]["large"].as_str().map(String::from),
                    cover_path: loc.and_then(|x| x.1.clone()),
                    role: e["characterRole"].as_str().unwrap_or("MAIN").to_string(),
                    character_name: ch.and_then(|c| c["name"]["full"].as_str().map(String::from)),
                    character_image: ch.and_then(|c| c["image"]["large"].as_str().map(String::from)),
                    in_library: owned > 0,
                    owned_count: owned,
                });
            }
        }
        if let Some(edges) = remote["staffMedia"]["edges"].as_array() {
            for e in edges {
                let node = &e["node"];
                let Some(aid) = node["id"].as_i64() else { continue };
                if works.iter().any(|w| w.anilist_id == aid) {
                    continue;
                }
                let loc = local_map.get(&aid);
                let owned = loc.map(|x| x.0).unwrap_or(0);
                works.push(PersonWorkItem {
                    anilist_id: aid,
                    title_romaji: node["title"]["romaji"].as_str().map(String::from),
                    title_english: node["title"]["english"].as_str().map(String::from),
                    title_native: node["title"]["native"].as_str().map(String::from),
                    format: node["format"].as_str().map(String::from),
                    season_year: node["seasonYear"].as_i64(),
                    cover_url: node["coverImage"]["large"].as_str().map(String::from),
                    cover_path: loc.and_then(|x| x.1.clone()),
                    role: e["staffRole"].as_str().unwrap_or("Staff").to_string(),
                    character_name: None,
                    character_image: None,
                    in_library: owned > 0,
                    owned_count: owned,
                });
            }
        }
    }

    works.sort_by(|a, b| {
        b.in_library
            .cmp(&a.in_library)
            .then_with(|| b.season_year.unwrap_or(0).cmp(&a.season_year.unwrap_or(0)))
    });

    Ok(PersonDetail {
        staff_id,
        name_full,
        name_native,
        image_url,
        occupations,
        works,
    })
}

#[tauri::command]
pub async fn browse_catalog(
    st: St<'_>,
    search: Option<String>,
    genre: Option<String>,
    format: Option<String>,
    status: Option<String>,
    season: Option<String>,
    year: Option<i64>,
    sort: Option<String>,
    page: Option<u32>,
) -> CmdResult<Vec<SeasonalItem>> {
    let media = st
        .providers
        .anilist_browse(
            search.as_deref(),
            genre.as_deref(),
            format.as_deref(),
            status.as_deref(),
            season.as_deref(),
            year,
            sort.as_deref(),
            page.unwrap_or(1),
            30,
        )
        .await
        .map_err(err)?;

    if media.is_empty() {
        return Ok(Vec::new());
    }

    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || -> CmdResult<Vec<SeasonalItem>> {
        let conn = st_arc.db_read();
        let ids: Vec<i64> = media.iter().map(|m| m.id).collect();
        let placeholders = std::iter::repeat("?").take(ids.len()).collect::<Vec<_>>().join(", ");

        let mut owned_map: HashMap<i64, i64> = HashMap::new();
        {
            let sql = format!(
                "SELECT anilist_id, COUNT(DISTINCT ep_key)
                 FROM local_files
                 WHERE anilist_id IN ({placeholders}) AND ep_key NOT LIKE 'S%' AND ep_key NOT LIKE 'extra:%'
                 GROUP BY anilist_id"
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(ids.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
                    for (id, cnt) in rows.flatten() {
                        owned_map.insert(id, cnt);
                    }
                }
            }
        }

        let mut sub_set: HashSet<i64> = HashSet::new();
        {
            let sql = format!("SELECT anilist_id FROM rss_subscriptions WHERE enabled = 1 AND anilist_id IN ({placeholders})");
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(ids.iter()), |r| r.get::<_, i64>(0)) {
                    sub_set.extend(rows.flatten());
                }
            }
        }

        let mut watched_map: HashMap<i64, i64> = HashMap::new();
        {
            let sql = format!(
                "SELECT anilist_id, COUNT(*)
                 FROM watch_state
                 WHERE anilist_id IN ({placeholders}) AND ep_key NOT LIKE 'S%' AND ep_key NOT LIKE 'extra:%'
                 GROUP BY anilist_id"
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(ids.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
                    for (id, cnt) in rows.flatten() {
                        watched_map.insert(id, cnt);
                    }
                }
            }
        }

        let mut cover_map: HashMap<i64, Option<String>> = HashMap::new();
        {
            let sql = format!("SELECT anilist_id, cover_path FROM media WHERE anilist_id IN ({placeholders})");
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(ids.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))) {
                    for (id, cp) in rows.flatten() {
                        cover_map.insert(id, cp);
                    }
                }
            }
        }

        let mut remote_map: HashMap<i64, (String, i64)> = HashMap::new();
        {
            let sql = format!("SELECT anilist_id, status, progress FROM anilist_entries WHERE anilist_id IN ({placeholders})");
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(ids.iter()), |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
                }) {
                    for (id, status, prog) in rows.flatten() {
                        remote_map.insert(id, (status, prog));
                    }
                }
            }
        }

        let mut items = Vec::with_capacity(media.len());
        for m in media {
            let id = m.id;
            let owned_count = owned_map.get(&id).copied().unwrap_or(0);
            let watched_count = watched_map.get(&id).copied().unwrap_or(0);
            let cover_path = cover_map.remove(&id).flatten();
            let rem = remote_map.get(&id);

            items.push(SeasonalItem {
                anilist_id: id,
                link_id: id,
                title_romaji: m.title.romaji,
                title_english: m.title.english,
                title_native: m.title.native,
                format: m.format,
                status: m.status,
                episodes: m.episodes,
                duration: m.duration,
                season: m.season,
                season_year: m.season_year,
                average_score: m.average_score,
                genres: m.genres,
                studios: m.studios.map(|s| s.nodes.into_iter().map(|n| n.name).collect()).unwrap_or_default(),
                start_date: m.start_date.and_then(|d| d.to_string_opt()),
                cover_url: m.cover_image.as_ref().and_then(|c| c.extra_large.clone().or_else(|| c.large.clone())),
                cover_path,
                cover_color: m.cover_image.and_then(|c| c.color),
                banner_url: m.banner_image,
                next_airing_episode: m.next_airing_episode.as_ref().map(|a| a.episode),
                next_airing_at: m.next_airing_episode.as_ref().map(|a| a.airing_at),
                in_library: owned_count > 0 || sub_set.contains(&id),
                owned_count,
                watched_count,
                anilist_status: rem.map(|r| r.0.clone()),
                anilist_progress: rem.map(|r| r.1),
            });
        }

        Ok(items)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn search_people(st: St<'_>, query: String) -> CmdResult<Vec<PersonSearchResult>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let val = st.providers.anilist_search_people(&query).await.map_err(err)?;
    let mut out = Vec::new();
    if let Some(arr) = val.as_array() {
        for item in arr {
            let Some(staff_id) = item["id"].as_i64() else { continue };
            let name_full = item["name"]["full"].as_str().unwrap_or("Unknown").to_string();
            let name_native = item["name"]["native"].as_str().map(String::from);
            let image_url = item["image"]["large"].as_str().map(String::from);
            let occupations = item["primaryOccupations"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            out.push(PersonSearchResult {
                staff_id,
                name_full,
                name_native,
                image_url,
                occupations,
            });
        }
    }
    Ok(out)
}
