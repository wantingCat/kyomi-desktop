//! Metadata orchestration: caching rules, franchise walking, and file → episode resolution.

use crate::db::{self, now, MediaLite};
use crate::parser::{Parsed, SpecialKind};
use crate::providers::{EpisodeMeta, Providers};
use crate::store;
use anyhow::Result;
use rusqlite::{params, Connection, OpenFlags};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, MutexGuard};

const MAX_READ_POOL_CONNS: usize = 6;

pub enum ReadConnGuard<'a> {
    Pooled {
        conn: Option<Connection>,
        pool: &'a Mutex<Vec<Connection>>,
    },
    Ephemeral(Connection),
    WriterFallback(MutexGuard<'a, Connection>),
}

impl Deref for ReadConnGuard<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        match self {
            ReadConnGuard::Pooled { conn, .. } => conn.as_ref().expect("pooled connection active"),
            ReadConnGuard::Ephemeral(c) => c,
            ReadConnGuard::WriterFallback(g) => g,
        }
    }
}

impl Drop for ReadConnGuard<'_> {
    fn drop(&mut self) {
        if let ReadConnGuard::Pooled { conn, pool } = self {
            if let Some(c) = conn.take() {
                let mut p = pool.lock().unwrap_or_else(|e| e.into_inner());
                if p.len() < MAX_READ_POOL_CONNS {
                    p.push(c);
                }
            }
        }
    }
}

fn open_readonly_db_conn(db_path: &std::path::Path) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    let _ = conn.execute_batch("PRAGMA query_only = ON;");
    Ok(conn)
}

pub struct StandbyPlayerEntry {
    pub child: std::process::Child,
    pub ipc_addr: String,
    pub activate_tx: tokio::sync::oneshot::Sender<(u64, i64, String, bool)>,
}

pub struct AppState {
    db: Mutex<Connection>,
    read_pool: Mutex<Vec<Connection>>,
    pub providers: Providers,
    pub data_dir: PathBuf,
    pub scanning: AtomicBool,
    pub rescan_requested: AtomicBool,
    /// Bumped on every play; a tracker stops once its session is no longer current.
    pub play_session: AtomicU64,
    /// Set by `kyomi-player` over `--kyomi-rpc` when the user clicks "Next Ep ▸".
    pub next_episode_requested: AtomicBool,
    /// Active mpv IPC socket `(anilist_id, ep_key, ipc_addr)` so newly retimed sidecar subtitles can be hot-loaded.
    pub active_mpv_ipc: Mutex<Option<(i64, String, String)>>,
    /// Normalized disk path currently open in Kyomi Player / external player (protected from deletion while playing).
    pub active_playing_path: Mutex<Option<String>>,
    /// Active Kyomi RPC push channel for live settings updates & OP/ED skip timestamps to `kyomi-player`.
    pub active_rpc_tx: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
    /// Pre-warmed hidden `kyomi-player` spare process for <100ms instant episode launch while browsing.
    pub standby_player: Mutex<Option<StandbyPlayerEntry>>,
    pub window_hidden_to_tray: AtomicBool,
    /// Normalized disk paths currently incomplete (<100%) inside qBittorrent so scanner/watcher never index pre-allocated files early.
    pub incomplete_qbit_paths: Mutex<HashSet<String>>,
    /// Cancellation flag for an active Kyomi Mobile LAN transfer (episodes or Yomitan dictionaries).
    pub mobile_transfer_cancel: Arc<AtomicBool>,
    pub discord: crate::discord::DiscordHandle,
    pub watcher: crate::watcher::WatcherHandle,
}

pub fn normalize_disk_path_key(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let stripped = raw.strip_prefix("//?/").unwrap_or(&raw);
    stripped.trim_end_matches('/').to_ascii_lowercase()
}

impl AppState {
    pub fn new(conn: Connection, data_dir: PathBuf, watcher: crate::watcher::WatcherHandle) -> Self {
        Self {
            db: Mutex::new(conn),
            read_pool: Mutex::new(Vec::with_capacity(MAX_READ_POOL_CONNS)),
            providers: Providers::new(),
            data_dir,
            scanning: AtomicBool::new(false),
            rescan_requested: AtomicBool::new(false),
            play_session: AtomicU64::new(0),
            next_episode_requested: AtomicBool::new(false),
            active_mpv_ipc: Mutex::new(None),
            active_playing_path: Mutex::new(None),
            active_rpc_tx: Mutex::new(None),
            standby_player: Mutex::new(None),
            window_hidden_to_tray: AtomicBool::new(false),
            incomplete_qbit_paths: Mutex::new(HashSet::new()),
            mobile_transfer_cancel: Arc::new(AtomicBool::new(false)),
            discord: crate::discord::start_service(),
            watcher,
        }
    }

    pub fn is_incomplete_qbit_path(&self, path: &std::path::Path) -> bool {
        let key = normalize_disk_path_key(path);
        let guard = self
            .incomplete_qbit_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.contains(&key)
    }

