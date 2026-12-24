//! SQLite storage for Kyomi Desktop (`興味`): schema, migrations, and query helpers.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS libraries (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL DEFAULT 'anime',
    created_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS library_folders (
    id          INTEGER PRIMARY KEY,
    library_id  INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    UNIQUE(library_id, path)
);

CREATE TABLE IF NOT EXISTS media (
    anilist_id          INTEGER PRIMARY KEY,
    id_mal              INTEGER,
    title_romaji        TEXT,
    title_english       TEXT,
    title_native        TEXT,
    synonyms            TEXT NOT NULL DEFAULT '[]',
    format              TEXT,
    status              TEXT,
    episodes            INTEGER,
    duration            INTEGER,
    season              TEXT,
    season_year         INTEGER,
    start_date          TEXT,
    end_date            TEXT,
    description         TEXT,
    genres              TEXT NOT NULL DEFAULT '[]',
    tags                TEXT NOT NULL DEFAULT '[]',
    studios             TEXT NOT NULL DEFAULT '[]',
    cover_url           TEXT,
    cover_color         TEXT,
    banner_url          TEXT,
    cover_path          TEXT,
    banner_path         TEXT,
    logo_url            TEXT,
    logo_path           TEXT,
    average_score       INTEGER,
    next_airing_episode INTEGER,
    next_airing_at      INTEGER,
    fetched_at          INTEGER NOT NULL,
    episodes_fetched_at INTEGER,
    episodes_source     TEXT
);

CREATE TABLE IF NOT EXISTS media_relations (
    anilist_id      INTEGER NOT NULL,
    related_id      INTEGER NOT NULL,
    relation_type   TEXT NOT NULL,
    title           TEXT,
    format          TEXT,
    media_type      TEXT,
    status          TEXT,
    episodes        INTEGER,
    season_year     INTEGER,
    cover_url       TEXT,
    PRIMARY KEY (anilist_id, related_id)
);

CREATE TABLE IF NOT EXISTS episodes (
    anilist_id      INTEGER NOT NULL,
    ep_key          TEXT NOT NULL,
    number          INTEGER NOT NULL,
    is_special      INTEGER NOT NULL DEFAULT 0,
    title_en        TEXT,
    title_ja        TEXT,
    title_romaji    TEXT,
    overview        TEXT,
    air_date        TEXT,
    runtime         INTEGER,
    thumb_url       TEXT,
    thumb_path      TEXT,
    tvdb_season     INTEGER,
    tvdb_episode    INTEGER,
    absolute_number INTEGER,
    filler          INTEGER NOT NULL DEFAULT 0,
    recap           INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (anilist_id, ep_key)
);

CREATE TABLE IF NOT EXISTS match_groups (
    id              INTEGER PRIMARY KEY,
    library_id      INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    group_key       TEXT NOT NULL,
    folder_path     TEXT,
    display_name    TEXT NOT NULL,
    title_guess     TEXT NOT NULL,
    title_full      TEXT NOT NULL,
    year_hint       INTEGER,
    anilist_id      INTEGER,
    confidence      REAL,
    manual          INTEGER NOT NULL DEFAULT 0,
    attempted       INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    UNIQUE(library_id, group_key)
);

