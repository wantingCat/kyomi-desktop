use super::*;

// ---------------------------------------------------------------------------
// Progress storage
// ---------------------------------------------------------------------------

/// Saved (position, duration) in seconds.
pub fn saved_progress(conn: &Connection, anilist_id: i64, ep_key: &str) -> Option<(f64, f64)> {
    conn.query_row(
        "SELECT position, duration FROM watch_progress WHERE anilist_id = ?1 AND ep_key = ?2",
        params![anilist_id, ep_key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .ok()
    .flatten()
}

pub(super) fn save_progress(conn: &Connection, ep: &Ep, pos: f64, dur: f64) {
    if ep.ep_key.starts_with("extra:") {
        return;
    }
    let _ = conn.execute(
        "INSERT INTO watch_progress (anilist_id, ep_key, position, duration, updated_at, updated_at_ms) VALUES (?1, ?2, ?3, ?4, ?5 / 1000, ?5)
         ON CONFLICT(anilist_id, ep_key) DO UPDATE SET position = excluded.position, duration = excluded.duration,
           updated_at = excluded.updated_at, updated_at_ms = excluded.updated_at_ms",
        params![ep.anilist_id, ep.ep_key, pos, dur, chrono::Utc::now().timestamp_millis()],
    );
    crate::backup::mark_dirty();
}

pub(super) fn mark_watched(conn: &Connection, ep: &Ep) {
    if ep.ep_key.starts_with("extra:") {
        return;
    }
    let completed_ms = chrono::Utc::now().timestamp_millis();
    let inserted = conn
        .execute(
            "INSERT OR IGNORE INTO watch_state (anilist_id, ep_key, watched_at, watched_at_ms) VALUES (?1, ?2, ?3 / 1000, ?3)",
            params![ep.anilist_id, ep.ep_key, completed_ms],
        )
        .unwrap_or(0);
    if inserted == 0 {
        // A rewatch has a new completion time but is not a new lifetime episode.
        let _ = conn.execute(
            "UPDATE watch_state SET watched_at = ?3 / 1000, watched_at_ms = ?3
             WHERE anilist_id = ?1 AND ep_key = ?2",
            params![ep.anilist_id, ep.ep_key, completed_ms],
        );
    } else {
        let _ = conn.execute(
            "INSERT INTO immersion_daily (day_key, active_seconds, lookup_count, words_tracked, episodes_completed)
             VALUES (?1, 0, 0, 0, 1)
             ON CONFLICT(day_key) DO UPDATE SET episodes_completed = episodes_completed + 1",
            params![db::today_day_key()],
        );
    }
    let _ = conn.execute(
        "DELETE FROM watch_progress WHERE anilist_id = ?1 AND ep_key = ?2",
        params![ep.anilist_id, ep.ep_key],
    );
    crate::backup::mark_dirty();
}

/// Whether a position counts as "watched" for a given threshold.
pub fn reached(pos: f64, dur: f64, threshold: f64) -> bool {
    dur > 0.0 && pos / dur >= threshold
}

/// Where to start: resume saved progress unless it's trivially short or basically finished.
pub fn resume_point(saved: Option<(f64, f64)>, threshold: f64) -> f64 {
    match saved {
        Some((pos, dur)) if pos > 15.0 && !reached(pos, dur, threshold) => (pos - 3.0).max(0.0),
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------
// Episodes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ep {
    pub anilist_id: i64,
    pub ep_key: String,
    pub path: String,
}

fn first_owned_episode_after(conn: &Connection, id: i64, after: i64) -> Option<Ep> {
    conn.query_row(
        "SELECT ep_key, path FROM local_files
         WHERE anilist_id = ?1 AND ep_key IS NOT NULL AND ep_key NOT GLOB '*[^0-9]*' AND ep_key != ''
           AND CAST(ep_key AS INTEGER) > ?2
         ORDER BY CAST(ep_key AS INTEGER), path LIMIT 1",
        params![id, after],
        |r| Ok(Ep { anilist_id: id, ep_key: r.get(0)?, path: r.get(1)? }),
    )
    .optional()
    .ok()
    .flatten()
}

fn next_after_episode_number(ep_key: &str) -> Option<i64> {
    if let Ok(n) = ep_key.parse::<i64>() {
        return Some(n);
    }
    let (whole, frac) = ep_key.split_once('.')?;
    if !whole.is_empty()
        && !frac.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
    {
        return whole.parse::<i64>().ok();
    }
    None
}

/// Variant of `next_episode` accepting a preloaded franchise map to avoid repeated full-graph queries (`H-22`).
pub fn next_episode_with_franchises(
    conn: &Connection,
    cur: &Ep,
    franchises: &HashMap<i64, franchise::Placement>,
) -> Option<Ep> {
    let num = next_after_episode_number(&cur.ep_key)?;
    if let Some(e) = first_owned_episode_after(conn, cur.anilist_id, num) {
        return Some(e);
    }
    let me = franchises.get(&cur.anilist_id)?;
    let mut later: Vec<(usize, i64)> = franchises
        .iter()
        .filter(|(_, p)| p.root == me.root && p.index > me.index)
        .map(|(id, p)| (p.index, *id))
        .collect();
    later.sort();
    later
        .into_iter()
        .find_map(|(_, id)| first_owned_episode_after(conn, id, 0))
}

/// The next owned regular episode after `cur` — in the same entry, else the first one of the next
/// owned season / movie of the franchise.
pub fn next_episode(conn: &Connection, cur: &Ep) -> Option<Ep> {
    let num = next_after_episode_number(&cur.ep_key)?; // specials ("S1") have no "next"
    if let Some(e) = first_owned_episode_after(conn, cur.anilist_id, num) {
        return Some(e);
    }
    let map = franchise::load(conn).ok()?;
    next_episode_with_franchises(conn, cur, &map)
}