    pub fn set_incomplete_qbit_paths(&self, next: HashSet<String>) {
        let mut guard = self
            .incomplete_qbit_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = next;
    }

    pub fn set_active_playing_path(&self, path: Option<&str>) {
        let mut guard = self
            .active_playing_path
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = path.map(|p| normalize_disk_path_key(std::path::Path::new(p)));
    }

    pub fn is_actively_playing_path(&self, path: &std::path::Path) -> bool {
        let key = normalize_disk_path_key(path);
        let guard = self
            .active_playing_path
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.as_deref() == Some(key.as_str())
    }

    pub fn push_rpc_json(&self, val: &serde_json::Value) -> bool {
        let Ok(line) = serde_json::to_string(val) else {
            return false;
        };
        let guard = self
            .active_rpc_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            return tx.send(format!("{line}\n")).is_ok();
        }
        false
    }

    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn db_read(&self) -> ReadConnGuard<'_> {
        {
            let mut pool = self.read_pool.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(conn) = pool.pop() {
                return ReadConnGuard::Pooled {
                    conn: Some(conn),
                    pool: &self.read_pool,
                };
            }
        }
        let db_path = self.data_dir.join("kyomi.db");
        if db_path.is_file() {
            if let Ok(conn) = open_readonly_db_conn(&db_path) {
                return ReadConnGuard::Pooled {
                    conn: Some(conn),
                    pool: &self.read_pool,
                };
            }
        }
        match self.db.try_lock() {
            Ok(guard) => ReadConnGuard::WriterFallback(guard),
            Err(std::sync::TryLockError::Poisoned(e)) => {
                ReadConnGuard::WriterFallback(e.into_inner())
            }
            Err(std::sync::TryLockError::WouldBlock) => {
                for _ in 0..10 {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    if db_path.is_file() {
                        if let Ok(conn) = open_readonly_db_conn(&db_path) {
                            return ReadConnGuard::Pooled {
                                conn: Some(conn),
                                pool: &self.read_pool,
                            };
                        }
                    }
                    match self.db.try_lock() {
                        Ok(guard) => return ReadConnGuard::WriterFallback(guard),
                        Err(std::sync::TryLockError::Poisoned(e)) => {
                            return ReadConnGuard::WriterFallback(e.into_inner())
                        }
                        Err(std::sync::TryLockError::WouldBlock) => {}
                    }
                }
                let fallback = open_readonly_db_conn(&db_path).unwrap_or_else(|_| {
                    let mem = Connection::open_in_memory()
                        .expect("failed to open fallback SQLite read connection");
                    let _ = mem.execute_batch("PRAGMA query_only = ON;");
                    mem
                });
                ReadConnGuard::Ephemeral(fallback)
            }
        }
    }
}

const DAY: i64 = 86_400;
const SERIES_FORMATS: &[&str] = &["TV", "TV_SHORT", "ONA"];

fn safe_err_msg(err: &anyhow::Error) -> String {
    db::redact_sensitive_text(&err.to_string())
}

fn is_airing(m: &MediaLite) -> bool {
    matches!(m.status.as_deref(), Some("RELEASING") | Some("NOT_YET_RELEASED"))
}

pub async fn ensure_media(st: &AppState, id: i64) -> Result<()> {
    let existing = db::media_lite(&st.db_read(), id)?;
    let stale = match &existing {
        None => true,
        Some(m) => {
            let max_age = if is_airing(m) { DAY } else { 14 * DAY };
            now() - m.fetched_at > max_age
        }
    };
    if !stale {
        return Ok(());
    }
    let token = {
        let conn = st.db_read();
        db::get_setting(&conn, "anilist.token")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
    };
    match st.providers.anilist_media_authed(id, token.as_deref()).await {
        Ok(m) => store::upsert_media(&st.db(), &m),
        Err(e) if existing.is_some() => {
            crate::klog!("[kyomi] refresh of media {id} failed, using cache: {}", safe_err_msg(&e));
            Ok(())
        }
        Err(e) => Err(e),
    }
}

pub async fn ensure_credits(st: &AppState, id: i64) -> Result<()> {
    let has_credits: bool = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM media_characters WHERE anilist_id = ?1)
             OR EXISTS(SELECT 1 FROM media_staff WHERE anilist_id = ?1)",
            [id],
            |r| r.get(0),
        )
        .unwrap_or(false)
    };
    if has_credits {
        return Ok(());
    }
    if let Ok((chars, staff)) = st.providers.anilist_credits(id).await {
        let _ = store::upsert_credits(&st.db(), id, Some(&chars), Some(&staff));
    }
    Ok(())
}

