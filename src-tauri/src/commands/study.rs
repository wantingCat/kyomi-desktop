//! Study Hub commands: Japanese pronunciation audio cache, 3-button Zero-Config SRS reviews,
//! and Kana Practice / Kotoba Rush highscore leaderboards.

use crate::commands::{err, CmdResult, St};
use crate::db;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

const DAY_SECS: i64 = 86_400;
const AGAIN_DELAY_SECS: i64 = 600; // 10 minutes (or end of session, whichever comes first)

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordReviewResult {
    pub word_id: i64,
    pub status: String,
    pub srs_reps: i64,
    pub srs_interval_days: f64,
    pub next_review_at: Option<i64>,
    pub last_reviewed_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitStudyScoreInput {
    pub game_mode: String,
    pub preset_key: String,
    pub script: String,
    pub score: i64,
    pub accuracy_pct: f64,
    pub total_items: i64,
    pub wrong_count: i64,
    pub duration_ms: i64,
    pub avg_ms: i64,
    #[serde(default)]
    pub best_streak: i64,
    #[serde(default = "default_wave")]
    pub wave_reached: i64,
}

fn default_wave() -> i64 {
    1
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyScoreRow {
    pub id: i64,
    pub game_mode: String,
    pub preset_key: String,
    pub script: String,
    pub score: i64,
    pub accuracy_pct: f64,
    pub total_items: i64,
    pub wrong_count: i64,
    pub duration_ms: i64,
    pub avg_ms: i64,
    pub best_streak: i64,
    pub wave_reached: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitStudyScoreResult {
    pub entry: StudyScoreRow,
    pub is_new_high_score: bool,
    pub rank: usize,
    pub previous_best: Option<i64>,
    pub leaderboard: Vec<StudyScoreRow>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyPersonalBest {
    pub game_mode: String,
    pub preset_key: String,
    pub best_score: i64,
    pub best_accuracy_pct: f64,
    pub best_duration_ms: i64,
    pub plays: i64,
}

/// Pure 3-button Zero-Config SRS progression:
/// - `again`: resets reps/interval and schedules 10 minutes later (active session re-queues at 10m or session end).
/// - `good`: fixed ladder `1d -> 3d -> 7d -> 14d -> 30d`, then doubles up to a 90d cap.
/// - `known`: graduates the word to `known` and clears `next_review_at`.
pub fn compute_next_srs(
    current_reps: i64,
    current_interval_days: f64,
    rating: &str,
    now_ts: i64,
) -> (&'static str, i64, f64, Option<i64>) {
    match rating.trim().to_ascii_lowercase().as_str() {
        "known" => {
            let next_reps = current_reps.saturating_add(1).max(1);
            let next_interval = current_interval_days.max(30.0);
            ("known", next_reps, next_interval, None)
        }
        "good" => {
            let next_reps = current_reps.saturating_add(1).max(1);
            let next_interval = match next_reps {
                1 => 1.0,
                2 => 3.0,
                3 => 7.0,
                4 => 14.0,
                5 => 30.0,
                _ => (current_interval_days.max(30.0) * 2.0).clamp(30.0, 90.0),
            };
            let due_at = now_ts + (next_interval * DAY_SECS as f64).round() as i64;
            ("learning", next_reps, next_interval, Some(due_at))
        }
        _ => ("learning", 0, 0.0, Some(now_ts + AGAIN_DELAY_SECS)),
    }
}

pub fn record_word_review_conn(
    conn: &Connection,
    word_id: i64,
    rating: &str,
    now_ts: i64,
) -> CmdResult<WordReviewResult> {
    let (cur_reps, cur_interval): (i64, f64) = conn
        .query_row(
            "SELECT srs_reps, srs_interval_days FROM immersion_words WHERE id = ?1",
            [word_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| "Word not found in Vocabulary Bank".to_string())?;

    let (next_status, next_reps, next_interval, next_review_at) =
        compute_next_srs(cur_reps, cur_interval, rating, now_ts);

    conn.execute(
        "UPDATE immersion_words
         SET status = ?1,
             srs_reps = ?2,
             srs_interval_days = ?3,
             next_review_at = ?4,
             last_reviewed_at = ?5
         WHERE id = ?6",
        params![
            next_status,
            next_reps,
            next_interval,
            next_review_at,
            now_ts,
            word_id
        ],
    )
    .map_err(err)?;

    Ok(WordReviewResult {
        word_id,
        status: next_status.to_string(),
        srs_reps: next_reps,
        srs_interval_days: next_interval,
        next_review_at,
        last_reviewed_at: now_ts,
    })
}

fn validate_game_mode(mode: &str) -> CmdResult<&'static str> {
    match mode.trim() {
        "kana_full" => Ok("kana_full"),
        "kana_blitz" => Ok("kana_blitz"),
        "rush_kana" => Ok("rush_kana"),
        "rush_vocab" => Ok("rush_vocab"),
        other => Err(format!("Unsupported study game mode: {other}")),
    }
}

fn query_leaderboard_conn(
    conn: &Connection,
    game_mode: &str,
    preset_key: &str,
    limit: usize,
) -> CmdResult<Vec<StudyScoreRow>> {
    let lim = (limit.clamp(1, 50)) as i64;
    let mut stmt = conn
        .prepare(
            "SELECT id, game_mode, preset_key, script, score, accuracy_pct, total_items,
                    wrong_count, duration_ms, avg_ms, best_streak, wave_reached, created_at
             FROM study_scores
             WHERE game_mode = ?1 AND preset_key = ?2
             ORDER BY score DESC, duration_ms ASC, created_at ASC
             LIMIT ?3",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map(params![game_mode, preset_key, lim], |r| {
            Ok(StudyScoreRow {
                id: r.get(0)?,
                game_mode: r.get(1)?,
                preset_key: r.get(2)?,
                script: r.get(3)?,
                score: r.get(4)?,
                accuracy_pct: r.get(5)?,
                total_items: r.get(6)?,
                wrong_count: r.get(7)?,
                duration_ms: r.get(8)?,
                avg_ms: r.get(9)?,
                best_streak: r.get(10)?,
                wave_reached: r.get(11)?,
                created_at: r.get(12)?,
            })
        })
        .map_err(err)?;
    Ok(rows.flatten().collect())
}

pub fn submit_study_score_conn(
    conn: &Connection,
    input: SubmitStudyScoreInput,
    now_ts: i64,
) -> CmdResult<SubmitStudyScoreResult> {
    let mode = validate_game_mode(&input.game_mode)?;
    let preset = input.preset_key.trim();
    if preset.is_empty() || preset.len() > 160 {
        return Err("Invalid preset key".into());
    }
    let script = input.script.trim();
    if script.is_empty() || script.len() > 32 {
        return Err("Invalid script label".into());
    }

    let previous_best: Option<i64> = conn
        .query_row(
            "SELECT MAX(score) FROM study_scores WHERE game_mode = ?1 AND preset_key = ?2",
            params![mode, preset],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let clean_score = input.score.max(0);
    let clean_acc = input.accuracy_pct.clamp(0.0, 100.0);
    let clean_total = input.total_items.max(0);
    let clean_wrong = input.wrong_count.max(0);
    let clean_dur = input.duration_ms.max(0);
    let clean_avg = input.avg_ms.max(0);
    let clean_streak = input.best_streak.max(0);
    let clean_wave = input.wave_reached.max(1);

    conn.execute(
        "INSERT INTO study_scores
         (game_mode, preset_key, script, score, accuracy_pct, total_items, wrong_count,
          duration_ms, avg_ms, best_streak, wave_reached, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            mode,
            preset,
            script,
            clean_score,
            clean_acc,
            clean_total,
            clean_wrong,
            clean_dur,
            clean_avg,
            clean_streak,
            clean_wave,
            now_ts
        ],
    )
    .map_err(err)?;
    let inserted_id = conn.last_insert_rowid();

    // Keep Top 50 per (game_mode, preset_key) so SQLite stays compact forever.
    let _ = conn.execute(
        "DELETE FROM study_scores
         WHERE game_mode = ?1 AND preset_key = ?2
           AND id NOT IN (
               SELECT id FROM study_scores
               WHERE game_mode = ?1 AND preset_key = ?2
               ORDER BY score DESC, duration_ms ASC, created_at ASC
               LIMIT 50
           )",
        params![mode, preset],
    );

    let leaderboard = query_leaderboard_conn(conn, mode, preset, 10)?;
    let rank = leaderboard
        .iter()
        .position(|r| r.id == inserted_id)
        .map(|i| i + 1)
        .unwrap_or(0);
    let is_new_high_score = clean_score > 0
        && match previous_best {
            Some(prev) => clean_score > prev,
            None => true,
        };

    let entry = StudyScoreRow {
        id: inserted_id,
        game_mode: mode.to_string(),
        preset_key: preset.to_string(),
        script: script.to_string(),
        score: clean_score,
        accuracy_pct: clean_acc,
        total_items: clean_total,
        wrong_count: clean_wrong,
        duration_ms: clean_dur,
        avg_ms: clean_avg,
        best_streak: clean_streak,
        wave_reached: clean_wave,
        created_at: now_ts,
    };

    Ok(SubmitStudyScoreResult {
        entry,
        is_new_high_score,
        rank,
        previous_best,
        leaderboard,
    })
}

#[tauri::command]
pub async fn get_japanese_audio(
    st: St<'_>,
    text: String,
    reading: Option<String>,
) -> CmdResult<crate::audio::AudioResult> {
    crate::audio::fetch_or_cache_japanese_audio(
        &st.data_dir,
        &st.providers.http,
        &text,
        reading.as_deref(),
    )
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn record_word_review(
    app: AppHandle,
    st: St<'_>,
    word_id: i64,
    rating: String,
) -> CmdResult<WordReviewResult> {
    let res = record_word_review_conn(&st.db(), word_id, &rating, db::now())?;
    crate::backup::mark_dirty();
    let _ = app.emit("immersion-changed", ());
    Ok(res)
}

#[tauri::command]
pub async fn submit_study_score(
    st: St<'_>,
    input: SubmitStudyScoreInput,
) -> CmdResult<SubmitStudyScoreResult> {
    let res = submit_study_score_conn(&st.db(), input, db::now())?;
    crate::backup::mark_dirty();
    Ok(res)
}

#[tauri::command]
pub async fn get_study_leaderboard(
    st: St<'_>,
    game_mode: String,
    preset_key: String,
    limit: Option<usize>,
) -> CmdResult<Vec<StudyScoreRow>> {
    let mode = validate_game_mode(&game_mode)?;
    query_leaderboard_conn(&st.db_read(), mode, preset_key.trim(), limit.unwrap_or(10))
}

#[tauri::command]
pub async fn get_study_personal_bests(
    st: St<'_>,
    game_mode: Option<String>,
) -> CmdResult<Vec<StudyPersonalBest>> {
    let conn = st.db_read();
    let filter_mode = match game_mode.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => Some(validate_game_mode(m)?),
        None => None,
    };
    let sql = if filter_mode.is_some() {
        "SELECT game_mode, preset_key, MAX(score), MAX(accuracy_pct), MIN(duration_ms), COUNT(*)
         FROM study_scores
         WHERE game_mode = ?1
         GROUP BY game_mode, preset_key
         ORDER BY MAX(score) DESC"
    } else {
        "SELECT game_mode, preset_key, MAX(score), MAX(accuracy_pct), MIN(duration_ms), COUNT(*)
         FROM study_scores
         GROUP BY game_mode, preset_key
         ORDER BY MAX(score) DESC"
    };
    let mut stmt = conn.prepare(sql).map_err(err)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<StudyPersonalBest> {
        Ok(StudyPersonalBest {
            game_mode: r.get(0)?,
            preset_key: r.get(1)?,
            best_score: r.get(2)?,
            best_accuracy_pct: r.get(3)?,
            best_duration_ms: r.get(4)?,
            plays: r.get(5)?,
        })
    };
    let out: Vec<StudyPersonalBest> = if let Some(m) = filter_mode {
        stmt.query_map([m], map_row).map_err(err)?.flatten().collect()
    } else {
        stmt.query_map([], map_row).map_err(err)?.flatten().collect()
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&conn).unwrap();
        conn
    }

    #[test]
    fn zero_config_srs_progression_follows_ladder_and_graduates() {
        let conn = test_db();
        conn.execute(
            "INSERT INTO immersion_words (expression, reading, first_seen_at, last_seen_at)
             VALUES ('魔法', 'まほう', 1000, 1000)",
            [],
        )
        .unwrap();
        let word_id = conn.last_insert_rowid();
        let t0 = 10_000_000;

        // Good #1 -> 1d
        let r1 = record_word_review_conn(&conn, word_id, "good", t0).unwrap();
        assert_eq!(r1.status, "learning");
        assert_eq!(r1.srs_reps, 1);
        assert_eq!(r1.srs_interval_days, 1.0);
        assert_eq!(r1.next_review_at, Some(t0 + DAY_SECS));

        // Good #2 -> 3d, #3 -> 7d, #4 -> 14d, #5 -> 30d, #6 -> 60d, #7 -> 90d cap
        let expected = [(2, 3.0), (3, 7.0), (4, 14.0), (5, 30.0), (6, 60.0), (7, 90.0)];
        for (exp_reps, exp_days) in expected {
            let r = record_word_review_conn(&conn, word_id, "good", t0).unwrap();
            assert_eq!(r.srs_reps, exp_reps);
            assert_eq!(r.srs_interval_days, exp_days);
        }

        // Again -> resets reps & schedules 10 minutes later
        let ra = record_word_review_conn(&conn, word_id, "again", t0).unwrap();
        assert_eq!(ra.status, "learning");
        assert_eq!(ra.srs_reps, 0);
        assert_eq!(ra.srs_interval_days, 0.0);
        assert_eq!(ra.next_review_at, Some(t0 + AGAIN_DELAY_SECS));

        // Known -> graduates out of study queue
        let rk = record_word_review_conn(&conn, word_id, "known", t0).unwrap();
        assert_eq!(rk.status, "known");
        assert_eq!(rk.next_review_at, None);
    }

    #[test]
    fn study_leaderboard_ranks_and_detects_personal_bests() {
        let conn = test_db();
        let make = |score: i64, dur: i64| SubmitStudyScoreInput {
            game_mode: "kana_full".into(),
            preset_key: "hiragana:basic".into(),
            script: "hiragana".into(),
            score,
            accuracy_pct: 96.0,
            total_items: 46,
            wrong_count: 2,
            duration_ms: dur,
            avg_ms: dur / 46,
            best_streak: 22,
            wave_reached: 1,
        };

        let first = submit_study_score_conn(&conn, make(3000, 35_000), 1000).unwrap();
        assert!(first.is_new_high_score);
        assert_eq!(first.rank, 1);
        assert_eq!(first.previous_best, None);

        let lower = submit_study_score_conn(&conn, make(2500, 40_000), 1010).unwrap();
        assert!(!lower.is_new_high_score);
        assert_eq!(lower.rank, 2);
        assert_eq!(lower.previous_best, Some(3000));

        let best = submit_study_score_conn(&conn, make(4100, 28_000), 1020).unwrap();
        assert!(best.is_new_high_score);
        assert_eq!(best.rank, 1);
        assert_eq!(best.previous_best, Some(3000));
        assert_eq!(best.leaderboard.len(), 3);
        assert_eq!(best.leaderboard[0].score, 4100);
        assert_eq!(best.leaderboard[1].score, 3000);
        assert_eq!(best.leaderboard[2].score, 2500);
    }
}
