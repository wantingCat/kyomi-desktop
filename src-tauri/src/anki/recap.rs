use super::*;

// ---------------------------------------------------------------------------
// Post-Session Recap Queries, Media Preview, Edit & Delete Sync
// ---------------------------------------------------------------------------

fn row_to_mined_card(r: &rusqlite::Row<'_>) -> rusqlite::Result<AnkiMinedCardItem> {
    Ok(AnkiMinedCardItem {
        id: r.get(0)?,
        session_id: r.get(1)?,
        word_id: r.get(2)?,
        anki_note_id: r.get(3)?,
        deck_name: r.get(4)?,
        model_name: r.get(5)?,
        card_style: r.get(6)?,
        expression: r.get(7)?,
        reading: r.get(8)?,
        sentence: r.get(9)?,
        meaning: r.get(10)?,
        anilist_id: r.get(11)?,
        ep_key: r.get(12)?,
        show_title: r.get(13)?,
        screenshot_file: r.get(14)?,
        sentence_audio_file: r.get(15)?,
        word_audio_file: r.get(16)?,
        reviewed: r.get::<_, i64>(17)? != 0,
        created_at: r.get(18)?,
    })
}

pub fn list_session_recap_cards(conn: &Connection, session_id: i64) -> Result<Vec<AnkiMinedCardItem>> {
    let mut stmt = conn.prepare(
        "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
         FROM anki_mined_cards
         WHERE session_id = ?1
         ORDER BY created_at ASC",
    )?;
    let rows = stmt
        .query_map([session_id], row_to_mined_card)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_recent_mined_cards(conn: &Connection, limit: i64) -> Result<Vec<AnkiMinedCardItem>> {
    let cap = limit.clamp(1, 100);
    let mut stmt = conn.prepare(
        "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
         FROM anki_mined_cards
         ORDER BY created_at DESC
         LIMIT ?1",
    )?;
    let rows = stmt
        .query_map([cap], row_to_mined_card)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn count_unreviewed_session_cards(conn: &Connection, session_id: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM anki_mined_cards WHERE session_id = ?1 AND reviewed = 0",
        [session_id],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

pub async fn get_media_data_url(st: &AppState, filename: &str) -> Result<Option<String>> {
    let clean = filename.trim();
    if clean.is_empty() {
        return Ok(None);
    }
    let cfg = load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg)?;
    let Some(b64) = client.retrieve_media_file(clean).await? else {
        return Ok(None);
    };
    let lower = clean.to_ascii_lowercase();
    let mime = if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else if lower.ends_with(".ogg") || lower.ends_with(".opus") {
        "audio/ogg"
    } else {
        "application/octet-stream"
    };
    Ok(Some(format!("data:{mime};base64,{b64}")))
}

pub async fn update_mined_card(st: &AppState, input: UpdateMinedCardInput) -> Result<AnkiMinedCardItem> {
    let existing: AnkiMinedCardItem = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                    expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                    screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
             FROM anki_mined_cards WHERE id = ?1",
            [input.card_id],
            row_to_mined_card,
        )
        .optional()?
        .ok_or_else(|| anyhow!("Mined card #{} not found", input.card_id))?
    };

    let cfg = load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg)?;
    let model_fields = client.model_field_names(&existing.model_name).await?;
    let fmap = resolve_effective_field_map(&cfg, &model_fields);

    let expr = input.expression.trim().to_string();
    let reading = input.reading.trim().to_string();
    let sentence = input.sentence.trim().to_string();
    let meaning = input.meaning.trim().to_string();
    let card_style = if input.card_style == "sentence" {
        "sentence".to_string()
    } else {
        "vocab".to_string()
    };

    let gloss_lines: Vec<String> = meaning
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();

    let mut patch: HashMap<String, String> = HashMap::new();
    if let Some(f) = fmap.get("expression") {
        patch.insert(f.clone(), escape_html(&expr));
    }
    if let Some(f) = fmap.get("reading") {
        patch.insert(f.clone(), escape_html(&reading));
    }
    if let Some(f) = fmap.get("furigana") {
        patch.insert(f.clone(), build_furigana_html(&expr, &reading, &[]));
    }
    if let Some(f) = fmap.get("sentence") {
        patch.insert(f.clone(), highlight_sentence_html(&sentence, None, &expr));
    }
    if let Some(f) = fmap.get("meaning") {
        patch.insert(f.clone(), format_glossary_html(&gloss_lines));
    }
    if let Some(f) = fmap.get("sentenceCard") {
        patch.insert(
            f.clone(),
            if card_style == "sentence" && !sentence.is_empty() {
                "1".into()
            } else {
                String::new()
            },
        );
    }

    if !patch.is_empty() {
        client.update_note_fields(existing.anki_note_id, &patch).await?;
    }

    let conn = st.db();
    conn.execute(
        "UPDATE anki_mined_cards
         SET expression = ?1, reading = ?2, sentence = ?3, meaning = ?4, card_style = ?5
         WHERE id = ?6",
        params![expr, reading, sentence, meaning, card_style, input.card_id],
    )?;

    let updated = conn.query_row(
        "SELECT id, session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
         FROM anki_mined_cards WHERE id = ?1",
        [input.card_id],
        row_to_mined_card,
    )?;
    Ok(updated)
}

pub async fn delete_mined_card(st: &AppState, card_id: i64) -> Result<()> {
    let row: Option<(i64, Option<i64>)> = {
        let conn = st.db_read();
        conn.query_row(
            "SELECT anki_note_id, word_id FROM anki_mined_cards WHERE id = ?1",
            [card_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
    };
    let Some((anki_note_id, word_id)) = row else {
        return Ok(());
    };

    let cfg = load_config(&st.db_read());
    if let Ok(client) = AnkiClient::from_config(&cfg) {
        let _ = client.delete_notes(&[anki_note_id]).await;
    }

    let conn = st.db();
    conn.execute("DELETE FROM anki_mined_cards WHERE id = ?1", [card_id])?;
    if let Some(wid) = word_id {
        let _ = conn.execute(
            "UPDATE immersion_words SET anki_note_id = NULL, anki_mined_at = NULL WHERE id = ?1 AND anki_note_id = ?2",
            params![wid, anki_note_id],
        );
    } else {
        let _ = conn.execute(
            "UPDATE immersion_words SET anki_note_id = NULL, anki_mined_at = NULL WHERE anki_note_id = ?1",
            [anki_note_id],
        );
    }
    Ok(())
}