pub async fn ensure_episodes(st: &AppState, id: i64) -> Result<()> {
    static EP_ATTEMPT_COOLDOWN: std::sync::OnceLock<Mutex<HashMap<i64, std::time::Instant>>> =
        std::sync::OnceLock::new();

    let Some(m) = db::media_lite(&st.db_read(), id)? else { return Ok(()) };
    let stale = match m.episodes_fetched_at {
        None => true,
        Some(t) => {
            let max_age = if is_airing(&m) { DAY / 2 } else { 30 * DAY };
            now() - t > max_age
        }
    };
    if !stale {
        return Ok(());
    }

    let cooldown_map = EP_ATTEMPT_COOLDOWN.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cooldown_map.lock() {
        if let Some(last) = guard.get(&id) {
            if last.elapsed() < std::time::Duration::from_secs(300) {
                return Ok(());
            }
        }
    }
    if let Ok(mut guard) = cooldown_map.lock() {
        guard.insert(id, std::time::Instant::now());
    }

    if let Err(e) = fetch_episodes(st, &m).await {
        crate::klog!("[kyomi] episode fetch for {id} failed: {}", safe_err_msg(&e));
    }
    Ok(())
}

pub async fn fetch_episodes(st: &AppState, m: &MediaLite) -> Result<()> {
    let mut source = Vec::new();
    let (mut eps, anizip_imgs, thetvdb_id) = match st.providers.anizip_data(m.id).await {
        Ok(data) => {
            if !data.episodes.is_empty() {
                source.push("anizip");
            }
            (data.episodes, Some(data.images), data.thetvdb_id)
        }
        Err(e) => {
            crate::klog!("[kyomi] ani.zip failed for {}: {}", m.id, safe_err_msg(&e));
            (Vec::new(), None, None)
        }
    };

    let fanart_key = {
        let conn = st.db_read();
        db::get_setting(&conn, "pref.fanart_api_key")
            .ok()
            .flatten()
            .or_else(|| db::get_setting(&conn, "fanart_api_key").ok().flatten())
    };

    let fanart_imgs = if let (Some(key), Some(tvdb)) = (fanart_key.as_deref(), thetvdb_id) {
        if !key.trim().is_empty() {
            match st.providers.fanart_tv_images(tvdb, key.trim()).await {
                Ok(imgs) => Some(imgs),
                Err(e) => {
                    crate::klog!("[kyomi] Fanart.tv failed for TVDB {tvdb}: {}", safe_err_msg(&e));
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    {
        let conn = st.db();
        let fanart_bg = fanart_imgs
            .as_ref()
            .and_then(|i| i.fanart.clone())
            .or_else(|| anizip_imgs.as_ref().and_then(|i| i.fanart.clone()));
        let clearlogo = fanart_imgs
            .as_ref()
            .and_then(|i| i.clearlogo.clone());

        if let Some(bg) = fanart_bg {
            conn.execute(
                "UPDATE media SET
                    banner_path = CASE WHEN banner_url IS ?2 THEN banner_path ELSE NULL END,
                    banner_url = ?2
                 WHERE anilist_id = ?1",
                params![m.id, bg],
            )?;
        }
        if let Some(logo) = clearlogo {
            conn.execute(
                "UPDATE media SET
                    logo_path = CASE WHEN logo_url IS ?2 THEN logo_path ELSE NULL END,
                    logo_url = ?2
                 WHERE anilist_id = ?1",
                params![m.id, logo],
            )?;
        } else {
            conn.execute(
                "UPDATE media SET logo_url = '' WHERE anilist_id = ?1 AND logo_url IS NULL",
                params![m.id],
            )?;
        }
    }

    let regular_titled = eps.iter().filter(|e| !e.is_special && (e.title_en.is_some() || e.title_ja.is_some())).count();
    if regular_titled == 0 {
        if let Some(mal) = m.id_mal {
            match st.providers.jikan_episodes(mal).await {
                Ok(jk) if !jk.is_empty() => {
                    source.push("jikan");
                    let mut by_key: HashMap<String, usize> =
                        eps.iter().enumerate().map(|(i, e)| (e.ep_key.clone(), i)).collect();
                    for j in jk {
                        if let Some(&i) = by_key.get(&j.ep_key) {
                            let e = &mut eps[i];
                            e.title_en = e.title_en.take().or(j.title_en);
                            e.title_ja = e.title_ja.take().or(j.title_ja);
                            e.title_romaji = e.title_romaji.take().or(j.title_romaji);
                            e.air_date = e.air_date.take().or(j.air_date);
                            e.filler = j.filler;
                            e.recap = j.recap;
                        } else {
                            by_key.insert(j.ep_key.clone(), eps.len());
                            eps.push(j);
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => crate::klog!("[kyomi] Jikan failed for MAL {mal}: {}", safe_err_msg(&e)),
            }
        }
    }

    let remote_prog = crate::anilist_sync::get_remote_entry(&st.db_read(), m.id)
        .map(|r| r.progress)
        .unwrap_or(0);
    let expected = m
        .episodes
        .or(m.next_airing_episode.map(|n| n - 1))
        .unwrap_or(0)
        .max(if m.format.as_deref() == Some("MOVIE") { 1 } else { 0 })
        .max(remote_prog);
    let present: HashSet<String> = eps.iter().map(|e| e.ep_key.clone()).collect();
    for n in 1..=expected {
        if !present.contains(&n.to_string()) {
            eps.push(EpisodeMeta { ep_key: n.to_string(), number: n, ..Default::default() });
        }
    }
    if source.is_empty() {
        source.push("placeholder");
    }
    store::replace_episodes(&mut st.db(), m.id, &eps, &source.join("+"))
}

/// Ordered mainline season chain (`Season 1`, `Season 2`, ...) for `base`.
/// Walks strictly `PREQUEL` / `SEQUEL` edges (including across bridge OVAs/Movies like
/// `TV S1 -> SEQUEL OVA -> SEQUEL TV S2`), intentionally excluding `SIDE_STORY` / `SPIN_OFF`
/// ONAs (e.g. *Chuunibyou Lite*, *Break Time*, *Pleiades*) so they never shift Season 2's index!
pub async fn franchise_chain(st: &AppState, base: i64) -> Result<Vec<i64>> {
    ensure_media(st, base).await?;
    let base_format = db::media_lite(&st.db_read(), base)?
        .and_then(|m| m.format)
        .unwrap_or_default();

    let mut visited: HashSet<i64> = HashSet::new();
    let mut queue: VecDeque<i64> = VecDeque::new();
    queue.push_back(base);
    visited.insert(base);

    while let Some(cur) = queue.pop_front() {
        if visited.len() > 40 {
            break;
        }
        ensure_media(st, cur).await?;
        let rels = db::relations(&st.db_read(), cur)?;
        for r in rels {
            if r.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                continue;
            }
            let is_mainline_step = matches!(r.relation_type.as_str(), "PREQUEL" | "SEQUEL")
                || (r.relation_type == "SUMMARY" && r.format.as_deref() == Some("MOVIE"));

            if is_mainline_step && visited.insert(r.related_id) {
                queue.push_back(r.related_id);
            }
        }
    }

    let mut series_entries = Vec::new();
    {
        let conn = st.db_read();
        for id in &visited {
            if let Some(m) = db::media_lite(&conn, *id)? {
                let fmt = m.format.as_deref().unwrap_or("");
                if SERIES_FORMATS.contains(&fmt) || fmt == base_format {
                    let start = m.start_date.clone().unwrap_or_else(|| "9999".into());
                    let year = m.season_year.unwrap_or(9999);
                    series_entries.push((*id, start, year));
                }
            }
        }
    }

    series_entries.sort_by(|a, b| {
        let ka = (&a.1, a.2, a.0);
        let kb = (&b.1, b.2, b.0);
        ka.cmp(&kb)
    });

    let mut chain: Vec<i64> = series_entries.into_iter().map(|(id, ..)| id).collect();
    if !chain.contains(&base) {
        chain.insert(0, base);
    }
    Ok(chain)
}

/// Chronologically ordered `MOVIE` entries across the franchise graph for `base`.
/// Returns `(mainline_movies, all_movies)` where `mainline_movies` are reached strictly via
/// `PREQUEL | SEQUEL | SUMMARY | PARENT` edges (excluding `SIDE_STORY` spin-off movies so
/// generic `Movie 01` numbering targets the mainline movies before spin-offs).
pub async fn franchise_movies(st: &AppState, base: i64) -> Result<(Vec<i64>, Vec<i64>)> {
    let mut visited: HashSet<i64> = HashSet::new();
    let mut mainline: HashSet<i64> = HashSet::new();
    let mut queue: VecDeque<(i64, bool)> = VecDeque::new();
    queue.push_back((base, true));
    visited.insert(base);
    mainline.insert(base);

    while let Some((cur, is_main)) = queue.pop_front() {
        if visited.len() > 40 {
            break;
        }
        ensure_media(st, cur).await?;
        let rels = db::relations(&st.db_read(), cur)?;
        for r in rels {
            if r.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                continue;
            }
            let edge_main = matches!(
                r.relation_type.as_str(),
                "PREQUEL" | "SEQUEL" | "SUMMARY" | "PARENT"
            );
            let edge_any = edge_main || r.relation_type == "SIDE_STORY";
            if !edge_any {
                continue;
            }
            let next_main = is_main && edge_main;
            if next_main {
                mainline.insert(r.related_id);
            }
            if visited.insert(r.related_id) {
                queue.push_back((r.related_id, next_main));
            }
        }
    }

    let conn = st.db_read();
    let mut all_entries = Vec::new();
    let mut main_entries = Vec::new();
    for id in &visited {
        if let Some(m) = db::media_lite(&conn, *id)? {
            if m.format.as_deref() == Some("MOVIE") {
                let start = m.start_date.clone().unwrap_or_else(|| "9999".into());
                let year = m.season_year.unwrap_or(9999);
                if mainline.contains(id) {
                    main_entries.push((*id, start.clone(), year));
                }
                all_entries.push((*id, start, year));
            }
        }
    }
    main_entries.sort_by(|a, b| (&a.1, a.2, a.0).cmp(&(&b.1, b.2, b.0)));
    all_entries.sort_by(|a, b| (&a.1, a.2, a.0).cmp(&(&b.1, b.2, b.0)));
    Ok((
        main_entries.into_iter().map(|(id, ..)| id).collect(),
        all_entries.into_iter().map(|(id, ..)| id).collect(),
    ))
}

fn best_media_title_match(
    conn: &Connection,
    candidates: &[(i64, Option<String>)],
    file_name: &str,
    min_score: f64,
    min_margin: f64,
) -> Option<i64> {
    if candidates.is_empty() || file_name.trim().is_empty() {
        return None;
    }
    let stem = crate::parser::clean_media_stem(file_name);
    if stem.chars().count() < 3 {
        return None;
    }
    let mut scored: Vec<(i64, f64)> = Vec::with_capacity(candidates.len());
    for (id, fallback_title) in candidates {
        let mut titles: Vec<String> = Vec::new();
        if let Ok((r, e, n, syn_json)) = conn.query_row(
            "SELECT title_romaji, title_english, title_native, synonyms FROM media WHERE anilist_id = ?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        ) {
            if let Some(t) = r { titles.push(t); }
            if let Some(t) = e { titles.push(t); }
            if let Some(t) = n { titles.push(t); }
            if let Some(sj) = syn_json {
                if let Ok(syns) = serde_json::from_str::<Vec<String>>(&sj) {
                    titles.extend(syns);
                }
            }
        }
        if let Some(ft) = fallback_title {
            if !ft.trim().is_empty() {
                titles.push(ft.clone());
            }
        }
        let best = titles
            .iter()
            .map(|t| crate::matcher::similarity(&stem, t))
            .fold(0.0_f64, f64::max);
        scored.push((*id, best));
    }
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let (top_id, top_score) = *scored.first()?;
    if top_score < min_score {
        return None;
    }
    if scored.len() > 1 {
        let second_score = scored[1].1;
        if top_score - second_score < min_margin {
            return None;
        }
    }
    Some(top_id)
}

fn episode_count(conn: &Connection, id: i64) -> Option<i64> {
    let m = db::media_lite(conn, id).ok()??;
    m.episodes.or(m.next_airing_episode.map(|n| n - 1)).filter(|n| *n > 0)
}

async fn rollover(st: &AppState, chain: &[i64], start_idx: usize, ep: i64) -> (i64, i64) {
    let mut n = ep;
    let mut idx = start_idx;
    loop {
        let id = chain[idx];
        let count = episode_count(&st.db_read(), id);
        match count {
            Some(c) if n > c && idx + 1 < chain.len() => {
                n -= c;
                idx += 1;
            }
            _ => return (id, n),
        }
    }
}

/// Check if an explicit-season overflow episode (e.g. `S1 - 13.mkv` on a 12-ep TV season)
/// corresponds to that season's Blu-ray bonus OVA/Special (e.g. *Slapstick Noel* / *Rikka Wars*)
/// rather than rolling over onto Episode 1 of Season 2.
async fn resolve_season_bonus_ova(
    st: &AppState,
    season_id: i64,
    season_eps: i64,
    ep: i64,
) -> Result<Option<(i64, String)>> {
    let rem = ep - season_eps;
    if !(1..=6).contains(&rem) {
        return Ok(None);
    }

    let rels = db::relations(&st.db_read(), season_id)?;
    for rel_kind in ["SEQUEL", "SIDE_STORY"] {
        for r in &rels {
            if r.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                continue;
            }
            if r.relation_type == rel_kind
                && matches!(r.format.as_deref(), Some("OVA" | "SPECIAL"))
                && r.episodes.unwrap_or(1) >= rem
                && r.episodes.unwrap_or(1) <= 6
            {
                ensure_media(st, r.related_id).await?;
                ensure_episodes(st, r.related_id).await?;
                return Ok(Some((r.related_id, rem.to_string())));
            }
        }
    }

    let idx = db::episode_index(&st.db_read(), season_id)?;
    if let Some((sp_key, ..)) = idx.iter().find(|(_, _, _, abs, sp)| *sp && *abs == Some(ep)) {
        return Ok(Some((season_id, sp_key.clone())));
    }

    Ok(None)
}

pub struct FileHints<'a> {
    pub season: Option<u32>,
    pub special_folder: bool,
    pub movie_folder: bool,
    pub extra_folder: bool,
    pub file_name: &'a str,
    pub parsed: &'a Parsed,
}

pub async fn resolve_file(st: &AppState, base: i64, h: FileHints<'_>) -> Result<Option<(i64, String)>> {
    let p = h.parsed;
    if p.extra || h.extra_folder {
        return Ok(None);
    }
    ensure_media(st, base).await?;
    ensure_episodes(st, base).await?;
    let Some(lite) = db::media_lite(&st.db_read(), base)? else { return Ok(None) };
    let base_format = lite.format.clone().unwrap_or_default();
    let base_eps = episode_count(&st.db_read(), base);

    if p.special == Some(SpecialKind::Movie) || h.movie_folder {
        let (mainline_movies, all_movies) = franchise_movies(st, base).await?;
        let cands: Vec<(i64, Option<String>)> = all_movies.iter().map(|&id| (id, None)).collect();
        let matched_movie = best_media_title_match(&st.db_read(), &cands, h.file_name, 0.72, 0.04);
        if let Some(movie_id) = matched_movie {
            ensure_episodes(st, movie_id).await?;
            return Ok(Some((movie_id, "1".into())));
        }
        if let Some(m_num) = p.special_number.or(p.episode).filter(|&n| n >= 1) {
            let idx = (m_num as usize) - 1;
            if let Some(&movie_id) = mainline_movies.get(idx).or_else(|| all_movies.get(idx)) {
                ensure_episodes(st, movie_id).await?;
                return Ok(Some((movie_id, "1".into())));
            }
            if m_num == 1 && all_movies.len() == 1 {
                ensure_episodes(st, all_movies[0]).await?;
                return Ok(Some((all_movies[0], "1".into())));
            }
        } else if mainline_movies.len() == 1 {
            ensure_episodes(st, mainline_movies[0]).await?;
            return Ok(Some((mainline_movies[0], "1".into())));
        } else if all_movies.len() == 1 {
            ensure_episodes(st, all_movies[0]).await?;
            return Ok(Some((all_movies[0], "1".into())));
        }
        if base_format == "MOVIE" {
            return Ok(Some((base, "1".into())));
        }
        return Ok(None);
    }
    if base_format == "MOVIE" {
        return Ok(Some((base, "1".into())));
    }
    if p.episode.is_none() && p.special.is_none() && !h.special_folder {
        // Only map unnumbered files to "1" on single-entry OVA/SPECIAL/ONA releases — never dump unnumbered extras onto Ep 1 of a TV series!
        if matches!(base_format.as_str(), "OVA" | "SPECIAL" | "ONA") && base_eps.unwrap_or(1) <= 1 {
            return Ok(Some((base, "1".into())));
        }
        return Ok(None);
    }

    let frac_part = if p.episode_fraction {
        // Older cached parses only retained a boolean or single digit. Recover the canonical fraction from the file.
        p.fraction_part()
            .or_else(|| crate::parser::parse_filename(h.file_name).fraction_part())
    } else {
        None
    };

    if p.episode_fraction && p.special.is_none() && !h.special_folder {
        if let (Some(n), Some(frac)) = (p.episode, frac_part.as_deref()) {
            let season = h.season.or(p.season).unwrap_or(1).max(1) as usize;
            let id = if season > 1 {
                franchise_chain(st, base).await?.get(season - 1).copied().unwrap_or(base)
            } else {
                base
            };
            if id != base {
                ensure_episodes(st, id).await?;
            }
            return Ok(Some((id, format!("{n}.{frac}"))));
        }
        // Never fall through and corrupt an unrecoverable fractional recap into an integer episode.
        return Ok(None);
    }

    if p.special.is_some() || h.special_folder {
        let n = p.special_number.or(p.episode).map(|n| n as i64);
        if p.episode_fraction && frac_part.is_none() {
            return Ok(None);
        }
        let num_key = |num: i64| -> String {
            match frac_part.as_deref() {
                Some(frac) => format!("{num}.{frac}"),
                None => num.to_string(),
            }
        };
        let idx = db::episode_index(&st.db_read(), base)?;
        if let Some(n) = n {
            let key = format!("S{}", num_key(n));
            if idx.iter().any(|(k, ..)| *k == key) {
                return Ok(Some((base, key)));
            }
        }
        if matches!(base_format.as_str(), "OVA" | "SPECIAL" | "ONA") {
            return Ok(Some((base, num_key(n.unwrap_or(1)))));
        }
        let wanted = match p.special {
            Some(SpecialKind::Ova) => Some("OVA"),
            Some(SpecialKind::Ona) => Some("ONA"),
            Some(SpecialKind::Special) => Some("SPECIAL"),
            _ => None,
        };
        let rels = db::relations(&st.db_read(), base)?;
        let all: Vec<_> = rels
            .iter()
            .filter(|r| r.media_type.as_deref().unwrap_or("ANIME") == "ANIME")
            .filter(|r| matches!(r.format.as_deref(), Some("OVA" | "SPECIAL" | "ONA")))
            .filter(|r| r.relation_type != "CHARACTER")
            .collect();
        let preferred: Vec<_> = all.iter().filter(|r| wanted.map_or(false, |w| r.format.as_deref() == Some(w))).collect();
        let pool: Vec<_> = if preferred.is_empty() { all.iter().collect() } else { preferred };
        if pool.len() == 1 {
            let num = n.unwrap_or(1);
            if pool[0].episodes.map_or(true, |e| num <= e) {
                ensure_media(st, pool[0].related_id).await?;
                ensure_episodes(st, pool[0].related_id).await?;
                return Ok(Some((pool[0].related_id, num_key(num))));
            }
        } else if !h.file_name.is_empty() {
            // Match named OVAs/theatrical OVAs placed inside an `OVAs` folder (e.g. Nunnally in Wonderland, Akito the Exiled)
            let mut title_cands: Vec<(i64, Option<String>)> = pool
                .iter()
                .map(|r| (r.related_id, r.title.clone()))
                .collect();
            for r in &rels {
                if r.media_type.as_deref().unwrap_or("ANIME") == "ANIME"
                    && r.relation_type == "SIDE_STORY"
                    && r.format.as_deref() == Some("MOVIE")
                    && !title_cands.iter().any(|(id, _)| *id == r.related_id)
                {
                    title_cands.push((r.related_id, r.title.clone()));
                }
            }
            let matched_ova = best_media_title_match(&st.db_read(), &title_cands, h.file_name, 0.78, 0.05);
            if let Some(matched_id) = matched_ova {
                let matched_rel = rels.iter().find(|r| r.related_id == matched_id);
                let is_movie = matched_rel.and_then(|r| r.format.as_deref()) == Some("MOVIE");
                let num = if is_movie { 1 } else { n.unwrap_or(1) };
                if matched_rel.and_then(|r| r.episodes).map_or(true, |e| num <= e) {
                    ensure_media(st, matched_id).await?;
                    ensure_episodes(st, matched_id).await?;
                    let key = if is_movie { "1".to_string() } else { num_key(num) };
                    return Ok(Some((matched_id, key)));
                }
            }
        }
        return Ok(n.map(|n| (base, format!("S{}", num_key(n)))));
    }

    let Some(ep) = p.episode.map(|e| e as i64) else { return Ok(None) };
    let season = h.season.map(|s| s as i64);

    if season.unwrap_or(1) <= 1 && base_eps.map_or(true, |c| ep <= c) {
        return Ok(Some((base, ep.to_string())));
    }
    if !SERIES_FORMATS.contains(&base_format.as_str()) {
        return Ok(Some((base, ep.to_string())));
    }

    let chain = franchise_chain(st, base).await?;
    for id in &chain {
        ensure_episodes(st, *id).await?;
    }

    if let Some(s) = season {
        for id in &chain {
            let idx = db::episode_index(&st.db_read(), *id)?;
            if let Some((k, ..)) = idx.iter().find(|(_, ts, te, _, sp)| !*sp && *ts == Some(s) && *te == Some(ep)) {
                return Ok(Some((*id, k.clone())));
            }
        }
        let s_idx = (s as usize).saturating_sub(1);
        if s_idx < chain.len() {
            let season_id = chain[s_idx];
            let season_eps_opt = {
                let conn = st.db_read();
                episode_count(&conn, season_id)
            };
            if let Some(c) = season_eps_opt {
                if ep <= c {
                    return Ok(Some((season_id, ep.to_string())));
                }
                if let Some(ova_hit) = resolve_season_bonus_ova(st, season_id, c, ep).await? {
                    return Ok(Some(ova_hit));
                }
            }
            let (id, n) = rollover(st, &chain, s_idx, ep).await;
            return Ok(Some((id, n.to_string())));
        }
    } else {
        for id in &chain {
            let idx = db::episode_index(&st.db_read(), *id)?;
            if let Some((k, ..)) = idx.iter().find(|(_, _, _, abs, sp)| !*sp && *abs == Some(ep)) {
                if *id != base || base_eps.map_or(true, |c| ep > c) {
                    return Ok(Some((*id, k.clone())));
                }
            }
        }
    }

    let start = chain.iter().position(|i| *i == base).unwrap_or(0);
    let (id, n) = rollover(st, &chain, start, ep).await;
    Ok(Some((id, n.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_media_title_match_distinguishes_franchise_movies_and_defers_generic() {
        let conn = Connection::open_in_memory().unwrap();
        db::migrate_for_tests(&conn).unwrap();
        for (id, romaji, english) in [
            (97880_i64, "Code Geass: Hangyaku no Lelouch I: Koudou", "Code Geass: Lelouch of the Rebellion I - Initiation"),
            (101812, "Code Geass: Hangyaku no Lelouch II: Handou", "Code Geass: Lelouch of the Rebellion II - Transgression"),
            (101813, "Code Geass: Hangyaku no Lelouch III: Oudou", "Code Geass: Lelouch of the Rebellion III - Glorification"),
            (97881, "Code Geass: Fukkatsu no Lelouch", "Code Geass: Lelouch of the Re;surrection"),
        ] {
            conn.execute(
                "INSERT INTO media (anilist_id, title_romaji, title_english, format, fetched_at) VALUES (?1, ?2, ?3, 'MOVIE', 1)",
                params![id, romaji, english],
            )
            .unwrap();
        }
        let cands = vec![(97880, None), (101812, None), (101813, None), (97881, None)];

        assert_eq!(
            best_media_title_match(&conn, &cands, "[EncoderGroup] Code Geass - Movie 01 - Initiation [1080p].mkv", 0.72, 0.04),
            Some(97880)
        );
        assert_eq!(
            best_media_title_match(&conn, &cands, "[EncoderGroup] Code Geass - Hangyaku no Lelouch II - Handou.mkv", 0.72, 0.04),
            Some(101812)
        );
        assert_eq!(
            best_media_title_match(&conn, &cands, "[EncoderGroup] Code Geass - Fukkatsu no Lelouch [BD 1080p].mkv", 0.72, 0.04),
            Some(97881)
        );
        // Generic numbered movie with no subtitle defers to special_number index fallback
        assert_eq!(
            best_media_title_match(&conn, &cands, "[EncoderGroup] Code Geass - Movie 01 [1080p].mkv", 0.72, 0.04),
            None
        );
    }

    #[tokio::test]
    async fn resolve_file_preserves_fractional_keys_and_neighboring_integers() {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open(&dir.path().join("kyomi.db")).unwrap();
        let fresh = now();
        conn.execute(
            "INSERT INTO media (anilist_id, title_romaji, format, status, episodes, fetched_at, episodes_fetched_at)
             VALUES (100, 'Show', 'TV', 'FINISHED', 24, ?1, ?1),
                    (200, 'Show Season 2', 'TV', 'FINISHED', 24, ?1, ?1),
                    (300, 'Show OVA', 'OVA', 'FINISHED', 2, ?1, ?1)",
            [fresh],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media_relations (anilist_id, related_id, relation_type, format, media_type, episodes)
             VALUES (100, 200, 'SEQUEL', 'TV', 'ANIME', 24)",
            [],
        )
        .unwrap();
        let st = AppState::new(conn, dir.path().into(), crate::watcher::WatcherHandle::new().0);

        let tv_cases = [
            ("Show.S01E12.1080p.mkv", Some((100, "12"))),
            ("Show.S01E12.5.1080p.mkv", Some((100, "12.5"))),
            ("Show.S01E12.5v2.mkv", Some((100, "12.5"))),
            ("Show S01E12.25.mkv", Some((100, "12.25"))),
            ("Show EP12.5.mkv", Some((100, "12.5"))),
            ("Show 1x12.5.mkv", Some((100, "12.5"))),
            ("Show 第12.5話.mkv", Some((100, "12.5"))),
            ("Show S01 - 12.5.mkv", Some((100, "12.5"))),
            ("[Group] Show - 12.25.mkv", Some((100, "12.25"))),
            ("Show.S02E12.25.1080p.mkv", Some((200, "12.25"))),
            ("Show.S01E01.23.976fps.mkv", Some((100, "1"))),
            ("Show.S01E01.29.97fps.mkv", Some((100, "1"))),
            ("Show.S01E01.24fps.mkv", Some((100, "1"))),
            ("Show.S01E01.5.1.mkv", Some((100, "1"))),
            ("Show.S01E01.AAC2.0.mkv", Some((100, "1"))),
            ("Show.S01E01.DDP5.1.mkv", Some((100, "1"))),
            ("Show.S01E01.H.264.mkv", Some((100, "1"))),
            ("Show.S01E01.1080p.mkv", Some((100, "1"))),
            ("Show.S01E01v2.mkv", Some((100, "1"))),
            ("Show OVA 12.5.mkv", Some((100, "S12.5"))),
        ];
        for (name, expected) in tv_cases {
            let parsed = crate::parser::parse_filename(name);
            let res = resolve_file(
                &st,
                100,
                FileHints {
                    season: parsed.season,
                    special_folder: false,
                    movie_folder: false,
                    extra_folder: false,
                    file_name: name,
                    parsed: &parsed,
                },
            )
            .await
            .unwrap();
            assert_eq!(
                res.as_ref().map(|(id, k)| (*id, k.as_str())),
                expected,
                "TV resolve_file failed for {name}"
            );
        }

        // Standalone OVA owns fractional numbers directly without S-prefix.
        let ova_frac = crate::parser::parse_filename("Show OVA 12.5.mkv");
        let ova_res = resolve_file(
            &st,
            300,
            FileHints {
                season: None,
                special_folder: false,
                movie_folder: false,
                extra_folder: false,
                file_name: "Show OVA 12.5.mkv",
                parsed: &ova_frac,
            },
        )
        .await
        .unwrap();
        assert_eq!(ova_res, Some((300, "12.5".to_string())));

        // Legacy boolean-only cached Parsed recovers multi-digit decimal from filename.
        let legacy_parsed = Parsed {
            episode: Some(12),
            episode_fraction: true,
            ..Default::default()
        };
        let legacy_res = resolve_file(
            &st,
            100,
            FileHints {
                season: Some(1),
                special_folder: false,
                movie_folder: false,
                extra_folder: false,
                file_name: "Show S01E12.25.mkv",
                parsed: &legacy_parsed,
            },
        )
        .await
        .unwrap();
        assert_eq!(legacy_res, Some((100, "12.25".to_string())));

        // Unrecoverable fractional Parsed never falls through and corrupts regular integer episode 12.
        let unrecoverable_res = resolve_file(
            &st,
            100,
            FileHints {
                season: Some(1),
                special_folder: false,
                movie_folder: false,
                extra_folder: false,
                file_name: "",
                parsed: &legacy_parsed,
            },
        )
        .await
        .unwrap();
        assert_eq!(unrecoverable_res, None);
    }
}
