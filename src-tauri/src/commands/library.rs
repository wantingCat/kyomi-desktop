//! Library folders, scanning, anime detail, watch history, and local playback commands.

use crate::commands::{err, json_list, CmdResult, St};
use crate::db::{self, now};
use crate::franchise;
use crate::matcher;
use crate::parser;
use crate::player;
use crate::scan;
use crate::service::AppState;
use crate::store;
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use tauri::{AppHandle, Emitter};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub path: String,
    pub exists: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub folders: Vec<Folder>,
    pub file_count: i64,
    pub media_count: i64,
}

#[tauri::command]
pub async fn list_libraries(st: St<'_>) -> CmdResult<Vec<Library>> {
    let st_arc = st.inner().clone();
    let (libs, folder_rows) = tokio::task::spawn_blocking(move || -> CmdResult<_> {
        let conn = st_arc.db_read();
        let mut stmt = conn
            .prepare(
                "SELECT l.id, l.name, l.kind,
                    (SELECT COUNT(*) FROM local_files f WHERE f.library_id = l.id),
                    (SELECT COUNT(DISTINCT anilist_id) FROM local_files f WHERE f.library_id = l.id AND anilist_id IS NOT NULL)
                 FROM libraries l ORDER BY l.id",
            )
            .map_err(err)?;
        let libs: Vec<(i64, String, String, i64, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        let mut fs = conn
            .prepare("SELECT id, library_id, path FROM library_folders ORDER BY id")
            .map_err(err)?;
        let folder_rows: Vec<(i64, i64, String)> = fs
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        Ok((libs, folder_rows))
    })
    .await
    .map_err(err)??;

    let tasks: Vec<_> = folder_rows
        .iter()
        .map(|(_, _, path)| {
            let path = path.clone();
            tauri::async_runtime::spawn_blocking(move || std::path::Path::new(&path).is_dir())
        })
        .collect();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(1500);
    let mut exists = Vec::with_capacity(tasks.len());
    for task in tasks {
        exists.push(match tokio::time::timeout_at(deadline, task).await {
            Ok(Ok(ok)) => ok,
            _ => true,
        });
    }

    let mut out = Vec::new();
    for (id, name, kind, file_count, media_count) in libs {
        let folders = folder_rows
            .iter()
            .zip(&exists)
            .filter(|((_, lib, _), _)| *lib == id)
            .map(|((fid, _, path), ok)| Folder {
                id: *fid,
                path: path.clone(),
                exists: *ok,
            })
            .collect();
        out.push(Library {
            id,
            name,
            kind,
            folders,
            file_count,
            media_count,
        });
    }
    Ok(out)
}

#[tauri::command]
pub async fn create_library(
    _app: AppHandle,
    st: St<'_>,
    name: String,
    folders: Vec<String>,
) -> CmdResult<i64> {
    let conn = st.db();
    conn.execute(
        "INSERT INTO libraries (name, kind, created_at) VALUES (?1, 'anime', ?2)",
        params![name.trim(), now()],
    )
    .map_err(err)?;
    let id = conn.last_insert_rowid();
    for f in folders {
        conn.execute(
            "INSERT OR IGNORE INTO library_folders (library_id, path) VALUES (?1, ?2)",
            params![id, f],
        )
        .map_err(err)?;
    }
    st.watcher.reload();
    drop(conn);
    crate::backup::mark_dirty();
    Ok(id)
}

#[tauri::command]
pub async fn rename_library(st: St<'_>, id: i64, name: String) -> CmdResult<()> {
    st.db()
        .execute("UPDATE libraries SET name = ?2 WHERE id = ?1", params![id, name.trim()])
        .map_err(err)?;
    crate::backup::mark_dirty();
    Ok(())
}

#[tauri::command]
pub async fn delete_library(app: AppHandle, st: St<'_>, id: i64) -> CmdResult<()> {
    st.db()
        .execute("DELETE FROM libraries WHERE id = ?1", [id])
        .map_err(err)?;
    st.watcher.reload();
    let _ = app.emit("library-changed", ());
    crate::backup::mark_dirty();
    Ok(())
}

#[tauri::command]
pub async fn add_folder(
    _app: AppHandle,
    st: St<'_>,
    library_id: i64,
    path: String,
) -> CmdResult<()> {
    st.db()
        .execute(
            "INSERT OR IGNORE INTO library_folders (library_id, path) VALUES (?1, ?2)",
            params![library_id, path],
        )
        .map_err(err)?;
    st.watcher.reload();
    crate::backup::mark_dirty();
    Ok(())
}

#[tauri::command]
pub async fn remove_folder(app: AppHandle, st: St<'_>, folder_id: i64) -> CmdResult<()> {
    let conn = st.db();
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT library_id, path FROM library_folders WHERE id = ?1",
            [folder_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(err)?;
    if let Some((lib, path)) = row {
        conn.execute("DELETE FROM library_folders WHERE id = ?1", [folder_id])
            .map_err(err)?;
        conn.execute(
            "DELETE FROM local_files WHERE library_id = ?1 AND substr(path, 1, length(?2)) = ?2",
            params![lib, path],
        )
        .map_err(err)?;
        conn.execute(
            "DELETE FROM match_groups WHERE id NOT IN (SELECT DISTINCT group_id FROM local_files WHERE group_id IS NOT NULL)",
            [],
        )
        .map_err(err)?;
        st.watcher.reload();
    }
    let _ = app.emit("library-changed", ());
    drop(conn);
    crate::backup::mark_dirty();
    Ok(())
}

#[tauri::command]
pub async fn start_scan(app: AppHandle, st: St<'_>, library_id: Option<i64>) -> CmdResult<()> {
    scan::spawn_scan(app, st.inner().clone(), library_id);
    Ok(())
}

#[tauri::command]
pub async fn is_scanning(st: St<'_>) -> CmdResult<bool> {
    Ok(st.scanning.load(std::sync::atomic::Ordering::SeqCst))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaCard {
    pub anilist_id: i64,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub title_native: Option<String>,
    pub synonyms: Vec<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<i64>,
    pub season: Option<String>,
    pub season_year: Option<i64>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub studios: Vec<String>,
    pub average_score: Option<i64>,
    pub cover_url: Option<String>,
    pub cover_path: Option<String>,
    pub cover_color: Option<String>,
    pub banner_url: Option<String>,
    pub banner_path: Option<String>,
    pub logo_url: Option<String>,
    pub logo_path: Option<String>,
    pub description: Option<String>,
    pub owned_count: i64,
    pub watched_count: i64,
    pub added_at: i64,
    pub last_watched_at: Option<i64>,
    pub needs_review: bool,
    pub library_ids: Vec<i64>,
    pub franchise_id: i64,
    pub franchise_index: usize,
    pub franchise_size: usize,
    pub anilist_status: Option<String>,
}

const MEDIA_CARD_BASE_COLS: &str =
    "m.anilist_id, m.title_romaji, m.title_english, m.title_native, m.synonyms, m.format, m.status,
     m.episodes, m.season, m.season_year, m.genres, m.average_score, m.cover_url, m.cover_path,
     m.cover_color, m.banner_url, m.banner_path, m.description,
     NULLIF(m.logo_url, ''), m.logo_path, m.tags, m.studios,
     (SELECT MAX(watched_at) FROM watch_state w WHERE w.anilist_id = m.anilist_id) AS last_watched,
     ae.status AS al_status";

// All three views join only active rewatch rows, keeping lifetime history local.
const WATCHED_COUNT: &str = "CASE WHEN ae.status = 'REPEATING' THEN ae.progress
    ELSE MAX(
        (SELECT COUNT(*) FROM watch_state w WHERE w.anilist_id = m.anilist_id
            AND w.ep_key NOT GLOB '*[^0-9]*' AND w.ep_key != ''),
        CASE WHEN ae.status = 'COMPLETED' THEN MAX(ae.progress, COALESCE(m.episodes, 1))
            ELSE COALESCE(ae.progress, 0) END)
    END";

fn map_media_card_row(
    r: &Row<'_>,
    owned_count: i64,
    added_at: i64,
    watched_count: i64,
    needs_review: bool,
    library_ids: Vec<i64>,
) -> rusqlite::Result<MediaCard> {
    let anilist_id: i64 = r.get(0)?;
    Ok(MediaCard {
        anilist_id,
        title_romaji: r.get(1)?,
        title_english: r.get(2)?,
        title_native: r.get(3)?,
        synonyms: json_list(r.get(4)?),
        format: r.get(5)?,
        status: r.get(6)?,
        episodes: r.get(7)?,
        season: r.get(8)?,
        season_year: r.get(9)?,
        genres: json_list(r.get(10)?),
        average_score: r.get(11)?,
        cover_url: r.get(12)?,
        cover_path: r.get(13)?,
        cover_color: r.get(14)?,
        banner_url: r.get(15)?,
        banner_path: r.get(16)?,
        description: r.get(17)?,
        logo_url: r.get(18)?,
        logo_path: r.get(19)?,
        tags: json_list(r.get(20)?),
        studios: json_list(r.get(21)?),
        last_watched_at: r.get(22)?,
        anilist_status: r.get(23)?,
        owned_count,
        watched_count,
        added_at,
        needs_review,
        library_ids,
        franchise_id: anilist_id,
        franchise_index: 0,
        franchise_size: 1,
    })
}

#[tauri::command]
pub async fn get_library(st: St<'_>, library_id: Option<i64>) -> CmdResult<Vec<MediaCard>> {
    library_cards(st.inner().clone(), library_id).await
}

async fn library_cards(st_arc: std::sync::Arc<AppState>, library_id: Option<i64>) -> CmdResult<Vec<MediaCard>> {
    tokio::task::spawn_blocking(move || -> CmdResult<Vec<MediaCard>> {
        let conn = st_arc.db_read();
        let connected = crate::anilist_sync::get_account(&conn).connected;
        let sql = format!(
            "SELECT {MEDIA_CARD_BASE_COLS},
                    COUNT(DISTINCT CASE WHEN f.ep_key NOT GLOB '*[^0-9]*' AND f.ep_key != '' THEN f.ep_key END) AS owned,
                    MIN(f.added_at) AS added,
                    MIN(CASE WHEN g.manual = 1 THEN 1.0 ELSE COALESCE(g.confidence, 1.0) END) AS conf,
                    GROUP_CONCAT(DISTINCT f.library_id) AS libs,
                    {WATCHED_COUNT} AS watched
             FROM media m
             JOIN local_files f ON f.anilist_id = m.anilist_id
             LEFT JOIN match_groups g ON g.id = f.group_id
             LEFT JOIN anilist_entries ae ON ae.anilist_id = m.anilist_id AND (ae.status != 'REPEATING' OR ?2)
             WHERE (?1 IS NULL OR f.library_id = ?1)
             GROUP BY m.anilist_id"
        );
        let mut stmt = conn.prepare(&sql).map_err(err)?;
        let franchises = franchise::load(&conn).map_err(err)?;
        let mut rows = stmt
            .query_map(params![library_id, connected], |r: &Row| {
                let owned: i64 = r.get(24)?;
                let added: i64 = r.get::<_, Option<i64>>(25)?.unwrap_or(0);
                let conf: f64 = r.get(26)?;
                let libs: Option<String> = r.get(27)?;
                let watched: i64 = r.get(28)?;
                let library_ids = libs
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|s| s.parse().ok())
                    .collect();
                map_media_card_row(
                    r,
                    owned,
                    added,
                    watched,
                    conf < matcher::REVIEW_THRESHOLD,
                    library_ids,
                )
            })
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;

        // Also surface shows with active qBittorrent downloads or AniList entries when viewing all
        if library_id.is_none() {
            let existing_ids: HashSet<i64> = rows.iter().map(|c| c.anilist_id).collect();
            let extra_sql = format!(
                "SELECT {MEDIA_CARD_BASE_COLS},
                        COALESCE((SELECT MAX(qd.added_at) FROM qbit_downloads qd WHERE qd.anilist_id = m.anilist_id), ae.updated_at, m.fetched_at) AS added,
                        {WATCHED_COUNT} AS watched
                 FROM media m
                 LEFT JOIN anilist_entries ae ON ae.anilist_id = m.anilist_id AND (ae.status != 'REPEATING' OR ?1)
                 WHERE EXISTS(SELECT 1 FROM qbit_downloads qd WHERE qd.anilist_id = m.anilist_id)
                    OR EXISTS(SELECT 1 FROM rss_subscriptions rs WHERE rs.anilist_id = m.anilist_id AND rs.enabled = 1)"
            );
            if let Ok(mut s_stmt) = conn.prepare(&extra_sql) {
                if let Ok(extra_iter) = s_stmt.query_map([connected], |r: &Row| {
                    let added = r.get::<_, Option<i64>>(24)?.unwrap_or(0);
                    let watched = r.get::<_, Option<i64>>(25)?.unwrap_or(0);
                    map_media_card_row(r, 0, added, watched, false, Vec::new())
                }) {
                    for card in extra_iter.flatten() {
                        if !existing_ids.contains(&card.anilist_id) {
                            rows.push(card);
                        }
                    }
                }
            }
        }

        for c in &mut rows {
            if let Some(p) = franchises.get(&c.anilist_id) {
                c.franchise_id = p.root;
                c.franchise_index = p.index;
                c.franchise_size = p.size;
            }
        }
        Ok(rows)
    })
    .await
    .map_err(err)?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnmatchedGroup {
    pub id: i64,
    pub library_id: i64,
    pub display_name: String,
    pub folder_path: Option<String>,
    pub title_guess: String,
    pub file_count: i64,
    pub confidence: Option<f64>,
    pub attempted: bool,
    pub sample_files: Vec<String>,
}

#[tauri::command]
pub async fn get_unmatched(st: St<'_>) -> CmdResult<Vec<UnmatchedGroup>> {
    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || -> CmdResult<Vec<UnmatchedGroup>> {
        let conn = st_arc.db_read();
        let mut stmt = conn
            .prepare(
                "SELECT g.id, g.library_id, g.display_name, g.folder_path, g.title_guess, COUNT(f.id), g.confidence, g.attempted
                 FROM match_groups g JOIN local_files f ON f.group_id = g.id
                 WHERE g.anilist_id IS NULL
                 GROUP BY g.id ORDER BY g.display_name COLLATE NOCASE",
            )
            .map_err(err)?;
        let mut groups: Vec<UnmatchedGroup> = stmt
            .query_map([], |r| {
                Ok(UnmatchedGroup {
                    id: r.get(0)?,
                    library_id: r.get(1)?,
                    display_name: r.get(2)?,
                    folder_path: r.get(3)?,
                    title_guess: r.get(4)?,
                    file_count: r.get(5)?,
                    confidence: r.get(6)?,
                    attempted: r.get::<_, i64>(7)? != 0,
                    sample_files: Vec::new(),
                })
            })
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;

        let mut sample_stmt = conn
            .prepare_cached("SELECT path FROM local_files WHERE group_id = ?1 ORDER BY path LIMIT 3")
            .map_err(err)?;
        for g in &mut groups {
            g.sample_files = sample_stmt
                .query_map([g.id], |r| r.get::<_, String>(0))
                .map_err(err)?
                .filter_map(|r| r.ok())
                .map(|p| {
                    std::path::Path::new(&p)
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or(p)
                })
                .collect();
        }
        Ok(groups)
    })
    .await
    .map_err(err)?
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileRef {
    pub id: i64,
    pub path: String,
    pub file_name: String,
    pub size: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRow {
    pub ep_key: String,
    pub number: i64,
    pub is_special: bool,
    pub title_en: Option<String>,
    pub title_ja: Option<String>,
    pub title_romaji: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime: Option<i64>,
    pub thumb_url: Option<String>,
    pub thumb_path: Option<String>,
    pub filler: bool,
    pub recap: bool,
    pub files: Vec<FileRef>,
    pub watched_at: Option<i64>,
    pub progress_pos: Option<f64>,
    pub progress_dur: Option<f64>,
    pub subtitles: Vec<crate::subtitles::LinkedSubtitle>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationCard {
    pub related_id: i64,
    pub relation_type: String,
    pub title: Option<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<i64>,
    pub season_year: Option<i64>,
    pub cover_url: Option<String>,
    pub cover_path: Option<String>,
    pub owned_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupRef {
    pub id: i64,
    pub display_name: String,
    pub folder_path: Option<String>,
    pub confidence: Option<f64>,
    pub manual: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FranchiseEntry {
    pub anilist_id: i64,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub title_native: Option<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub season: Option<String>,
    pub season_year: Option<i64>,
    pub episodes: Option<i64>,
    pub owned_count: i64,
    pub watched_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraFile {
    pub id: i64,
    pub path: String,
    pub file_name: String,
    pub title: String,
    pub kind: String,
    pub size: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterCard {
    pub character_id: i64,
    pub role: String,
    pub name_full: String,
    pub name_native: Option<String>,
    pub image_url: Option<String>,
    pub va_id: Option<i64>,
    pub va_name_full: Option<String>,
    pub va_name_native: Option<String>,
    pub va_image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffCard {
    pub staff_id: i64,
    pub role: String,
    pub name_full: String,
    pub name_native: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDetail {
    pub anilist_id: i64,
    pub id_mal: Option<i64>,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub title_native: Option<String>,
    pub synonyms: Vec<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<i64>,
    pub duration: Option<i64>,
    pub season: Option<String>,
    pub season_year: Option<u32>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub studios: Vec<String>,
    pub cover_url: Option<String>,
    pub cover_path: Option<String>,
    pub cover_color: Option<String>,
    pub banner_url: Option<String>,
    pub banner_path: Option<String>,
    pub logo_url: Option<String>,
    pub logo_path: Option<String>,
    pub average_score: Option<i64>,
    pub next_airing_episode: Option<i64>,
    pub next_airing_at: Option<i64>,
    pub episodes_source: Option<String>,
    pub episode_list: Vec<EpisodeRow>,
    pub relations: Vec<RelationCard>,
    pub extras: Vec<ExtraFile>,
    pub other_files: Vec<FileRef>,
    pub groups: Vec<GroupRef>,
    pub franchise: Vec<FranchiseEntry>,
    pub track_pref: Option<db::MediaTrackPref>,
    pub anilist_status: Option<String>,
    pub anilist_progress: Option<i64>,
    pub anilist_score: Option<f64>,
    pub characters: Vec<CharacterCard>,
    pub staff: Vec<StaffCard>,
    pub rss_subscription: Option<db::RssSubscriptionRow>,
}

fn file_ref(id: i64, path: String, size: i64) -> FileRef {
    let file_name = std::path::Path::new(&path)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone());
    FileRef {
        id,
        path,
        file_name,
        size,
    }
}

#[tauri::command]
pub async fn get_media_detail(app: AppHandle, st: St<'_>, anilist_id: i64) -> CmdResult<MediaDetail> {
    let st_check = st.inner().clone();
    let (has_any_row, has_full_media, has_episodes, has_credits) =
        tokio::task::spawn_blocking(move || {
            let conn = st_check.db_read();
            let any: bool = conn
                .query_row("SELECT EXISTS(SELECT 1 FROM media WHERE anilist_id = ?1)", [anilist_id], |r| r.get(0))
                .unwrap_or(false);
            let hm: bool = conn
                .query_row("SELECT EXISTS(SELECT 1 FROM media WHERE anilist_id = ?1 AND fetched_at > 0)", [anilist_id], |r| r.get(0))
                .unwrap_or(false);
            let he: bool = conn
                .query_row("SELECT EXISTS(SELECT 1 FROM episodes WHERE anilist_id = ?1)", [anilist_id], |r| r.get(0))
                .unwrap_or(false);
            let hc: bool = conn
                .query_row("SELECT EXISTS(SELECT 1 FROM media_characters WHERE anilist_id = ?1)", [anilist_id], |r| r.get(0))
                .unwrap_or(false);
            (any, hm, he, hc)
        })
        .await
        .map_err(err)?;

    if !has_any_row {
        crate::service::ensure_media(&st, anilist_id).await.map_err(err)?;
    }

    if !has_full_media || !has_episodes || !has_credits {
        let st_bg = st.inner().clone();
        let app_bg = app.clone();
        let need_media = has_any_row && !has_full_media;
        let need_eps = !has_episodes;
        let need_creds = !has_credits && has_full_media;
        tokio::spawn(async move {
            let mut changed = false;
            if need_media && crate::service::ensure_media(&st_bg, anilist_id).await.is_ok() {
                changed = true;
            }
            if need_eps && crate::service::ensure_episodes(&st_bg, anilist_id).await.is_ok() {
                changed = true;
            }
            if need_creds && crate::service::ensure_credits(&st_bg, anilist_id).await.is_ok() {
                changed = true;
            }
            if changed {
                let _ = app_bg.emit("library-changed", ());
            }
        });
    }

    let detail = load_detail(st.inner().clone(), anilist_id).await?;
    if detail.episode_list.iter().any(|e| !e.files.is_empty()) || !detail.extras.is_empty() {
        crate::player::warm_standby_delayed(app, st.inner().clone(), 300);
    }
    Ok(detail)
}

async fn load_detail(st_arc: std::sync::Arc<AppState>, anilist_id: i64) -> CmdResult<MediaDetail> {
    tokio::task::spawn_blocking(move || -> CmdResult<MediaDetail> {
        let has_remote_entry: bool = st_arc
            .db_read()
            .query_row("SELECT EXISTS(SELECT 1 FROM anilist_entries WHERE anilist_id = ?1)", [anilist_id], |r| r.get(0))
            .unwrap_or(false);
        if has_remote_entry {
            crate::anilist_sync::reconcile_media_entry(&st_arc.db(), anilist_id, None);
        }

        let conn = st_arc.db_read();
        let mut d = conn
            .query_row(
                "SELECT anilist_id, id_mal, title_romaji, title_english, title_native, synonyms, format, status, episodes,
                        duration, season, season_year, start_date, end_date, description, genres, tags, studios, cover_url,
                        cover_path, cover_color, banner_url, banner_path, average_score, next_airing_episode, next_airing_at,
                        episodes_source, NULLIF(logo_url, ''), logo_path
                 FROM media WHERE anilist_id = ?1",
                [anilist_id],
                |r| {
                    Ok(MediaDetail {
                        anilist_id: r.get(0)?,
                        id_mal: r.get(1)?,
                        title_romaji: r.get(2)?,
                        title_english: r.get(3)?,
                        title_native: r.get(4)?,
                        synonyms: json_list(r.get(5)?),
                        format: r.get(6)?,
                        status: r.get(7)?,
                        episodes: r.get(8)?,
                        duration: r.get(9)?,
                        season: r.get(10)?,
                        season_year: r.get(11)?,
                        start_date: r.get(12)?,
                        end_date: r.get(13)?,
                        description: r.get(14)?,
                        genres: json_list(r.get(15)?),
                        tags: json_list(r.get(16)?),
                        studios: json_list(r.get(17)?),
                        cover_url: r.get(18)?,
                        cover_path: r.get(19)?,
                        cover_color: r.get(20)?,
                        banner_url: r.get(21)?,
                        banner_path: r.get(22)?,
                        average_score: r.get(23)?,
                        next_airing_episode: r.get(24)?,
                        next_airing_at: r.get(25)?,
                        episodes_source: r.get(26)?,
                        logo_url: r.get(27)?,
                        logo_path: r.get(28)?,
                        episode_list: Vec::new(),
                        relations: Vec::new(),
                        extras: Vec::new(),
                        other_files: Vec::new(),
                        groups: Vec::new(),
                        franchise: Vec::new(),
                        track_pref: None,
                        anilist_status: None,
                        anilist_progress: None,
                        anilist_score: None,
                        characters: Vec::new(),
                        staff: Vec::new(),
                        rss_subscription: None,
                    })
                },
            )
            .map_err(err)?;

        let mut files_by_key: HashMap<String, Vec<FileRef>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT id, path, size, ep_key, special_hint, parsed FROM local_files WHERE anilist_id = ?1 ORDER BY path")
                .map_err(err)?;
            let rows = stmt
                .query_map([anilist_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                })
                .map_err(err)?;
            for row in rows.flatten() {
                let (id, path, size, key, special_hint, parsed_str) = row;
                let is_extra = special_hint.as_deref() == Some("extra") || parsed_str.contains("\"extra\":true");
                if is_extra {
                    let file_name = std::path::Path::new(&path)
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.clone());
                    let (kind, title) = parser::classify_extra(&file_name);
                    let kind_str = match kind {
                        parser::ExtraKind::Opening => "opening",
                        parser::ExtraKind::Ending => "ending",
                        parser::ExtraKind::Trailer => "trailer",
                        parser::ExtraKind::Pv => "pv",
                        parser::ExtraKind::Bonus => "bonus",
                        parser::ExtraKind::Other => "other",
                    };
                    d.extras.push(ExtraFile {
                        id,
                        path,
                        file_name,
                        title,
                        kind: kind_str.to_string(),
                        size,
                    });
                } else {
                    match key {
                        Some(k) => files_by_key.entry(k).or_default().push(file_ref(id, path, size)),
                        None => d.other_files.push(file_ref(id, path, size)),
                    }
                }
            }
            d.extras.sort_by(|a, b| {
                let order = |k: &str| match k {
                    "opening" => 1,
                    "ending" => 2,
                    "trailer" => 3,
                    "pv" => 4,
                    "bonus" => 5,
                    _ => 6,
                };
                order(&a.kind).cmp(&order(&b.kind)).then_with(|| a.title.cmp(&b.title))
            });
        }

        let mut watched: HashMap<String, i64> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT ep_key, watched_at FROM watch_state WHERE anilist_id = ?1")
                .map_err(err)?;
            for row in stmt.query_map([anilist_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map_err(err)?.flatten() {
                watched.insert(row.0, row.1);
            }
        }
        let mut progress: HashMap<String, (f64, f64)> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT ep_key, position, duration FROM watch_progress WHERE anilist_id = ?1")
                .map_err(err)?;
            for row in stmt
                .query_map([anilist_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?)))
                .map_err(err)?
                .flatten()
            {
                progress.insert(row.0, (row.1, row.2));
            }
        }

        {
            let mut stmt = conn
                .prepare(
                    "SELECT ep_key, number, is_special, title_en, title_ja, title_romaji, overview, air_date, runtime,
                            thumb_url, thumb_path, filler, recap
                     FROM episodes WHERE anilist_id = ?1",
                )
                .map_err(err)?;
            let rows = stmt
                .query_map([anilist_id], |r| {
                    Ok(EpisodeRow {
                        ep_key: r.get(0)?,
                        number: r.get(1)?,
                        is_special: r.get::<_, i64>(2)? != 0,
                        title_en: r.get(3)?,
                        title_ja: r.get(4)?,
                        title_romaji: r.get(5)?,
                        overview: r.get(6)?,
                        air_date: r.get(7)?,
                        runtime: r.get(8)?,
                        thumb_url: r.get(9)?,
                        thumb_path: r.get(10)?,
                        filler: r.get::<_, i64>(11)? != 0,
                        recap: r.get::<_, i64>(12)? != 0,
                        files: Vec::new(),
                        watched_at: None,
                        subtitles: Vec::new(),
                        progress_pos: None,
                        progress_dur: None,
                    })
                })
                .map_err(err)?;
            d.episode_list.extend(rows.flatten());
        }

        let known: HashSet<String> = d.episode_list.iter().map(|e| e.ep_key.clone()).collect();
        for key in files_by_key.keys() {
            if !known.contains(key) {
                let is_special = key.starts_with('S') || key.contains('.');
                let number = key.trim_start_matches('S').split('.').next().and_then(|n| n.parse().ok()).unwrap_or(0);
                d.episode_list.push(EpisodeRow {
                    ep_key: key.clone(),
                    number,
                    is_special,
                    title_en: None,
                    title_ja: None,
                    title_romaji: None,
                    overview: None,
                    air_date: None,
                    runtime: None,
                    thumb_url: None,
                    thumb_path: None,
                    filler: false,
                    recap: false,
                    files: Vec::new(),
                    watched_at: None,
                    subtitles: Vec::new(),
                    progress_pos: None,
                    progress_dur: None,
                });
            }
        }
        for e in &mut d.episode_list {
            e.files = files_by_key.remove(&e.ep_key).unwrap_or_default();
            e.watched_at = watched.get(&e.ep_key).copied();
            if let Some((p, dur)) = progress.get(&e.ep_key) {
                e.progress_pos = Some(*p);
                e.progress_dur = Some(*dur);
            }
        }
        d.episode_list.retain(|e| {
            !e.is_special || !e.files.is_empty() || e.title_en.is_some() || e.title_ja.is_some()
        });
        let max_watched_ep: i64 = watched
            .keys()
            .filter(|k| !k.starts_with('S') && !k.starts_with("extra:"))
            .filter_map(|k| k.parse::<i64>().ok())
            .max()
            .unwrap_or(0);
        let has_any_regular = d.episode_list.iter().any(|e| !e.is_special);
        let expected_regular = d
            .episodes
            .or_else(|| d.next_airing_episode.map(|n| (n - 1).max(1)))
            .unwrap_or(if d.format.as_deref() == Some("MOVIE") {
                1
            } else if has_any_regular {
                0
            } else {
                12
            })
            .max(max_watched_ep)
            .clamp(0, 2000);
        if expected_regular > 0 {
            let existing_regular: HashSet<i64> = d
                .episode_list
                .iter()
                .filter(|e| !e.is_special)
                .map(|e| e.number)
                .collect();
            for n in 1..=expected_regular {
                if !existing_regular.contains(&n) {
                    let key = n.to_string();
                    let (progress_pos, progress_dur) = progress
                        .get(&key)
                        .map(|(p, dur)| (Some(*p), Some(*dur)))
                        .unwrap_or((None, None));
                    d.episode_list.push(EpisodeRow {
                        ep_key: key.clone(),
                        number: n,
                        is_special: false,
                        title_en: None,
                        title_ja: None,
                        title_romaji: None,
                        overview: None,
                        air_date: None,
                        runtime: d.duration,
                        thumb_url: None,
                        thumb_path: None,
                        filler: false,
                        recap: false,
                        files: Vec::new(),
                        watched_at: watched.get(&key).copied(),
                        progress_pos,
                        progress_dur,
                        subtitles: Vec::new(),
                    });
                }
            }
        }
        d.episode_list.sort_by(|a, b| {
            let num = |k: &str| k.trim_start_matches('S').parse::<f64>().unwrap_or(f64::INFINITY);
            a.is_special
                .cmp(&b.is_special)
                .then(a.number.cmp(&b.number))
                .then_with(|| num(&a.ep_key).total_cmp(&num(&b.ep_key)))
                .then_with(|| a.ep_key.cmp(&b.ep_key))
        });
        {
            let mut subs_by_ep: HashMap<String, Vec<crate::subtitles::LinkedSubtitle>> = HashMap::new();
            for s in crate::subtitles::list_linked_subtitles(&conn, anilist_id).unwrap_or_default() {
                subs_by_ep.entry(s.ep_key.clone()).or_default().push(s);
            }
            for e in &mut d.episode_list {
                if let Some(subs) = subs_by_ep.remove(&e.ep_key) {
                    e.subtitles = subs;
                } else if let Some(first_vid) = e.files.first() {
                    // Surface any sibling `.ja.srt`/`.ja.ass` sidecar on disk even before DB link
                    if let Some(sc) = crate::subtitles::discover_existing_ja_sidecar(std::path::Path::new(&first_vid.path)) {
                        let file_name = sc.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                        let path = sc.to_string_lossy().to_string();
                        e.subtitles.push(crate::subtitles::LinkedSubtitle {
                            id: 0,
                            anilist_id,
                            ep_key: e.ep_key.clone(),
                            path,
                            file_name,
                            lang: "ja".into(),
                            cc: false,
                            source: "sidecar".into(),
                            retimed: true,
                            offset_ms: None,
                            exists: true,
                        });
                    }
                }
            }
        }

        // Relations
        {
            let mut stmt = conn
                .prepare(
                    "SELECT r.related_id, r.relation_type, COALESCE(m.title_english, m.title_romaji, r.title), r.format, r.status,
                            r.episodes, r.season_year, r.cover_url, m.cover_path,
                            (SELECT COUNT(*) FROM local_files f WHERE f.anilist_id = r.related_id)
                     FROM media_relations r LEFT JOIN media m ON m.anilist_id = r.related_id
                     WHERE r.anilist_id = ?1 AND COALESCE(r.media_type, 'ANIME') = 'ANIME'",
                )
                .map_err(err)?;
            let rows = stmt
                .query_map([anilist_id], |r| {
                    Ok(RelationCard {
                        related_id: r.get(0)?,
                        relation_type: r.get(1)?,
                        title: r.get(2)?,
                        format: r.get(3)?,
                        status: r.get(4)?,
                        episodes: r.get(5)?,
                        season_year: r.get(6)?,
                        cover_url: r.get(7)?,
                        cover_path: r.get(8)?,
                        owned_count: r.get(9)?,
                    })
                })
                .map_err(err)?;
            let order = |t: &str| match t {
                "PREQUEL" => 0,
                "SEQUEL" => 1,
                "PARENT" => 2,
                "SIDE_STORY" => 3,
                "SPIN_OFF" => 4,
                "ALTERNATIVE" => 5,
                "SUMMARY" => 6,
                _ => 9,
            };
            let mut rels: Vec<RelationCard> = rows.flatten().filter(|r| r.relation_type != "CHARACTER").collect();
            rels.sort_by(|a, b| order(&a.relation_type).cmp(&order(&b.relation_type)).then(a.season_year.cmp(&b.season_year)));
            d.relations = rels;
        }

        // Match groups
        {
            let mut stmt = conn
                .prepare(
                    "SELECT DISTINCT g.id, g.display_name, g.folder_path, g.confidence, g.manual
                     FROM match_groups g JOIN local_files f ON f.group_id = g.id WHERE f.anilist_id = ?1",
                )
                .map_err(err)?;
            d.groups = stmt
                .query_map([anilist_id], |r| {
                    Ok(GroupRef {
                        id: r.get(0)?,
                        display_name: r.get(1)?,
                        folder_path: r.get(2)?,
                        confidence: r.get(3)?,
                        manual: r.get::<_, i64>(4)? != 0,
                    })
                })
                .map_err(err)?
                .flatten()
                .collect();
        }

        // Franchise entries
        {
            let franchises = franchise::load(&conn).map_err(err)?;
            if let Some(me) = franchises.get(&anilist_id).filter(|p| p.size > 1) {
                let mut members: Vec<(usize, i64)> = franchises
                    .iter()
                    .filter(|(_, p)| p.root == me.root)
                    .map(|(id, p)| (p.index, *id))
                    .collect();
                members.sort();
                let connected = crate::anilist_sync::get_account(&conn).connected;
            let sql = format!(
                "SELECT m.anilist_id, m.title_romaji, m.title_english, m.title_native, m.format, m.status, m.season,
                                m.season_year, m.episodes,
                                (SELECT COUNT(DISTINCT f.ep_key) FROM local_files f
                                  WHERE f.anilist_id = m.anilist_id AND f.ep_key NOT GLOB '*[^0-9]*' AND f.ep_key != ''),
                                {WATCHED_COUNT}
                     FROM media m LEFT JOIN anilist_entries ae ON ae.anilist_id = m.anilist_id
                       AND (ae.status != 'REPEATING' OR ?2)
                     WHERE m.anilist_id = ?1"
            );
            let mut stmt = conn.prepare(&sql)
                .map_err(err)?;
                for (_, id) in members {
                    let entry = stmt
                        .query_row(params![id, connected], |r| {
                            Ok(FranchiseEntry {
                                anilist_id: r.get(0)?,
                                title_romaji: r.get(1)?,
                                title_english: r.get(2)?,
                                title_native: r.get(3)?,
                                format: r.get(4)?,
                                status: r.get(5)?,
                                season: r.get(6)?,
                                season_year: r.get(7)?,
                                episodes: r.get(8)?,
                                owned_count: r.get(9)?,
                                watched_count: r.get(10)?,
                            })
                        })
                        .optional()
                        .map_err(err)?;
                    d.franchise.extend(entry);
                }
            }
        }

        d.track_pref = db::get_media_track_pref(&conn, anilist_id).map_err(err)?;
        d.rss_subscription = conn
            .query_row(
                "SELECT anilist_id, library_id, target_folder, query_term, release_group, resolution, exclude_dub, last_episode_queued, enabled, updated_at
                 FROM rss_subscriptions WHERE anilist_id = ?1",
                [anilist_id],
                |r| {
                    Ok(db::RssSubscriptionRow {
                        anilist_id: r.get(0)?,
                        library_id: r.get(1)?,
                        target_folder: r.get(2)?,
                        query_term: r.get(3)?,
                        release_group: r.get(4)?,
                        resolution: r.get::<_, Option<String>>(5)?.unwrap_or_else(|| "1080p".into()),
                        exclude_dub: r.get::<_, i64>(6)? != 0,
                        last_episode_queued: r.get(7)?,
                        enabled: r.get::<_, i64>(8)? != 0,
                        updated_at: r.get(9)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten();

        if let Some(rem) = crate::anilist_sync::get_remote_entry(&conn, anilist_id)
            .filter(|entry| entry.status != "REPEATING" || crate::anilist_sync::get_account(&conn).connected)
        {
            d.anilist_status = Some(rem.status);
            d.anilist_progress = Some(rem.progress);
            d.anilist_score = rem.score;
        }

        if let Ok(mut stmt) = conn.prepare(
            "SELECT character_id, role, name_full, name_native, image_url,
                    va_id, va_name_full, va_name_native, va_image_url
             FROM media_characters WHERE anilist_id = ?1 ORDER BY sort_order, character_id",
        ) {
            if let Ok(rows) = stmt.query_map([anilist_id], |r| {
                Ok(CharacterCard {
                    character_id: r.get(0)?,
                    role: r.get(1)?,
                    name_full: r.get(2)?,
                    name_native: r.get(3)?,
                    image_url: r.get(4)?,
                    va_id: r.get(5)?,
                    va_name_full: r.get(6)?,
                    va_name_native: r.get(7)?,
                    va_image_url: r.get(8)?,
                })
            }) {
                d.characters = rows.flatten().collect();
            }
        }
        if let Ok(mut stmt) = conn.prepare(
            "SELECT staff_id, role, name_full, name_native, image_url
             FROM media_staff WHERE anilist_id = ?1 ORDER BY sort_order, staff_id",
        ) {
            if let Ok(rows) = stmt.query_map([anilist_id], |r| {
                Ok(StaffCard {
                    staff_id: r.get(0)?,
                    role: r.get(1)?,
                    name_full: r.get(2)?,
                    name_native: r.get(3)?,
                    image_url: r.get(4)?,
                })
            }) {
                d.staff = rows.flatten().collect();
            }
        }

        Ok(d)
    })
    .await
    .map_err(err)?
}

// Return whether this is a first completion for lifetime statistics.
fn record_manual_completion(
    tx: &rusqlite::Transaction<'_>, id: i64, key: &str, ms: i64,
) -> rusqlite::Result<bool> {
    let inserted = tx.execute(
        "INSERT OR IGNORE INTO watch_state (anilist_id, ep_key, watched_at, watched_at_ms)
         VALUES (?1, ?2, ?3 / 1000, ?3)", params![id, key, ms],
    )?;
    if inserted == 0 {
        tx.execute(
            "UPDATE watch_state SET watched_at = ?3 / 1000, watched_at_ms = ?3
             WHERE anilist_id = ?1 AND ep_key = ?2
               AND COALESCE(watched_at_ms, watched_at * 1000) < ?3",
            params![id, key, ms],
        )?;
    }
    Ok(inserted > 0)
}

#[test]
fn manually_finishing_a_rewatch_advances_sync_clock_once_per_completion() {
    let mut db = rusqlite::Connection::open_in_memory().unwrap();
    crate::db::migrate_for_tests(&db).unwrap();
    let tx = db.transaction().unwrap();
    assert!(record_manual_completion(&tx, 1, "4", 1001).unwrap());
    assert!(!record_manual_completion(&tx, 1, "4", 1999).unwrap());
    let clock: i64 = tx.query_row("SELECT watched_at_ms FROM watch_state", [], |r| r.get(0)).unwrap();
    assert_eq!(clock, 1999);
}

#[tauri::command]
pub async fn set_watched(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    ep_keys: Vec<String>,
    watched: bool,
) -> CmdResult<()> {
    let mut conn = st.db();
    let tx = conn.transaction().map_err(err)?;
    let mut newly_completed = 0i64;
    let regular = ep_keys
        .iter()
        .filter_map(|k| crate::anilist_sync::scrobble_episode_number(k))
        .max();
    for key in ep_keys {
        if watched {
            let first = record_manual_completion(&tx, anilist_id, &key, chrono::Utc::now().timestamp_millis())
                .map_err(err)?;
            if first && !key.starts_with("extra:") {
                newly_completed += 1;
            }
        } else {
            tx.execute(
                "DELETE FROM watch_state WHERE anilist_id = ?1 AND ep_key = ?2",
                params![anilist_id, key],
            )
            .map_err(err)?;
        }
        tx.execute(
            "DELETE FROM watch_progress WHERE anilist_id = ?1 AND ep_key = ?2",
            params![anilist_id, key],
        )
        .map_err(err)?;
    }
    if newly_completed > 0 {
        let _ = tx.execute(
            "INSERT INTO immersion_daily (day_key, active_seconds, lookup_count, words_tracked, episodes_completed)
             VALUES (?1, 0, 0, 0, ?2)
             ON CONFLICT(day_key) DO UPDATE SET episodes_completed = episodes_completed + ?2",
            params![db::today_day_key(), newly_completed],
        );
    }
    tx.commit().map_err(err)?;
    drop(conn);
    if watched && regular.is_some() {
        crate::anilist_sync::on_episode_watched(&app, &st, anilist_id, regular);
    } else if !watched && regular.is_some() {
        crate::anilist_sync::on_episode_unwatched(&app, &st, anilist_id);
    }
    let _ = app.emit("library-changed", ());
    crate::backup::mark_dirty();
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub anilist_id: i64,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub title_native: Option<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<i64>,
    pub season_year: Option<i64>,
    pub cover_url: Option<String>,
}

#[tauri::command]
pub async fn search_anilist(st: St<'_>, query: String) -> CmdResult<Vec<SearchResult>> {
    let res = st.providers.anilist_search(&query, 15).await.map_err(err)?;
    Ok(res
        .into_iter()
        .map(|m| SearchResult {
            anilist_id: m.id,
            title_romaji: m.title.romaji,
            title_english: m.title.english,
            title_native: m.title.native,
            format: m.format,
            status: m.status,
            episodes: m.episodes,
            season_year: m.season_year,
            cover_url: m.cover_image.and_then(|c| c.large),
        })
        .collect())
}

#[tauri::command]
pub async fn fix_match(
    app: AppHandle,
    st: St<'_>,
    new_anilist_id: i64,
    group_id: Option<i64>,
    from_anilist_id: Option<i64>,
) -> CmdResult<()> {
    let m = st.providers.anilist_media(new_anilist_id).await.map_err(err)?;
    {
        let conn = st.db();
        store::upsert_media(&conn, &m).map_err(err)?;
        let groups: Vec<i64> = if let Some(g) = group_id {
            vec![g]
        } else if let Some(from) = from_anilist_id {
            let mut stmt = conn
                .prepare("SELECT DISTINCT group_id FROM local_files WHERE anilist_id = ?1 AND group_id IS NOT NULL")
                .map_err(err)?;
            let found: Vec<i64> = stmt.query_map([from], |r| r.get(0)).map_err(err)?.flatten().collect();
            found
        } else {
            return Err("nothing to fix".into());
        };
        for g in groups {
            conn.execute(
                "UPDATE match_groups SET anilist_id = ?2, confidence = 1.0, manual = 1, attempted = 1 WHERE id = ?1",
                params![g, new_anilist_id],
            )
            .map_err(err)?;
            conn.execute(
                "UPDATE local_files SET anilist_id = NULL, ep_key = NULL WHERE group_id = ?1",
                [g],
            )
            .map_err(err)?;
        }
    }
    let _ = app.emit("library-changed", ());
    crate::backup::mark_dirty();
    scan::spawn_scan(app, st.inner().clone(), None);
    Ok(())
}

#[tauri::command]
pub async fn refresh_media(app: AppHandle, st: St<'_>, anilist_id: i64) -> CmdResult<()> {
    let token = {
        let conn = st.db();
        db::get_setting(&conn, "anilist.token")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
    };
    let m = st
        .providers
        .anilist_media_authed(anilist_id, token.as_deref())
        .await
        .map_err(err)?;
    store::upsert_media(&st.db(), &m).map_err(err)?;
    let lite = db::media_lite(&st.db(), anilist_id)
        .map_err(err)?
        .ok_or("missing media")?;
    crate::service::fetch_episodes(&st, &lite).await.map_err(err)?;
    let _ = app.emit("library-changed", ());
    scan::spawn_scan(app, st.inner().clone(), None);
    Ok(())
}

fn known_file(st: &AppState, path: &str) -> CmdResult<()> {
    let ok: Option<i64> = st
        .db_read()
        .query_row("SELECT id FROM local_files WHERE path = ?1", [path], |r| r.get(0))
        .optional()
        .map_err(err)?;
    ok.map(|_| ()).ok_or_else(|| "unknown file".to_string())
}

#[tauri::command]
pub async fn open_file(app: AppHandle, st: St<'_>, path: String) -> CmdResult<()> {
    known_file(&st, &path)?;
    let p_obj = std::path::Path::new(&path);
    if !parser::is_video_file(p_obj) {
        return Err("Refusing to open non-video file".into());
    }
    let (anilist_id, ep_key) = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT COALESCE(anilist_id, 0), COALESCE(ep_key, 'extra') FROM local_files WHERE path = ?1 LIMIT 1",
            [&path],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .unwrap_or((0, "extra".to_string()))
    };
    player::play(
        app,
        st.inner().clone(),
        player::Ep {
            anilist_id,
            ep_key,
            path,
        },
    )
    .map_err(err)
}

#[tauri::command]
pub async fn reveal_file(st: St<'_>, path: String) -> CmdResult<()> {
    known_file(&st, &path)?;
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(err)
}

#[tauri::command]
pub async fn detect_players() -> Vec<player::Detected> {
    tauri::async_runtime::spawn_blocking(player::detect_all)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn play_episode(
    app: AppHandle,
    st: St<'_>,
    anilist_id: i64,
    ep_key: String,
    path: String,
    start_sec: Option<f64>,
) -> CmdResult<()> {
    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || -> CmdResult<()> {
        known_file(&st_arc, &path)?;
        player::play_from(
            app,
            st_arc,
            player::Ep {
                anilist_id,
                ep_key,
                path,
            },
            start_sec,
        )
        .map_err(|e| {
            crate::klog!("[kyomi] play failed: {e:#}");
            err(e)
        })
    })
    .await
    .map_err(|e| format!("play task join error: {e}"))?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpNextItem {
    pub anilist_id: i64,
    pub ep_key: String,
    pub number: i64,
    pub path: String,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub title_native: Option<String>,
    pub format: Option<String>,
    pub episodes: Option<i64>,
    pub cover_url: Option<String>,
    pub cover_path: Option<String>,
    pub cover_color: Option<String>,
    pub banner_url: Option<String>,
    pub banner_path: Option<String>,
    pub logo_url: Option<String>,
    pub logo_path: Option<String>,
    pub episode_title: Option<String>,
    pub thumb_url: Option<String>,
    pub thumb_path: Option<String>,
    pub runtime: Option<i64>,
    pub position: f64,
    pub duration: f64,
    pub owned_count: i64,
    pub watched_count: i64,
    pub at: i64,
    pub new_count: i64,
}

fn up_next_item(conn: &rusqlite::Connection, ep: &player::Ep, at: i64) -> Option<UpNextItem> {
    let (pos, dur) = player::saved_progress(conn, ep.anilist_id, &ep.ep_key).unwrap_or((0.0, 0.0));
    conn.query_row(
        "SELECT m.title_romaji, m.title_english, m.title_native, m.format, m.episodes, m.cover_url, m.cover_path,
                m.cover_color, m.banner_url, m.banner_path,
                COALESCE(e.title_en, e.title_romaji, e.title_ja), e.thumb_url, e.thumb_path, e.runtime,
                (SELECT COUNT(DISTINCT f.ep_key) FROM local_files f WHERE f.anilist_id = m.anilist_id AND f.ep_key NOT GLOB '*[^0-9]*' AND f.ep_key != ''),
                COALESCE((SELECT progress FROM anilist_entries WHERE anilist_id = m.anilist_id AND status = 'REPEATING'
                    AND EXISTS (SELECT 1 FROM settings WHERE key = 'anilist.token' AND trim(value) != '')),
                    (SELECT COUNT(*) FROM watch_state w WHERE w.anilist_id = m.anilist_id AND w.ep_key NOT GLOB '*[^0-9]*' AND w.ep_key != '')),
                NULLIF(m.logo_url, ''), m.logo_path
         FROM media m LEFT JOIN episodes e ON e.anilist_id = m.anilist_id AND e.ep_key = ?2
         WHERE m.anilist_id = ?1",
        params![ep.anilist_id, ep.ep_key],
        |r| {
            Ok(UpNextItem {
                anilist_id: ep.anilist_id,
                ep_key: ep.ep_key.clone(),
                number: ep.ep_key.trim_start_matches('S').split('.').next().and_then(|n| n.parse().ok()).unwrap_or(0),
                path: ep.path.clone(),
                title_romaji: r.get(0)?,
                title_english: r.get(1)?,
                title_native: r.get(2)?,
                format: r.get(3)?,
                episodes: r.get(4)?,
                cover_url: r.get(5)?,
                cover_path: r.get(6)?,
                cover_color: r.get(7)?,
                banner_url: r.get(8)?,
                banner_path: r.get(9)?,
                episode_title: r.get(10)?,
                thumb_url: r.get(11)?,
                thumb_path: r.get(12)?,
                runtime: r.get(13)?,
                position: pos,
                duration: dur,
                owned_count: r.get(14)?,
                watched_count: r.get(15)?,
                logo_url: r.get(16)?,
                logo_path: r.get(17)?,
                at,
                new_count: 0,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

// A rewatch has its own cursor. Never skip ahead based on lifetime watch history.
enum RewatchNext {
    Inactive,
    Active(Option<player::Ep>),
}

fn rewatch_next(conn: &rusqlite::Connection, id: i64) -> rusqlite::Result<RewatchNext> {
    conn.query_row(
        "SELECT CAST(a.progress + 1 AS TEXT), f.path FROM anilist_entries a
         LEFT JOIN local_files f ON f.anilist_id = a.anilist_id
           AND f.ep_key = CAST(a.progress + 1 AS TEXT)
         WHERE a.anilist_id = ?1 AND a.status = 'REPEATING'
         ORDER BY f.path LIMIT 1",
        [id],
        |r| {
            let ep_key = r.get(0)?;
            let path: Option<String> = r.get(1)?;
            Ok(RewatchNext::Active(path.map(|path| player::Ep {
                anilist_id: id,
                ep_key,
                path,
            })))
        },
    )
    .optional()
    .map(|row| row.unwrap_or(RewatchNext::Inactive))
}

#[test]
fn rewatch_uses_current_run_not_lifetime_history() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE local_files(anilist_id, ep_key, path);
        CREATE TABLE anilist_entries(anilist_id, status, progress);
        CREATE TABLE watch_state(anilist_id, ep_key);
        INSERT INTO watch_state VALUES(1,'4'),(1,'24');
        INSERT INTO local_files VALUES(1,'3.5','recap'),(1,'4','next'),(1,'24','last');
        INSERT INTO anilist_entries VALUES(1,'REPEATING',3);").unwrap();
    assert!(matches!(rewatch_next(&db, 1).unwrap(), RewatchNext::Active(Some(ep)) if ep.path == "next"));
    db.execute("UPDATE local_files SET ep_key='5' WHERE ep_key='4'", []).unwrap();
    assert!(matches!(rewatch_next(&db, 1).unwrap(), RewatchNext::Active(None)));
    db.execute("UPDATE anilist_entries SET status='CURRENT'", []).unwrap();
    assert!(matches!(rewatch_next(&db, 1).unwrap(), RewatchNext::Inactive));
}

fn is_watched(conn: &rusqlite::Connection, ep: &player::Ep) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM watch_state WHERE anilist_id = ?1 AND ep_key = ?2)",
        params![ep.anilist_id, ep.ep_key],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

#[tauri::command]
pub async fn get_up_next(st: St<'_>, limit: Option<usize>) -> CmdResult<Vec<UpNextItem>> {
    let limit = limit.unwrap_or(6);
    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || -> CmdResult<Vec<UpNextItem>> {
        let conn = st_arc.db_read();
        collect_up_next(&conn, limit)
    })
    .await
    .map_err(err)?
}

fn collect_up_next(conn: &rusqlite::Connection, limit: usize) -> CmdResult<Vec<UpNextItem>> {
    let connected = crate::anilist_sync::get_account(conn).connected;
    let mut stmt = conn
        .prepare(
            "SELECT anilist_id, MAX(t) AS last FROM (
                SELECT anilist_id, watched_at AS t FROM watch_state
                UNION ALL SELECT anilist_id, updated_at AS t FROM watch_progress
                UNION ALL SELECT anilist_id, updated_at AS t FROM anilist_entries WHERE status = 'REPEATING' AND ?1
             ) GROUP BY anilist_id ORDER BY last DESC LIMIT 60",
        )
        .map_err(err)?;
    let active: Vec<(i64, i64)> = stmt
        .query_map([connected], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?
        .flatten()
        .collect();
    let franchises = franchise::load(conn).map_err(err)?;
    let root = |id: i64| franchises.get(&id).map(|p| p.root).unwrap_or(id);

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (id, at) in active {
        if out.len() >= limit {
            break;
        }
        if seen.contains(&root(id)) {
            continue;
        }
        // Match computeNextUp even if a later episode has a saved position.
        if connected {
            if let RewatchNext::Active(next) = rewatch_next(conn, id).map_err(err)? {
                if let Some(item) = next.and_then(|e| up_next_item(conn, &e, at)) {
                    seen.insert(root(id));
                    out.push(item);
                }
                continue;
            }
        }
        let partial: Option<player::Ep> = conn
            .query_row(
                "SELECT p.ep_key, f.path FROM watch_progress p
                 JOIN local_files f ON f.anilist_id = p.anilist_id AND f.ep_key = p.ep_key
                 LEFT JOIN watch_state w ON w.anilist_id = p.anilist_id AND w.ep_key = p.ep_key
                 WHERE p.anilist_id = ?1
                   AND (w.ep_key IS NULL OR COALESCE(p.updated_at_ms, p.updated_at * 1000) > COALESCE(w.watched_at_ms, w.watched_at * 1000))
                 ORDER BY COALESCE(p.updated_at_ms, p.updated_at * 1000) DESC, f.path LIMIT 1",
                [id],
                |r| {
                    Ok(player::Ep {
                        anilist_id: id,
                        ep_key: r.get(0)?,
                        path: r.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(err)?;
        let ep = match partial {
            Some(e) => Some(e),
            None => {
                let last: Option<String> = conn
                    .query_row(
                        "SELECT ep_key FROM watch_state WHERE anilist_id = ?1 AND ep_key NOT GLOB '*[^0-9]*' AND ep_key != ''
                         ORDER BY CAST(ep_key AS INTEGER) DESC LIMIT 1",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(err)?;
                let mut cur = player::Ep {
                    anilist_id: id,
                    ep_key: last.unwrap_or_else(|| "0".into()),
                    path: String::new(),
                };
                let mut found = None;
                for _ in 0..500 {
                    match player::next_episode_with_franchises(conn, &cur, &franchises) {
                        Some(n) if is_watched(conn, &n) => cur = n,
                        Some(n) => {
                            found = Some(n);
                            break;
                        }
                        None => break,
                    }
                }
                found
            }
        };
        if let Some(item) = ep.and_then(|e| up_next_item(conn, &e, at)) {
            seen.insert(root(id));
            out.push(item);
        }
    }
    Ok(out)
}

#[tokio::test]
async fn disconnect_restores_history_on_cards_detail_and_franchise_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let db = db::open(&dir.path().join("kyomi.db")).unwrap();
    db.execute_batch("INSERT INTO settings VALUES('anilist.token','test'),('anilist.user_id','7');
        INSERT INTO libraries(id,name,created_at) VALUES(1,'test',0);
        INSERT INTO media(anilist_id,format,season_year,fetched_at) VALUES(1,'TV',2021,0),(2,'TV',2022,0);
        INSERT INTO media_relations(anilist_id,related_id,relation_type,format,media_type)
            VALUES(1,2,'SEQUEL','TV','ANIME');
        INSERT INTO local_files(library_id,path,size,mtime,parsed,anilist_id,ep_key,added_at)
            VALUES(1,'first',1,0,'{}',1,'1',0),(1,'second',1,0,'{}',2,'1',0);
        INSERT INTO anilist_entries(anilist_id,status,progress,updated_at) VALUES(1,'REPEATING',1,30);
        INSERT INTO watch_state(anilist_id,ep_key,watched_at) VALUES(1,'1',2),(1,'2',3);").unwrap();
    let st = std::sync::Arc::new(AppState::new(db, dir.path().into(), crate::watcher::WatcherHandle::new().0));
    for (count, status) in [(1, Some("REPEATING")), (2, None)] {
        let cards = library_cards(st.clone(), None).await.unwrap();
        let card = cards.iter().find(|c| c.anilist_id == 1).unwrap();
        assert_eq!(card.watched_count, count);
        assert_eq!(card.anilist_status.as_deref(), status);
        let detail = load_detail(st.clone(), 1).await.unwrap();
        assert_eq!(detail.anilist_status.as_deref(), status);
        assert_eq!(detail.franchise.iter().find(|s| s.anilist_id == 1).unwrap().watched_count, count);
        crate::anilist_sync::disconnect(&st.db()).unwrap();
    }
}

#[test]
fn missing_rewatch_does_not_hide_a_sequel_or_pin_disconnected_progress() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    crate::db::migrate_for_tests(&db).unwrap();
    db.execute_batch("INSERT INTO settings VALUES('anilist.token','test'),('anilist.user_id','7');
        INSERT INTO libraries(id,name,created_at) VALUES(1,'test',0);
        INSERT INTO media(anilist_id,format,season_year,fetched_at) VALUES(1,'TV',2021,0),(2,'TV',2022,0);
        INSERT INTO media_relations(anilist_id,related_id,relation_type,format,media_type)
            VALUES(1,2,'SEQUEL','TV','ANIME');
        INSERT INTO local_files(library_id,path,size,mtime,parsed,anilist_id,ep_key,added_at)
            VALUES(1,'first',1,0,'{}',1,'1',0),(1,'second',1,0,'{}',2,'1',0);
        INSERT INTO anilist_entries(anilist_id,status,progress,updated_at) VALUES(1,'REPEATING',1,30);
        INSERT INTO watch_progress(anilist_id,ep_key,position,duration,updated_at)
            VALUES(1,'1',5,10,20),(2,'1',5,10,10);").unwrap();
    assert_eq!(franchise::load(&db).unwrap()[&2].root, 1);
    assert_eq!(collect_up_next(&db, 1).unwrap()[0].anilist_id, 2);
    crate::anilist_sync::disconnect(&db).unwrap();
    assert_eq!(collect_up_next(&db, 1).unwrap()[0].anilist_id, 1);
}

#[tauri::command]
pub async fn get_new_episodes(st: St<'_>, limit: Option<usize>) -> CmdResult<Vec<UpNextItem>> {
    let limit = limit.unwrap_or(6) as i64;
    let since = now() - 30 * 86_400;
    let st_arc = st.inner().clone();
    tokio::task::spawn_blocking(move || -> CmdResult<Vec<UpNextItem>> {
        let conn = st_arc.db_read();
        let new_filter = "f.anilist_id IS NOT NULL AND f.ep_key IS NOT NULL AND f.ep_key NOT LIKE 'extra:%' AND f.added_at > ?1
             AND f.added_at > (SELECT MIN(g.added_at) FROM local_files g WHERE g.anilist_id = f.anilist_id) + 3600
             AND NOT EXISTS (SELECT 1 FROM watch_state w WHERE w.anilist_id = f.anilist_id AND w.ep_key = f.ep_key)";
        let mut stmt = conn
            .prepare(&format!(
                "SELECT f.anilist_id, MAX(f.added_at), COUNT(DISTINCT f.ep_key) FROM local_files f WHERE {new_filter}
                 GROUP BY f.anilist_id ORDER BY MAX(f.added_at) DESC LIMIT ?2"
            ))
            .map_err(err)?;
        let rows: Vec<(i64, i64, i64)> = stmt
            .query_map(params![since, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(err)?
            .flatten()
            .collect();
        let mut first = conn
            .prepare(&format!(
                "SELECT f.ep_key, f.path FROM local_files f WHERE f.anilist_id = ?2 AND {new_filter}
                 ORDER BY f.ep_key LIKE 'S%', CAST(f.ep_key AS INTEGER), f.path LIMIT 1"
            ))
            .map_err(err)?;
        let mut out = Vec::new();
        for (id, at, count) in rows {
            let ep: Option<player::Ep> = first
                .query_row(params![since, id], |r| {
                    Ok(player::Ep {
                        anilist_id: id,
                        ep_key: r.get(0)?,
                        path: r.get(1)?,
                    })
                })
                .optional()
                .map_err(err)?;
            if let Some(mut item) = ep.and_then(|e| up_next_item(&conn, &e, at)) {
                item.new_count = count;
                out.push(item);
            }
        }
        Ok(out)
    })
    .await
    .map_err(err)?
}