CREATE TABLE IF NOT EXISTS local_files (
    id          INTEGER PRIMARY KEY,
    library_id  INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    group_id    INTEGER REFERENCES match_groups(id) ON DELETE SET NULL,
    path        TEXT NOT NULL UNIQUE,
    size        INTEGER NOT NULL,
    mtime       INTEGER NOT NULL,
    parsed      TEXT NOT NULL,
    season_hint INTEGER,
    special_hint TEXT,
    anilist_id  INTEGER,
    ep_key      TEXT,
    added_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_files_media ON local_files(anilist_id);
CREATE INDEX IF NOT EXISTS idx_files_group ON local_files(group_id, path);

CREATE TABLE IF NOT EXISTS watch_state (
    anilist_id  INTEGER NOT NULL,
    ep_key      TEXT NOT NULL,
    watched_at  INTEGER NOT NULL,
    watched_at_ms INTEGER,
    PRIMARY KEY (anilist_id, ep_key)
);

CREATE TABLE IF NOT EXISTS watch_progress (
    anilist_id  INTEGER NOT NULL,
    ep_key      TEXT NOT NULL,
    position    REAL NOT NULL,
    duration    REAL NOT NULL,
    updated_at  INTEGER NOT NULL,
    updated_at_ms INTEGER,
    PRIMARY KEY (anilist_id, ep_key)
);

CREATE TABLE IF NOT EXISTS media_track_prefs (
    anilist_id    INTEGER PRIMARY KEY,
    audio_pref    TEXT,
    sub_pref      TEXT,
    sub_fallback  TEXT,
    updated_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key     TEXT PRIMARY KEY,
    value   TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS anilist_entries (
    anilist_id   INTEGER PRIMARY KEY,
    entry_id     INTEGER,
    status       TEXT NOT NULL,
    progress     INTEGER NOT NULL DEFAULT 0,
    score        REAL,
    updated_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS anilist_scrobble_queue (
    anilist_id   INTEGER PRIMARY KEY,
    progress     INTEGER NOT NULL,
    status       TEXT,
    queued_at    INTEGER NOT NULL,
    last_error   TEXT
);

CREATE TABLE IF NOT EXISTS seasonal_cache (
    season_key   TEXT PRIMARY KEY,
    payload      TEXT NOT NULL,
    fetched_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS linked_subtitles (
    id          INTEGER PRIMARY KEY,
    anilist_id  INTEGER NOT NULL,
    ep_key      TEXT NOT NULL,
    path        TEXT NOT NULL,
    lang        TEXT NOT NULL DEFAULT 'ja',
    cc          INTEGER NOT NULL DEFAULT 0,
    source      TEXT NOT NULL DEFAULT 'matcher',
    retimed     INTEGER NOT NULL DEFAULT 0,
    offset_ms   INTEGER,
    content     TEXT,
    created_at  INTEGER NOT NULL,
    UNIQUE(anilist_id, ep_key, path)
);
CREATE INDEX IF NOT EXISTS idx_linked_subs_media ON linked_subtitles(anilist_id, ep_key);

CREATE TABLE IF NOT EXISTS jimaku_cache (
    cache_key   TEXT PRIMARY KEY,
    payload     TEXT NOT NULL,
    fetched_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS jimaku_retry_queue (
    anilist_id       INTEGER NOT NULL,
    ep_key           TEXT NOT NULL,
    video_path       TEXT NOT NULL,
    attempts         INTEGER NOT NULL DEFAULT 0,
    first_queued_at  INTEGER NOT NULL,
    next_retry_at    INTEGER NOT NULL,
    last_error       TEXT,
    PRIMARY KEY (anilist_id, ep_key)
);
CREATE INDEX IF NOT EXISTS idx_jimaku_retry_due ON jimaku_retry_queue(next_retry_at);

CREATE TABLE IF NOT EXISTS media_characters (
    anilist_id      INTEGER NOT NULL,
    character_id    INTEGER NOT NULL,
    role            TEXT NOT NULL,
    name_full       TEXT NOT NULL,
    name_native     TEXT,
    image_url       TEXT,
    va_id           INTEGER,
    va_name_full    TEXT,
    va_name_native  TEXT,
    va_image_url    TEXT,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (anilist_id, character_id)
);
CREATE INDEX IF NOT EXISTS idx_chars_va ON media_characters(va_id);

CREATE TABLE IF NOT EXISTS media_staff (
    anilist_id      INTEGER NOT NULL,
    staff_id        INTEGER NOT NULL,
    role            TEXT NOT NULL,
    name_full       TEXT NOT NULL,
    name_native     TEXT,
    image_url       TEXT,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (anilist_id, staff_id, role)
);
CREATE INDEX IF NOT EXISTS idx_staff_person ON media_staff(staff_id);

CREATE TABLE IF NOT EXISTS immersion_daily (
    day_key             TEXT PRIMARY KEY,
    active_seconds      INTEGER NOT NULL DEFAULT 0,
    lookup_count        INTEGER NOT NULL DEFAULT 0,
    words_tracked       INTEGER NOT NULL DEFAULT 0,
    episodes_completed  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS immersion_sessions (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    day_key         TEXT NOT NULL,
    anilist_id      INTEGER NOT NULL DEFAULT 0,
    ep_key          TEXT NOT NULL DEFAULT '',
    source_label    TEXT NOT NULL DEFAULT '',
    active_seconds  INTEGER NOT NULL DEFAULT 0,
    started_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    UNIQUE(day_key, anilist_id, ep_key)
);
CREATE INDEX IF NOT EXISTS idx_immersion_sessions_day ON immersion_sessions(day_key);
CREATE INDEX IF NOT EXISTS idx_immersion_sessions_media ON immersion_sessions(anilist_id);

CREATE TABLE IF NOT EXISTS immersion_words (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    expression        TEXT NOT NULL,
    reading           TEXT NOT NULL,
    matched_forms     TEXT NOT NULL DEFAULT '[]',
    status            TEXT NOT NULL DEFAULT 'learning',
    lookup_count      INTEGER NOT NULL DEFAULT 1,
    first_seen_at     INTEGER NOT NULL,
    last_seen_at      INTEGER NOT NULL,
    furigana_json     TEXT NOT NULL DEFAULT '[]',
    glossary_json     TEXT NOT NULL DEFAULT '[]',
    pitch_json        TEXT NOT NULL DEFAULT '[]',
    freq_json         TEXT NOT NULL DEFAULT '[]',
    pos_tags          TEXT NOT NULL DEFAULT '',
    srs_interval_days REAL NOT NULL DEFAULT 0,
    srs_reps          INTEGER NOT NULL DEFAULT 0,
    next_review_at    INTEGER,
    last_reviewed_at  INTEGER,
    anki_note_id      INTEGER,
    anki_mined_at     INTEGER,
    UNIQUE(expression, reading)
);
CREATE INDEX IF NOT EXISTS idx_immersion_words_count ON immersion_words(lookup_count DESC, last_seen_at DESC);
CREATE INDEX IF NOT EXISTS idx_immersion_words_status ON immersion_words(status);
CREATE INDEX IF NOT EXISTS idx_immersion_words_due ON immersion_words(status, next_review_at);
CREATE INDEX IF NOT EXISTS idx_immersion_words_anki ON immersion_words(anki_note_id);

CREATE TABLE IF NOT EXISTS immersion_contexts (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    word_id         INTEGER NOT NULL REFERENCES immersion_words(id) ON DELETE CASCADE,
    anilist_id      INTEGER,
    ep_key          TEXT,
    sentence        TEXT NOT NULL,
    matched_surface TEXT NOT NULL DEFAULT '',
    position_sec    REAL,
    sub_start_sec   REAL,
    sub_end_sec     REAL,
    audio_track_idx INTEGER,
    created_at      INTEGER NOT NULL,
    UNIQUE(word_id, sentence)
);
CREATE INDEX IF NOT EXISTS idx_immersion_contexts_word ON immersion_contexts(word_id, created_at DESC);

CREATE TABLE IF NOT EXISTS immersion_anilist_shows (
    anilist_id        INTEGER PRIMARY KEY,
    list_name         TEXT NOT NULL,
    title             TEXT NOT NULL,
    cover_url         TEXT,
    episodes_watched  INTEGER NOT NULL DEFAULT 0,
    duration_mins     INTEGER NOT NULL DEFAULT 24,
    active_seconds    INTEGER NOT NULL DEFAULT 0,
    updated_at        INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS indexers (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL DEFAULT 'rss', -- 'rss' | 'torznab'
    search_url      TEXT NOT NULL,               -- e.g. https://.../?q={query}
    rss_latest_url  TEXT,                        -- optional feed URL for airing polling
    api_key         TEXT,                        -- optional Torznab API key (redacted in backups)
    enabled         INTEGER NOT NULL DEFAULT 1,
    created_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS rss_subscriptions (
    anilist_id          INTEGER PRIMARY KEY,
    library_id          INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    target_folder       TEXT NOT NULL,
    query_term          TEXT NOT NULL,
    release_group       TEXT,
    resolution          TEXT DEFAULT '1080p',
    exclude_dub         INTEGER NOT NULL DEFAULT 1,
    last_episode_queued INTEGER NOT NULL DEFAULT 0,
    enabled             INTEGER NOT NULL DEFAULT 1,
    updated_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS qbit_downloads (
    info_hash          TEXT PRIMARY KEY,
    anilist_id         INTEGER NOT NULL,
    ep_key             TEXT,
    title              TEXT NOT NULL,
    save_path          TEXT NOT NULL,
    added_at           INTEGER NOT NULL,
    batch_mode         TEXT NOT NULL DEFAULT 'all',
    ep_start           INTEGER,
    ep_end             INTEGER,
    selected_eps_json  TEXT,
    priorities_applied INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_qbit_downloads_media ON qbit_downloads(anilist_id);

CREATE TABLE IF NOT EXISTS seadex_cache (
    anilist_id  INTEGER PRIMARY KEY,
    payload     TEXT NOT NULL,
    fetched_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS storage_protected_media (
    anilist_id   INTEGER PRIMARY KEY,
    protected_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS storage_auto_delete_queue (
    file_id      INTEGER PRIMARY KEY,
    anilist_id   INTEGER NOT NULL,
    ep_key       TEXT NOT NULL,
    path         TEXT NOT NULL,
    delete_after INTEGER NOT NULL,
    queued_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_auto_delete_due ON storage_auto_delete_queue(delete_after);

CREATE TABLE IF NOT EXISTS anki_mined_cards (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id          INTEGER NOT NULL DEFAULT 0,
    word_id             INTEGER REFERENCES immersion_words(id) ON DELETE SET NULL,
    anki_note_id        INTEGER NOT NULL UNIQUE,
    deck_name           TEXT NOT NULL,
    model_name          TEXT NOT NULL,
    card_style          TEXT NOT NULL DEFAULT 'vocab',
    expression          TEXT NOT NULL,
    reading             TEXT NOT NULL DEFAULT '',
    sentence            TEXT NOT NULL DEFAULT '',
    meaning             TEXT NOT NULL DEFAULT '',
    anilist_id          INTEGER,
    ep_key              TEXT,
    show_title          TEXT NOT NULL DEFAULT '',
    screenshot_file     TEXT,
    sentence_audio_file TEXT,
    word_audio_file     TEXT,
    reviewed            INTEGER NOT NULL DEFAULT 0,
    created_at          INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_anki_mined_session ON anki_mined_cards(session_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_anki_mined_created ON anki_mined_cards(created_at DESC);

CREATE TABLE IF NOT EXISTS study_scores (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    game_mode    TEXT NOT NULL,
    preset_key   TEXT NOT NULL,
    script       TEXT NOT NULL,
    score        INTEGER NOT NULL,
    accuracy_pct REAL NOT NULL,
    total_items  INTEGER NOT NULL,
    wrong_count  INTEGER NOT NULL,
    duration_ms  INTEGER NOT NULL,
    avg_ms       INTEGER NOT NULL,
    best_streak  INTEGER NOT NULL DEFAULT 0,
    wave_reached INTEGER NOT NULL DEFAULT 1,
    created_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_study_scores_board
    ON study_scores(game_mode, preset_key, score DESC, duration_ms ASC);
"#;

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    fill_random_bytes(&mut buf);
    buf
}

pub fn random_hex_token(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    fill_random_bytes(&mut buf);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(num_bytes * 2);
    for b in buf {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn fill_random_bytes(buf: &mut [u8]) {
    if buf.is_empty() {
        return;
    }
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                hAlgorithm: *mut std::ffi::c_void,
                pbBuffer: *mut u8,
                cbBuffer: u32,
                dwFlags: u32,
            ) -> i32;
        }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        for chunk in buf.chunks_mut(u32::MAX as usize) {
            let status = unsafe {
                BCryptGenRandom(
                    std::ptr::null_mut(),
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                )
            };
            assert_eq!(status, 0, "BCryptGenRandom failed with NTSTATUS {status:#x}");
        }
    }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        let mut f = std::fs::File::open("/dev/urandom").expect("failed to open /dev/urandom");
        f.read_exact(buf).expect("failed to read /dev/urandom");
    }
}

/// Redact sensitive query/log parameters (`api_key=`, `apikey=`, `token=`, `passkey=`, etc.).
pub fn redact_sensitive_text(s: &str) -> String {
    static RE_SECRET_PARAM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b(api_key|apikey|access_token|refresh_token|token|passkey|password|passwd|pwd|secret|auth)=([^&\s\x22\x27\)]+)",
        )
        .unwrap()
    });
    RE_SECRET_PARAM.replace_all(s, "$1=[REDACTED]").into_owned()
}

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )?;
    migrate(&conn)?;

    let data_dir = path.parent().unwrap_or(Path::new("."));
    let restored = restore_user_data_if_needed(&conn, data_dir).unwrap_or(false);
    let _ = seed_default_prefs_if_missing(&conn);
    if restored {
        crate::klog!("[kyomi] database was missing user data; restored from safety backup");
    }

    Ok(conn)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupLibrary {
    pub name: String,
    pub kind: String,
    pub folders: Vec<String>,
}

#[cfg(test)]
pub fn backup_user_data(conn: &Connection, data_dir: &Path) {
    crate::backup::write_safety_copy_conn(conn, data_dir);
}

pub fn restore_user_data_if_needed(conn: &Connection, data_dir: &Path) -> Result<bool> {
    crate::backup::restore_if_needed(conn, data_dir)
}

pub const DEFAULT_PREFS: &[(&str, &str)] = &[
    ("pref.player", "kyomi"),
    ("pref.audio_lang", "jpn"),
    ("pref.sub_lang", "jpn"),
    ("pref.sub_fallback", "eng"),
    ("pref.watched_threshold", "85"),
    ("pref.resume", "1"),
    ("pref.autoplay", "1"),
    ("pref.group_seasons", "1"),
    ("pref.auto_update", "1"),
    ("pref.folder_watcher", "1"),
    ("pref.minimize_to_tray", "1"),
    ("pref.discord_rpc", "1"),
    ("pref.discord_spoilers", "0"),
    ("pref.discord_buttons", "1"),
    ("pref.mpc_port", "13579"),
    ("pref.anilist_auto_scrobble", "1"),
    ("pref.airing_notifications", "1"),
    ("pref.jimaku_auto_sync", "1"),
    ("pref.jimaku_auto_retime", "1"),
    ("pref.local_subtitle_folders", "[]"),
    ("pref.immersion_daily_goal", "60"),
    ("pref.anilist_immersion_list", ""),
    // qBittorrent & RSS/Torznab downloader preferences
    ("pref.qbit_url", "http://127.0.0.1:8080"),
    ("pref.qbit_username", ""),
    ("pref.qbit_password", ""),
    ("pref.qbit_auto_launch", "1"),
    ("pref.seadex_badges", "1"),
    ("pref.rss_auto_poll", "1"),
    ("pref.download_quality", "1080p"),
    ("pref.download_exclude_dub", "1"),
    ("pref.smart_download_priority", "1"),
    // Kyomi Mobile LAN sync (iOS & Android)
    ("pref.mobile_last_url", ""),
    ("pref.mobile_recent_devices", "[]"),
    ("pref.ipad_last_url", ""),
    ("pref.ja_accents", "1"),
    ("pref.title_lang", "english"),
    // Unified Kyomi Player preferences (synced live to kyomi-player over --kyomi-rpc)
    ("pref.player_sub_font", ""),
    ("pref.player_sub_scale", "0.05"),
    ("pref.player_sub_offset", "0.025"),
    ("pref.player_sub_stroke", "11.0"),
    ("pref.player_sub_bg_alpha", "0"),
    ("pref.player_furigana", "0"),
    ("pref.player_furigana_ratio", "0.42"),
    ("pref.player_sub_auto_pause", "0"),
    ("pref.player_sub_cursor_show", "0"),
    ("pref.player_lookup_method", "hover"),
    ("pref.player_lookup_delay", "250"),
    ("pref.player_pause_on_hover", "1"),
    ("pref.player_popup_width", "440"),
    ("pref.player_popup_height", "320"),
    ("pref.player_glossary_style", "bullet"),
    ("pref.player_skip_oped_button", "1"),
    ("pref.player_auto_skip_oped", "0"),
    ("pref.player_preview_thumbs", "1"),
    ("pref.player_osc_duration", "2000"),
    ("pref.player_auto_fit", "0"),
    // Global Quick Dictionary Popup preferences
    ("pref.quick_dict_enabled", "1"),
    ("pref.quick_dict_shortcut", "Alt+Shift+D"),
    ("pref.quick_dict_corner", "bottom-right"),
    ("pref.quick_dict_hide_on_blur", "1"),
    // Storage Management preferences
    ("pref.storage_auto_delete_watched", "0"),
    ("pref.storage_auto_delete_delay", "immediate"),
    ("pref.storage_delete_mode", "trash"),
    // AnkiConnect Mining preferences
    ("pref.anki_enabled", "0"),
    ("pref.anki_url", "http://127.0.0.1:8765"),
    ("pref.anki_api_key", ""),
    ("pref.anki_deck", "Kyomi Mining"),
    ("pref.anki_model", "Kyomi Anime Card"),
    ("pref.anki_card_style", "vocab"),
    ("pref.anki_field_map", "{}"),
    ("pref.anki_tags", "kyomi anime"),
    ("pref.anki_allow_duplicates", "0"),
    ("pref.anki_include_screenshot", "1"),
    ("pref.anki_include_sentence_audio", "1"),
    ("pref.anki_include_word_audio", "1"),
    ("pref.anki_audio_pad_ms", "200"),
    ("pref.anki_screenshot_width", "1280"),
    ("pref.anki_ffmpeg_path", ""),
    ("pref.anki_recap_after_session", "1"),
    // Study Hub preferences
    ("pref.study_include_anki_in_selftest", "0"),
    ("pref.study_card_style", "vocab"),
];

pub fn seed_default_prefs_if_missing(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    {
        let mut stmt =
            tx.prepare_cached("INSERT OR IGNORE INTO settings(key, value) VALUES (?1, ?2)")?;
        for &(k, v) in DEFAULT_PREFS {
            stmt.execute(params![k, v])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn repair_fractional_local_files(tx: &Connection, include_unflagged: bool) -> Result<()> {
    // Only repair old automatic integer matches in `local_files`. History can belong to the
    // regular episode, so never move or delete `watch_state` or `watch_progress` based on the filename.
    let sql = if include_unflagged {
        "SELECT id, path, ep_key FROM local_files
         WHERE ep_key IS NOT NULL AND ep_key NOT GLOB '*[^0-9]*' AND ep_key != ''"
    } else {
        "SELECT id, path, ep_key FROM local_files
         WHERE parsed LIKE '%\"episode_fraction\":true%'
           AND ep_key IS NOT NULL AND ep_key NOT GLOB '*[^0-9]*' AND ep_key != ''"
    };
    let mut stmt = tx.prepare(sql)?;
    let candidates = stmt
        .query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, path, key) in candidates {
        let Some(name) = Path::new(&path).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let parsed = crate::parser::parse_filename(name);
        if parsed.episode_fraction && parsed.special.is_none() {
            if let (Some(n), Some(ep_key)) = (parsed.episode, parsed.canonical_episode_key()) {
                if n.to_string() == key {
                    tx.execute(
                        "UPDATE local_files SET ep_key = ?2, parsed = ?3 WHERE id = ?1",
                        params![id, ep_key, serde_json::to_string(&parsed)?],
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(&format!(
            "BEGIN; {SCHEMA_V1} PRAGMA user_version = 8; COMMIT;"
        ))?;
        return Ok(());
    }
    if version < 2 {
        for ddl in [
            "ALTER TABLE qbit_downloads ADD COLUMN batch_mode TEXT NOT NULL DEFAULT 'all'",
            "ALTER TABLE qbit_downloads ADD COLUMN ep_start INTEGER",
            "ALTER TABLE qbit_downloads ADD COLUMN ep_end INTEGER",
            "ALTER TABLE qbit_downloads ADD COLUMN selected_eps_json TEXT",
            "ALTER TABLE qbit_downloads ADD COLUMN priorities_applied INTEGER NOT NULL DEFAULT 0",
        ] {
            let _ = conn.execute(ddl, []);
        }
        // Migrate legacy `pref.ipad_last_url` to `pref.mobile_last_url` if non-empty
        if let Ok(Some(old_url)) = get_setting(conn, "pref.ipad_last_url") {
            if !old_url.trim().is_empty() {
                let has_new = get_setting(conn, "pref.mobile_last_url")
                    .ok()
                    .flatten()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                if !has_new {
                    let _ = set_setting(conn, "pref.mobile_last_url", old_url.trim());
                }
            }
        }
        conn.execute_batch("PRAGMA user_version = 2;")?;
    }
    if version < 3 {
        // Re-index `local_files` on next startup scan so multi-season batches (`S1 + S2`),
        // franchise movies (`Movie 01`, `Movie 02`), and prefixed Extras subfolders (`... - Extras`)
        // re-map cleanly without losing watch history, progress, subtitles, or manual matches.
        conn.execute_batch(
            "BEGIN;
             DELETE FROM local_files;
             UPDATE qbit_downloads SET priorities_applied = 0;
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    if version < 4 {
        // Repair auto-matched series packs that were previously matched to a Movie because they
        // also contained a Movies subfolder alongside regular numbered episodes, and re-index
        // files inside Movies / Openings & Endings subfolders so updated hints apply cleanly.
        conn.execute_batch(
            "BEGIN;
             UPDATE match_groups
             SET anilist_id = NULL, confidence = NULL, attempted = 0
             WHERE manual = 0
               AND anilist_id IN (SELECT anilist_id FROM media WHERE format = 'MOVIE')
               AND EXISTS (
                   SELECT 1 FROM local_files lf
                   WHERE lf.group_id = match_groups.id
                     AND lf.parsed LIKE '%\"episode\":%'
                     AND lf.parsed NOT LIKE '%\"episode\":null%'
                     AND lf.parsed LIKE '%\"special\":null%'
                     AND COALESCE(lf.special_hint, '') != 'extra'
               );
             DELETE FROM local_files
             WHERE group_id IN (SELECT id FROM match_groups WHERE anilist_id IS NULL AND manual = 0)
                OR LOWER(path) LIKE '%/movies/%'
                OR LOWER(path) LIKE '%\\movies\\%'
                OR LOWER(path) LIKE '% movies/%'
                OR LOWER(path) LIKE '% movies\\%'
                OR LOWER(path) LIKE '%openings & endings%'
                OR LOWER(path) LIKE '%openings and endings%';
             PRAGMA user_version = 4;
             COMMIT;",
        )?;
    }
    if version < 5 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS storage_protected_media (
                 anilist_id   INTEGER PRIMARY KEY,
                 protected_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS storage_auto_delete_queue (
                 file_id      INTEGER PRIMARY KEY,
                 anilist_id   INTEGER NOT NULL,
                 ep_key       TEXT NOT NULL,
                 path         TEXT NOT NULL,
                 delete_after INTEGER NOT NULL,
                 queued_at    INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_auto_delete_due ON storage_auto_delete_queue(delete_after);
             PRAGMA user_version = 5;
             COMMIT;",
        )?;
    }
    if version < 6 {
        for ddl in [
            "ALTER TABLE immersion_words ADD COLUMN srs_interval_days REAL NOT NULL DEFAULT 0",
            "ALTER TABLE immersion_words ADD COLUMN srs_reps INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE immersion_words ADD COLUMN next_review_at INTEGER",
            "ALTER TABLE immersion_words ADD COLUMN last_reviewed_at INTEGER",
            "ALTER TABLE immersion_words ADD COLUMN anki_note_id INTEGER",
            "ALTER TABLE immersion_words ADD COLUMN anki_mined_at INTEGER",
            "ALTER TABLE immersion_contexts ADD COLUMN sub_start_sec REAL",
            "ALTER TABLE immersion_contexts ADD COLUMN sub_end_sec REAL",
            "ALTER TABLE immersion_contexts ADD COLUMN audio_track_idx INTEGER",
        ] {
            let _ = conn.execute(ddl, []);
        }
        conn.execute_batch(
            "BEGIN;
             CREATE INDEX IF NOT EXISTS idx_immersion_words_due ON immersion_words(status, next_review_at);
             CREATE INDEX IF NOT EXISTS idx_immersion_words_anki ON immersion_words(anki_note_id);
             CREATE TABLE IF NOT EXISTS anki_mined_cards (
                 id                  INTEGER PRIMARY KEY AUTOINCREMENT,
                 session_id          INTEGER NOT NULL DEFAULT 0,
                 word_id             INTEGER REFERENCES immersion_words(id) ON DELETE SET NULL,
                 anki_note_id        INTEGER NOT NULL UNIQUE,
                 deck_name           TEXT NOT NULL,
                 model_name          TEXT NOT NULL,
                 card_style          TEXT NOT NULL DEFAULT 'vocab',
                 expression          TEXT NOT NULL,
                 reading             TEXT NOT NULL DEFAULT '',
                 sentence            TEXT NOT NULL DEFAULT '',
                 meaning             TEXT NOT NULL DEFAULT '',
                 anilist_id          INTEGER,
                 ep_key              TEXT,
                 show_title          TEXT NOT NULL DEFAULT '',
                 screenshot_file     TEXT,
                 sentence_audio_file TEXT,
                 word_audio_file     TEXT,
                 reviewed            INTEGER NOT NULL DEFAULT 0,
                 created_at          INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_anki_mined_session ON anki_mined_cards(session_id, created_at DESC);
             CREATE INDEX IF NOT EXISTS idx_anki_mined_created ON anki_mined_cards(created_at DESC);
             CREATE TABLE IF NOT EXISTS study_scores (
                 id           INTEGER PRIMARY KEY AUTOINCREMENT,
                 game_mode    TEXT NOT NULL,
                 preset_key   TEXT NOT NULL,
                 script       TEXT NOT NULL,
                 score        INTEGER NOT NULL,
                 accuracy_pct REAL NOT NULL,
                 total_items  INTEGER NOT NULL,
                 wrong_count  INTEGER NOT NULL,
                 duration_ms  INTEGER NOT NULL,
                 avg_ms       INTEGER NOT NULL,
                 best_streak  INTEGER NOT NULL DEFAULT 0,
                 wave_reached INTEGER NOT NULL DEFAULT 1,
                 created_at   INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_study_scores_board
                 ON study_scores(game_mode, preset_key, score DESC, duration_ms ASC);
             PRAGMA user_version = 6;
             COMMIT;",
        )?;
    }
    if version < 7 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "ALTER TABLE watch_progress ADD COLUMN updated_at_ms INTEGER;
             ALTER TABLE watch_state ADD COLUMN watched_at_ms INTEGER;",
        )?;
        repair_fractional_local_files(&tx, false)?;
        tx.pragma_update(None, "user_version", 7)?;
        tx.commit()?;
    }
    if version < 8 {
        let tx = conn.unchecked_transaction()?;
        repair_fractional_local_files(&tx, true)?;
        tx.pragma_update(None, "user_version", 8)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn migrate_for_tests(conn: &Connection) -> Result<()> {
    migrate(conn)
}

pub fn today_day_key() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn record_immersion_time(
    conn: &Connection,
    anilist_id: Option<i64>,
    ep_key: Option<&str>,
    source_label: Option<&str>,
    delta_seconds: i64,
) -> Result<()> {
    if delta_seconds <= 0 {
        return Ok(());
    }
    let day = today_day_key();
    let aid = anilist_id.unwrap_or(0);
    let ek = ep_key.unwrap_or("");
    let now_ts = now();

    let label = match source_label.filter(|s| !s.trim().is_empty()) {
        Some(s) => s.to_string(),
        None if aid > 0 => conn
            .query_row(
                "SELECT COALESCE(title_english, title_romaji, title_native, '') FROM media WHERE anilist_id = ?1",
                [aid],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_default(),
        None => "Manual Immersion".to_string(),
    };

    conn.execute(
        "INSERT INTO immersion_daily (day_key, active_seconds, lookup_count, words_tracked, episodes_completed)
         VALUES (?1, ?2, 0, 0, 0)
         ON CONFLICT(day_key) DO UPDATE SET active_seconds = active_seconds + excluded.active_seconds",
        params![day, delta_seconds],
    )?;

    conn.execute(
        "INSERT INTO immersion_sessions (day_key, anilist_id, ep_key, source_label, active_seconds, started_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT(day_key, anilist_id, ep_key) DO UPDATE SET
            active_seconds = active_seconds + excluded.active_seconds,
            source_label = CASE WHEN excluded.source_label != '' THEN excluded.source_label ELSE immersion_sessions.source_label END,
            updated_at = excluded.updated_at",
        params![day, aid, ek, label, delta_seconds, now_ts],
    )?;

    Ok(())
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct MediaLite {
    pub id: i64,
    pub id_mal: Option<i64>,
    pub title_romaji: Option<String>,
    pub title_english: Option<String>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<i64>,
    pub season_year: Option<u32>,
    pub start_date: Option<String>,
    pub next_airing_episode: Option<i64>,
    pub fetched_at: i64,
    pub episodes_fetched_at: Option<i64>,
}

pub fn media_lite(conn: &Connection, id: i64) -> Result<Option<MediaLite>> {
    Ok(conn
        .query_row(
            "SELECT anilist_id, id_mal, title_romaji, title_english, format, status, episodes, season_year, start_date, next_airing_episode, fetched_at, episodes_fetched_at
             FROM media WHERE anilist_id = ?1",
            [id],
            |r| {
                Ok(MediaLite {
                    id: r.get(0)?,
                    id_mal: r.get(1)?,
                    title_romaji: r.get(2)?,
                    title_english: r.get(3)?,
                    format: r.get(4)?,
                    status: r.get(5)?,
                    episodes: r.get(6)?,
                    season_year: r.get(7)?,
                    start_date: r.get(8)?,
                    next_airing_episode: r.get(9)?,
                    fetched_at: r.get(10)?,
                    episodes_fetched_at: r.get(11)?,
                })
            },
        )
        .optional()?)
}

#[derive(Debug, Clone)]
pub struct RelationLite {
    pub related_id: i64,
    pub relation_type: String,
    pub format: Option<String>,
    pub media_type: Option<String>,
    pub episodes: Option<i64>,
    pub title: Option<String>,
}

pub fn relations(conn: &Connection, id: i64) -> Result<Vec<RelationLite>> {
    let mut stmt = conn.prepare(
        "SELECT related_id, relation_type, format, media_type, episodes, title FROM media_relations WHERE anilist_id = ?1",
    )?;
    let rows = stmt
        .query_map([id], |r| {
            Ok(RelationLite {
                related_id: r.get(0)?,
                relation_type: r.get(1)?,
                format: r.get(2)?,
                media_type: r.get(3)?,
                episodes: r.get(4)?,
                title: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn episode_index(
    conn: &Connection,
    id: i64,
) -> Result<Vec<(String, Option<i64>, Option<i64>, Option<i64>, bool)>> {
    let mut stmt = conn.prepare(
        "SELECT ep_key, tvdb_season, tvdb_episode, absolute_number, is_special FROM episodes WHERE anilist_id = ?1",
    )?;
    let rows = stmt
        .query_map([id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, i64>(4)? != 0,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MediaTrackPref {
    pub audio_pref: Option<String>,
    pub sub_pref: Option<String>,
    pub sub_fallback: Option<String>,
}

pub fn get_media_track_pref(conn: &Connection, anilist_id: i64) -> Result<Option<MediaTrackPref>> {
    conn.query_row(
        "SELECT audio_pref, sub_pref, sub_fallback FROM media_track_prefs WHERE anilist_id = ?1",
        [anilist_id],
        |r| {
            Ok(MediaTrackPref {
                audio_pref: r.get(0)?,
                sub_pref: r.get(1)?,
                sub_fallback: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

pub fn set_media_track_pref(
    conn: &Connection,
    anilist_id: i64,
    pref: Option<MediaTrackPref>,
) -> Result<()> {
    match pref {
        Some(p) => {
            conn.execute(
                "INSERT INTO media_track_prefs (anilist_id, audio_pref, sub_pref, sub_fallback, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(anilist_id) DO UPDATE SET
                    audio_pref = excluded.audio_pref,
                    sub_pref = excluded.sub_pref,
                    sub_fallback = excluded.sub_fallback,
                    updated_at = excluded.updated_at",
                rusqlite::params![anilist_id, p.audio_pref, p.sub_pref, p.sub_fallback, now()],
            )?;
        }
        None => {
            conn.execute(
                "DELETE FROM media_track_prefs WHERE anilist_id = ?1",
                [anilist_id],
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Downloader & RSS Subscription CRUD Helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexerRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub search_url: String,
    pub rss_latest_url: Option<String>,
    pub has_api_key: bool,
    pub enabled: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RssSubscriptionRow {
    pub anilist_id: i64,
    pub library_id: i64,
    pub target_folder: String,
    pub query_term: String,
    pub release_group: Option<String>,
    pub resolution: String,
    pub exclude_dub: bool,
    pub last_episode_queued: i64,
    pub enabled: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QbitDownloadRow {
    pub info_hash: String,
    pub anilist_id: i64,
    pub ep_key: Option<String>,
    pub title: String,
    pub save_path: String,
    pub added_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_and_downloader_tables_crud() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        seed_default_prefs_if_missing(&conn).unwrap();

        assert_eq!(get_setting(&conn, "pref.player").unwrap(), Some("kyomi".into()));
        assert_eq!(get_setting(&conn, "pref.watched_threshold").unwrap(), Some("85".into()));

        // Libraries
        conn.execute(
            "INSERT INTO libraries (id, name, kind, created_at) VALUES (1, 'Anime', 'anime', ?1)",
            [now()],
        )
        .unwrap();

        // Indexers CRUD
        conn.execute(
            "INSERT INTO indexers (name, kind, search_url, rss_latest_url, api_key, enabled, created_at)
             VALUES ('Local Torznab', 'torznab', 'http://127.0.0.1:9696/1/api?t=search&q={query}', 'http://127.0.0.1:9696/1/api?t=tvsearch', 'super-secret-key', 1, ?1)",
            [now()],
        )
        .unwrap();
        let idx_count: i64 = conn.query_row("SELECT COUNT(*) FROM indexers", [], |r| r.get(0)).unwrap();
        assert_eq!(idx_count, 1);

        // RSS Subscriptions CRUD
        conn.execute(
            "INSERT INTO rss_subscriptions (anilist_id, library_id, target_folder, query_term, release_group, resolution, exclude_dub, last_episode_queued, enabled, updated_at)
             VALUES (154587, 1, 'D:\\Anime\\Sousou no Frieren', 'Sousou no Frieren', 'ReleaseGroup', '1080p', 1, 12, 1, ?1)",
            [now()],
        )
        .unwrap();
        let last_ep: i64 = conn
            .query_row("SELECT last_episode_queued FROM rss_subscriptions WHERE anilist_id = 154587", [], |r| r.get(0))
            .unwrap();
        assert_eq!(last_ep, 12);

        // qBittorrent Downloads CRUD
        conn.execute(
            "INSERT INTO qbit_downloads (info_hash, anilist_id, ep_key, title, save_path, added_at)
             VALUES ('0123456789abcdef0123456789abcdef01234567', 154587, '13', '[Group] Sousou no Frieren - 13 (1080p).mkv', 'D:\\Anime\\Sousou no Frieren', ?1)",
            [now()],
        )
        .unwrap();
        let dl_count: i64 = conn.query_row("SELECT COUNT(*) FROM qbit_downloads", [], |r| r.get(0)).unwrap();
        assert_eq!(dl_count, 1);

        // Redaction test
        let redacted = redact_sensitive_text("GET http://127.0.0.1:9696/api?apikey=mysecret123&q=frieren");
        assert!(!redacted.contains("mysecret123"));
        assert!(redacted.contains("apikey=[REDACTED]"));
    }

    #[test]
    fn backup_redacts_indexer_and_jimaku_secrets() {
        let temp_dir = std::env::temp_dir().join(format!("kyomi_db_test_{}", random_hex_token(6)));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let conn1 = Connection::open_in_memory().unwrap();
        migrate(&conn1).unwrap();
        set_setting(&conn1, "pref.jimaku_api_key", "secret-jimaku-token").unwrap();
        set_setting(&conn1, "pref.qbit_password", "secret-qbit-pass").unwrap();
        conn1
            .execute(
                "INSERT INTO libraries (id, name, kind, created_at) VALUES (1, 'Anime', 'anime', ?1)",
                [now()],
            )
            .unwrap();
        conn1
            .execute(
                "INSERT INTO library_folders (library_id, path) VALUES (1, 'D:\\Anime')",
                [],
            )
            .unwrap();
        conn1
            .execute(
                "INSERT INTO indexers (name, kind, search_url, api_key, enabled, created_at)
                 VALUES ('Local Prowlarr', 'torznab', 'http://127.0.0.1:9696/1/api?apikey=secret999&q={query}', 'secret999', 1, ?1)",
                [now()],
            )
            .unwrap();

        backup_user_data(&conn1, &temp_dir);
        let backup_file = temp_dir.join("kyomi_backup.json");
        assert!(backup_file.is_file());
        let raw_json = std::fs::read_to_string(&backup_file).unwrap();
        assert!(!raw_json.contains("secret-jimaku-token"));
        assert!(!raw_json.contains("secret-qbit-pass"));
        assert!(!raw_json.contains("secret999"));

        let conn2 = Connection::open_in_memory().unwrap();
        migrate(&conn2).unwrap();
        assert!(restore_user_data_if_needed(&conn2, &temp_dir).unwrap());
        let lib_name: String = conn2
            .query_row("SELECT name FROM libraries WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(lib_name, "Anime");

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn migrates_v5_to_v6_preserving_words_and_creating_study_anki_tables() {
        let conn = Connection::open_in_memory().unwrap();
        // Simulate an existing v5 database with pre-v6 immersion_words and immersion_contexts
        conn.execute_batch(
            "CREATE TABLE immersion_words (
                 id              INTEGER PRIMARY KEY AUTOINCREMENT,
                 expression      TEXT NOT NULL,
                 reading         TEXT NOT NULL,
                 matched_forms   TEXT NOT NULL DEFAULT '[]',
                 status          TEXT NOT NULL DEFAULT 'learning',
                 lookup_count    INTEGER NOT NULL DEFAULT 1,
                 first_seen_at   INTEGER NOT NULL,
                 last_seen_at    INTEGER NOT NULL,
                 furigana_json   TEXT NOT NULL DEFAULT '[]',
                 glossary_json   TEXT NOT NULL DEFAULT '[]',
                 pitch_json      TEXT NOT NULL DEFAULT '[]',
                 freq_json       TEXT NOT NULL DEFAULT '[]',
                 pos_tags        TEXT NOT NULL DEFAULT '',
                 UNIQUE(expression, reading)
             );
             CREATE TABLE immersion_contexts (
                 id              INTEGER PRIMARY KEY AUTOINCREMENT,
                 word_id         INTEGER NOT NULL REFERENCES immersion_words(id) ON DELETE CASCADE,
                 anilist_id      INTEGER,
                 ep_key          TEXT,
                 sentence        TEXT NOT NULL,
                 matched_surface TEXT NOT NULL DEFAULT '',
                 position_sec    REAL,
                 created_at      INTEGER NOT NULL,
                 UNIQUE(word_id, sentence)
             );
             CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO immersion_words (expression, reading, first_seen_at, last_seen_at)
             VALUES ('昼寝', 'ひるね', 1000, 1000);
             INSERT INTO immersion_contexts (word_id, anilist_id, ep_key, sentence, matched_surface, position_sec, created_at)
             VALUES (1, 154587, '1', '昼寝をしていた。', '昼寝', 42.5, 1000);
             CREATE TABLE local_files(id INTEGER, path TEXT, ep_key TEXT, parsed TEXT);
             INSERT INTO local_files VALUES(1, 'Series - 12.5.mkv', '12', '{\"episode_fraction\":true}');
             CREATE TABLE watch_progress (updated_at INTEGER);
             CREATE TABLE watch_state (watched_at INTEGER);
             PRAGMA user_version = 5;",
        )
        .unwrap();

        migrate(&conn).unwrap();
        seed_default_prefs_if_missing(&conn).unwrap();

        let ver: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(ver, 8);
        let key: String = conn.query_row("SELECT ep_key FROM local_files WHERE id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(key, "12.5");

        let (interval, reps, anki_id): (f64, i64, Option<i64>) = conn
            .query_row(
                "SELECT srs_interval_days, srs_reps, anki_note_id FROM immersion_words WHERE expression = '昼寝'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(interval, 0.0);
        assert_eq!(reps, 0);
        assert_eq!(anki_id, None);

        let (sub_s, sub_e, aid): (Option<f64>, Option<f64>, Option<i64>) = conn
            .query_row(
                "SELECT sub_start_sec, sub_end_sec, audio_track_idx FROM immersion_contexts WHERE word_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((sub_s, sub_e, aid), (None, None, None));

        conn.execute(
            "INSERT INTO anki_mined_cards (session_id, word_id, anki_note_id, deck_name, model_name, card_style, expression, reading, created_at)
             VALUES (7, 1, 999111, 'Kyomi Mining', 'Kyomi Anime Card', 'vocab', '昼寝', 'ひるね', 2000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO study_scores (game_mode, preset_key, script, score, accuracy_pct, total_items, wrong_count, duration_ms, avg_ms, best_streak, wave_reached, created_at)
             VALUES ('kana_full', 'hiragana:basic', 'hiragana', 4250, 97.8, 46, 1, 31200, 678, 28, 1, 2000)",
            [],
        )
        .unwrap();

        assert_eq!(get_setting(&conn, "pref.anki_card_style").unwrap(), Some("vocab".into()));
        assert_eq!(get_setting(&conn, "pref.study_card_style").unwrap(), Some("vocab".into()));
        assert_eq!(get_setting(&conn, "pref.study_include_anki_in_selftest").unwrap(), Some("0".into()));
    }

    #[test]
    fn migrates_v7_to_v8_repairs_fractional_local_files_without_touching_history_or_neighbors() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!("BEGIN; {SCHEMA_V1} PRAGMA user_version = 7; COMMIT;")).unwrap();
        conn.execute("INSERT INTO libraries (id, name, kind, created_at) VALUES (1, 'Anime', 'anime', 1)", []).unwrap();
        let rows = [
            (1, "C:/Anime/Show/Show.S01E12.1080p.mkv", "12", r#"{"episode":12,"episode_fraction":false}"#),
            (2, "C:/Anime/Show/Show.S01E12.5.1080p.mkv", "12", r#"{"episode":12,"episode_fraction":false}"#),
            (3, "C:/Anime/Show/Show S01E12.25.mkv", "12", r#"{"episode":12,"episode_fraction":false}"#),
            (4, "C:/Anime/Show/Show EP12.5.mkv", "12", r#"{"episode":12,"episode_fraction":false}"#),
            (5, "C:/Anime/Show/Show 1x12.5.mkv", "12", r#"{"episode":12,"episode_fraction":false}"#),
            (6, "C:/Anime/Show/Show.S01E01.23.976fps.mkv", "1", r#"{"episode":1,"episode_fraction":false}"#),
            (7, "C:/Anime/Show/Show.S01E01.5.1.mkv", "1", r#"{"episode":1,"episode_fraction":false}"#),
        ];
        for (id, path, ep_key, parsed) in rows {
            conn.execute(
                "INSERT INTO local_files (id, library_id, path, size, mtime, parsed, anilist_id, ep_key, added_at)
                 VALUES (?1, 1, ?2, 100, 1, ?3, 100, ?4, 1)",
                params![id, path, parsed, ep_key],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO watch_state (anilist_id, ep_key, watched_at, watched_at_ms) VALUES (100, '12', 10, 10000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO watch_progress (anilist_id, ep_key, position, duration, updated_at, updated_at_ms)
             VALUES (100, '12', 300.0, 1440.0, 10, 10000)",
            [],
        )
        .unwrap();

        migrate(&conn).unwrap();

        let ver: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(ver, 8);

        let key_for = |id: i64| -> String {
            conn.query_row("SELECT ep_key FROM local_files WHERE id = ?1", [id], |r| r.get(0)).unwrap()
        };
        assert_eq!(key_for(1), "12");
        assert_eq!(key_for(2), "12.5");
        assert_eq!(key_for(3), "12.25");
        assert_eq!(key_for(4), "12.5");
        assert_eq!(key_for(5), "12.5");
        assert_eq!(key_for(6), "1");
        assert_eq!(key_for(7), "1");

        // Repaired parsed JSON preserves canonical multi-digit fraction metadata.
        let parsed_25: crate::parser::Parsed = serde_json::from_str(
            &conn.query_row::<String, _, _>("SELECT parsed FROM local_files WHERE id = 3", [], |r| r.get(0)).unwrap(),
        )
        .unwrap();
        assert!(parsed_25.episode_fraction);
        assert_eq!(parsed_25.canonical_episode_key().as_deref(), Some("12.25"));

        // Watch history & progress for regular integer ep 12 are never moved or deleted.
        let ws_keys: Vec<String> = conn
            .prepare("SELECT ep_key FROM watch_state WHERE anilist_id = 100")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(ws_keys, vec!["12".to_string()]);
        let wp_keys: Vec<String> = conn
            .prepare("SELECT ep_key FROM watch_progress WHERE anilist_id = 100")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(wp_keys, vec!["12".to_string()]);
    }
}
