//! Tauri commands for qBittorrent management, RSS/Torznab indexers, SeaDex release search,
//! and airing anime RSS auto-download subscriptions.

use crate::commands::{err, CmdResult, St};
use crate::db::{now, IndexerRow, RssSubscriptionRow};
use crate::indexers;
use crate::qbit::{self, AddDownloadReq, ExpandBatchReport, ExpandBatchReq, QbitDownloadLive, QbitStatus};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use tauri::{AppHandle, Emitter};

#[tauri::command]
pub async fn qbit_status(st: St<'_>) -> CmdResult<QbitStatus> {
    Ok(qbit::get_status(&st).await)
}

#[tauri::command]
pub async fn qbit_auto_configure(st: St<'_>, port: Option<u16>) -> CmdResult<QbitStatus> {
    qbit::configure_qbit_webui_localhost(&st, port.unwrap_or(8080))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn qbit_launch(st: St<'_>) -> CmdResult<QbitStatus> {
    let exe = qbit::detect_qbit_exe(Some(&st.db_read()))
        .ok_or_else(|| "qBittorrent executable not found. Install qBittorrent or set its path.".to_string())?;
    qbit::launch_qbit_minimized(&exe).map_err(err)?;
    for _ in 0..15 {
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        let s = qbit::get_status(&st).await;
        if s.reachable {
            return Ok(s);
        }
    }
    Ok(qbit::get_status(&st).await)
}

#[tauri::command]
pub async fn qbit_add_download(
    app: AppHandle,
    st: St<'_>,
    req: AddDownloadReq,
) -> CmdResult<String> {
    // Ensure media metadata is cached in SQLite so the library card shows up immediately
    let has_media: bool = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM media WHERE anilist_id = ?1)",
            [req.anilist_id],
            |r| r.get(0),
        )
        .unwrap_or(false)
    };
    if !has_media && req.anilist_id > 0 {
        let _ = crate::service::ensure_media(&st, req.anilist_id).await;
    }

    let save_path = qbit::add_download(&st, req).await.map_err(err)?;
    let _ = app.emit("library-changed", ());
    if let Ok(list) = qbit::list_kyomi_downloads(&st).await {
        let _ = app.emit("qbit-progress", &list);
    }
    Ok(save_path)
}

#[tauri::command]
pub async fn qbit_list_downloads(st: St<'_>) -> CmdResult<Vec<QbitDownloadLive>> {
    qbit::list_kyomi_downloads(&st).await.map_err(err)
}

#[tauri::command]
pub async fn qbit_expand_batch(
    app: AppHandle,
    st: St<'_>,
    req: ExpandBatchReq,
) -> CmdResult<ExpandBatchReport> {
    let report = qbit::expand_or_unpause_batch(&st, req).await.map_err(err)?;
    if let Ok(list) = qbit::list_kyomi_downloads(&st).await {
        let _ = app.emit("qbit-progress", &list);
    }
    Ok(report)
}

/// Remove Kyomi's UI tracking entry WITHOUT pausing or deleting the torrent in qBittorrent!
#[tauri::command]
pub async fn qbit_dismiss_tracking(app: AppHandle, st: St<'_>, info_hash: String) -> CmdResult<()> {
    st.db()
        .execute(
            "DELETE FROM qbit_downloads WHERE lower(info_hash) = ?1",
            [info_hash.trim().to_ascii_lowercase()],
        )
        .map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(())
}

// ---------------------------------------------------------------------------
// Indexers (RSS & Torznab)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveIndexerInput {
    pub id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub search_url: String,
    pub rss_latest_url: Option<String>,
    pub api_key: Option<String>,
    pub enabled: Option<bool>,
}

#[tauri::command]
pub async fn list_indexers(st: St<'_>) -> CmdResult<Vec<IndexerRow>> {
    let conn = st.db_read();
    let mut stmt = conn
        .prepare(
            "SELECT id, name, kind, search_url, rss_latest_url, api_key, enabled, created_at
             FROM indexers ORDER BY id",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            let key: Option<String> = r.get(5)?;
            Ok(IndexerRow {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                search_url: r.get(3)?,
                rss_latest_url: r.get(4)?,
                has_api_key: key.map(|k| !k.trim().is_empty()).unwrap_or(false),
                enabled: r.get::<_, i64>(6)? != 0,
                created_at: r.get(7)?,
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn save_indexer(st: St<'_>, input: SaveIndexerInput) -> CmdResult<Vec<IndexerRow>> {
    let name = input.name.trim();
    let search_url = input.search_url.trim();
    if name.is_empty() || search_url.is_empty() {
        return Err("Indexer name and search URL are required.".into());
    }
    if !search_url.starts_with("http://") && !search_url.starts_with("https://") {
        return Err("Search URL must start with http:// or https://".into());
    }
    let kind = if input.kind.eq_ignore_ascii_case("torznab") {
        "torznab"
    } else {
        "rss"
    };
    let latest = input
        .rss_latest_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let enabled = i64::from(input.enabled.unwrap_or(true));

    {
        let conn = st.db();
        if let Some(id) = input.id {
            if let Some(ref key_val) = input.api_key {
                let clean_k = Some(key_val.trim().to_string()).filter(|s| !s.is_empty());
                conn.execute(
                    "UPDATE indexers SET name = ?2, kind = ?3, search_url = ?4, rss_latest_url = ?5, api_key = ?6, enabled = ?7 WHERE id = ?1",
                    params![id, name, kind, search_url, latest, clean_k, enabled],
                )
                .map_err(err)?;
            } else {
                conn.execute(
                    "UPDATE indexers SET name = ?2, kind = ?3, search_url = ?4, rss_latest_url = ?5, enabled = ?6 WHERE id = ?1",
                    params![id, name, kind, search_url, latest, enabled],
                )
                .map_err(err)?;
            }
        } else {
            let clean_k = input.api_key.map(|k| k.trim().to_string()).filter(|s| !s.is_empty());
            conn.execute(
                "INSERT INTO indexers (name, kind, search_url, rss_latest_url, api_key, enabled, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![name, kind, search_url, latest, clean_k, enabled, now()],
            )
            .map_err(err)?;
        }
    }
    crate::backup::mark_dirty();
    list_indexers(st).await
}

#[tauri::command]
pub async fn toggle_indexer(st: St<'_>, id: i64, enabled: bool) -> CmdResult<Vec<IndexerRow>> {
    st.db()
        .execute("UPDATE indexers SET enabled = ?2 WHERE id = ?1", params![id, i64::from(enabled)])
        .map_err(err)?;
    crate::backup::mark_dirty();
    list_indexers(st).await
}

#[tauri::command]
pub async fn delete_indexer(st: St<'_>, id: i64) -> CmdResult<Vec<IndexerRow>> {
    st.db()
        .execute("DELETE FROM indexers WHERE id = ?1", [id])
        .map_err(err)?;
    crate::backup::mark_dirty();
    list_indexers(st).await
}

#[tauri::command]
pub async fn test_indexer(st: St<'_>, id: i64) -> CmdResult<usize> {
    let (name, kind, search_url, api_key): (String, String, String, Option<String>) = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT name, kind, search_url, api_key FROM indexers WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(err)?
    };
    let url = indexers::build_indexer_query_url(&kind, &search_url, api_key.as_deref(), "1080p");
    let resp = st
        .providers
        .http
        .get(&url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("Indexer returned HTTP {}", resp.status()));
    }
    let xml = resp.text().await.map_err(err)?;
    let items = indexers::parse_rss_or_torznab_xml(&xml, &name).map_err(err)?;
    Ok(items.len())
}

#[tauri::command]
pub async fn search_releases(
    st: St<'_>,
    anilist_id: i64,
    episode: Option<i64>,
    custom_query: Option<String>,
) -> CmdResult<Vec<indexers::ReleaseCandidate>> {
    indexers::search_releases(&st, anilist_id, episode, custom_query)
        .await
        .map_err(err)
}

// ---------------------------------------------------------------------------
// Airing Anime RSS Subscriptions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertRssSubInput {
    pub anilist_id: i64,
    pub library_id: i64,
    pub target_folder: Option<String>,
    pub query_term: String,
    pub release_group: Option<String>,
    pub resolution: Option<String>,
    pub exclude_dub: Option<bool>,
    pub last_episode_queued: Option<i64>,
    pub enabled: Option<bool>,
}

#[tauri::command]
pub async fn list_rss_subscriptions(st: St<'_>) -> CmdResult<Vec<RssSubscriptionRow>> {
    let conn = st.db_read();
    let mut stmt = conn
        .prepare(
            "SELECT anilist_id, library_id, target_folder, query_term, release_group, resolution, exclude_dub, last_episode_queued, enabled, updated_at
             FROM rss_subscriptions ORDER BY updated_at DESC",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(RssSubscriptionRow {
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
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

#[tauri::command]
pub async fn upsert_rss_subscription(
    app: AppHandle,
    st: St<'_>,
    input: UpsertRssSubInput,
) -> CmdResult<RssSubscriptionRow> {
    let query_term = input.query_term.trim().to_string();
    if query_term.is_empty() {
        return Err("Subscription query term is required.".into());
    }

    let target_folder = {
        let conn = st.db_read();
        if let Some(tf) = input.target_folder.filter(|s| !s.trim().is_empty()) {
            tf
        } else {
            let root: String = conn
                .query_row(
                    "SELECT path FROM library_folders WHERE library_id = ?1 ORDER BY id LIMIT 1",
                    [input.library_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)?
                .ok_or_else(|| "Selected library has no folder configured.".to_string())?;
            qbit::build_series_save_path(std::path::Path::new(&root), &query_term)
                .to_string_lossy()
                .to_string()
        }
    };

    let res = input.resolution.unwrap_or_else(|| "1080p".into());
    let excl = input.exclude_dub.unwrap_or(true);
    let last_ep = input.last_episode_queued.unwrap_or(0);
    let en = input.enabled.unwrap_or(true);
    let grp = input.release_group.map(|g| g.trim().to_string()).filter(|g| !g.is_empty());
    let ts = now();

    {
        let conn = st.db();
        conn.execute(
            "INSERT INTO rss_subscriptions
             (anilist_id, library_id, target_folder, query_term, release_group, resolution, exclude_dub, last_episode_queued, enabled, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(anilist_id) DO UPDATE SET
                library_id = excluded.library_id,
                target_folder = excluded.target_folder,
                query_term = excluded.query_term,
                release_group = excluded.release_group,
                resolution = excluded.resolution,
                exclude_dub = excluded.exclude_dub,
                last_episode_queued = excluded.last_episode_queued,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at",
            params![
                input.anilist_id,
                input.library_id,
                target_folder,
                query_term,
                grp,
                res,
                i64::from(excl),
                last_ep,
                i64::from(en),
                ts
            ],
        )
        .map_err(err)?;
    }

    let _ = app.emit("library-changed", ());
    Ok(RssSubscriptionRow {
        anilist_id: input.anilist_id,
        library_id: input.library_id,
        target_folder,
        query_term,
        release_group: grp,
        resolution: res,
        exclude_dub: excl,
        last_episode_queued: last_ep,
        enabled: en,
        updated_at: ts,
    })
}

#[tauri::command]
pub async fn delete_rss_subscription(app: AppHandle, st: St<'_>, anilist_id: i64) -> CmdResult<()> {
    st.db()
        .execute("DELETE FROM rss_subscriptions WHERE anilist_id = ?1", [anilist_id])
        .map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn poll_rss_subscriptions_now(app: AppHandle, st: St<'_>) -> CmdResult<usize> {
    indexers::poll_subscriptions_once(&app, st.inner())
        .await
        .map_err(err)
}
