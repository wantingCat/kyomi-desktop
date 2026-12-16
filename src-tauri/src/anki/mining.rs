use super::*;

// ---------------------------------------------------------------------------
// Full Card Mining Pipeline (Used by Desktop UI, Quick Dict, and Live Player RPC)
// ---------------------------------------------------------------------------

pub(super) fn resolve_effective_field_map(cfg: &AnkiConfig, model_fields: &[String]) -> HashMap<String, String> {
    if !cfg.field_map.is_empty() {
        let valid: HashMap<String, String> = cfg
            .field_map
            .iter()
            .filter(|(_, target)| !target.trim().is_empty() && model_fields.iter().any(|f| f == *target))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !valid.is_empty() {
            return valid;
        }
    }
    guess_field_map(model_fields)
}

fn resolve_show_title(conn: &Connection, anilist_id: Option<i64>, ep_key: Option<&str>) -> String {
    let Some(aid) = anilist_id else {
        return String::new();
    };
    let title: String = conn
        .query_row(
            "SELECT COALESCE(title_english, title_romaji, title_native, '') FROM media WHERE anilist_id = ?1",
            [aid],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if title.is_empty() {
        return String::new();
    }
    match ep_key.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ek) => format!("{title} · Ep {ek}"),
        None => title,
    }
}

fn resolve_video_path_from_db(conn: &Connection, anilist_id: Option<i64>, ep_key: Option<&str>) -> Option<String> {
    let (Some(aid), Some(ek)) = (anilist_id, ep_key) else {
        return None;
    };
    let path: Option<String> = conn
        .query_row(
            "SELECT path FROM local_files WHERE anilist_id = ?1 AND ep_key = ?2 LIMIT 1",
            params![aid, ek],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    path.filter(|p| Path::new(p).is_file())
}

pub async fn mine_card_pipeline(st: &AppState, mut req: MineCardRequest) -> Result<MineCardResult> {
    let expr = req.expression.trim().to_string();
    if expr.is_empty() {
        bail!("Cannot mine an empty Japanese expression");
    }
    let reading = req.reading.trim().to_string();

    let cfg = load_config(&st.db_read());
    let client = AnkiClient::from_config(&cfg)?;
    let _ = client.version().await?;

    // Ensure deck & model exist (auto-create Kyomi defaults if selected and missing)
    let decks = client.deck_names().await?;
    if !decks.iter().any(|d| d == &cfg.deck) {
        let _ = client.create_deck(&cfg.deck).await?;
    }
    let models = client.model_names().await?;
    if !models.iter().any(|m| m == &cfg.model) {
        if cfg.model == KYOMI_DEFAULT_MODEL {
            client.create_kyomi_model().await?;
        } else {
            bail!(
                "Anki note type '{}' does not exist. Choose a note type in Settings → Anki Mining or click Create Ready-to-Use Template.",
                cfg.model
            );
        }
    }

    let model_fields = client.model_field_names(&cfg.model).await?;
    let fmap = resolve_effective_field_map(&cfg, &model_fields);
    if fmap.is_empty() {
        bail!("No Anki fields are mapped for note type '{}'. Configure field mapping in Settings → Anki Mining.", cfg.model);
    }

    let expr_field = fmap
        .get("expression")
        .cloned()
        .or_else(|| model_fields.first().cloned())
        .ok_or_else(|| anyhow!("Target Anki note type has no fields"))?;

    // Check duplicate before wasting ffmpeg work when duplicates are disallowed
    if !cfg.allow_duplicates && !req.is_test_card {
        let escaped_deck = cfg.deck.replace('"', "\\\"");
        let escaped_expr = expr.replace('"', "\\\"");
        let query = format!("deck:\"{escaped_deck}\" {expr_field}:\"{escaped_expr}\"");
        if let Ok(existing_ids) = client.find_notes(&query).await {
            if let Some(&existing_note_id) = existing_ids.first() {
                let ts = now();
                let conn = st.db();
                if let Some(wid) = req.word_id {
                    let _ = conn.execute(
                        "UPDATE immersion_words SET anki_note_id = ?1, anki_mined_at = COALESCE(anki_mined_at, ?2) WHERE id = ?3",
                        params![existing_note_id, ts, wid],
                    );
                } else {
                    let _ = conn.execute(
                        "UPDATE immersion_words SET anki_note_id = ?1, anki_mined_at = COALESCE(anki_mined_at, ?2)
                         WHERE expression = ?3 AND reading = ?4",
                        params![existing_note_id, ts, expr, reading],
                    );
                }
                let card_style = req
                    .card_style_override
                    .clone()
                    .unwrap_or_else(|| cfg.card_style.clone());
                return Ok(MineCardResult {
                    note_id: existing_note_id,
                    card_id: 0,
                    duplicate: true,
                    card_style,
                    deck_name: cfg.deck,
                    model_name: cfg.model,
                    has_screenshot: false,
                    has_sentence_audio: false,
                    has_word_audio: false,
                    warning: Some("Already exists in Anki deck".into()),
                });
            }
        }
    }

    // Hydrate video path & show title from SQLite if not explicitly passed
    let (resolved_video, resolved_source) = {
        let conn = st.db_read();
        let vp = req
            .video_path
            .clone()
            .filter(|p| Path::new(p).is_file())
            .or_else(|| resolve_video_path_from_db(&conn, req.anilist_id, req.ep_key.as_deref()));
        let src = req
            .show_title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| resolve_show_title(&conn, req.anilist_id, req.ep_key.as_deref()));
        (vp, src)
    };
    req.video_path = resolved_video.clone();

    let mut warnings: Vec<String> = Vec::new();
    let ffmpeg = detect_ffmpeg(&st.data_dir, &cfg.ffmpeg_path);
    let ts = now();
    let nonce = db::random_hex_token(4);

    // 1. Extract & upload scene screenshot + dialogue audio clip if video exists
    let mut screenshot_file: Option<String> = None;
    let mut sentence_audio_file: Option<String> = None;
    let mut word_audio_file: Option<String> = None;

    if let Some(ref video_path) = resolved_video {
        if let Some(ref ffmpeg_exe) = ffmpeg.path {
            if cfg.include_screenshot && fmap.contains_key("screenshot") {
                let shot_pos = req
                    .position_sec
                    .or_else(|| match (req.sub_start_sec, req.sub_end_sec) {
                        (Some(s), Some(e)) => Some((s + e) * 0.5),
                        (Some(s), None) => Some(s + 0.5),
                        _ => None,
                    });
                if let Some(pos) = shot_pos {
                    match extract_screenshot_bytes(ffmpeg_exe, video_path, pos, cfg.screenshot_width).await {
                        Ok(jpg) => {
                            let fname = format!("kyomi_img_{ts}_{nonce}.jpg");
                            match client.store_media_file(&fname, &jpg).await {
                                Ok(stored) => screenshot_file = Some(stored),
                                Err(e) => warnings.push(format!("Screenshot upload failed: {e}")),
                            }
                        }
                        Err(e) => warnings.push(format!("Screenshot skipped: {e}")),
                    }
                }
            }

            if cfg.include_sentence_audio && fmap.contains_key("sentenceAudio") {
                let bounds = match (req.sub_start_sec, req.sub_end_sec, req.position_sec) {
                    (Some(s), Some(e), _) if e > s => Some((s, e)),
                    (_, _, Some(pos)) => Some(((pos - 2.0).max(0.0), pos + 2.5)),
                    _ => None,
                };
                if let Some((start_s, end_s)) = bounds {
                    match extract_dialogue_audio_bytes(
                        ffmpeg_exe,
                        video_path,
                        start_s,
                        end_s,
                        cfg.audio_pad_ms,
                        req.audio_track_idx,
                    )
                    .await
                    {
                        Ok(mp3) => {
                            let fname = format!("kyomi_snt_{ts}_{nonce}.mp3");
                            match client.store_media_file(&fname, &mp3).await {
                                Ok(stored) => sentence_audio_file = Some(stored),
                                Err(e) => warnings.push(format!("Dialogue audio upload failed: {e}")),
                            }
                        }
                        Err(e) => warnings.push(format!("Dialogue audio skipped: {e}")),
                    }
                }
            }
        } else if cfg.include_screenshot || cfg.include_sentence_audio {
            warnings.push("Install ffmpeg in Settings → Anki Mining to attach screenshots & dialogue audio.".into());
        }
    }

    // 2. Fetch & upload crisp Japanese word pronunciation audio via shared audio cache
    if cfg.include_word_audio && fmap.contains_key("wordAudio") {
        let reading_opt = (!reading.is_empty()).then_some(reading.as_str());
        if let Ok(audio_res) = crate::audio::fetch_or_cache_japanese_audio(
            &st.data_dir,
            &st.providers.http,
            &expr,
            reading_opt,
        )
        .await
        {
            if let Ok(mp3_bytes) = std::fs::read(&audio_res.path) {
                let fname = format!("kyomi_wrd_{ts}_{nonce}.mp3");
                if let Ok(stored) = client.store_media_file(&fname, &mp3_bytes).await {
                    word_audio_file = Some(stored);
                }
            }
        }
    }

    // 3. Build note fields respecting mapped field names & chosen Vocab vs Sentence style
    let card_style = match req.card_style_override.as_deref() {
        Some("sentence") => "sentence".to_string(),
        Some("vocab") => "vocab".to_string(),
        _ => cfg.card_style.clone(),
    };
    let sentence_plain = req.sentence.clone().unwrap_or_default().trim().to_string();
    let furigana_html = build_furigana_html(&expr, &reading, &req.furigana);
    let sentence_html = highlight_sentence_html(
        &sentence_plain,
        req.matched_surface.as_deref(),
        &expr,
    );
    let meaning_html = format_glossary_html(&req.glossaries);
    let (pitch_html, pitch_type) = build_pitch_html(&req.pitches, &reading);
    let freq_str = req.frequencies.join(" · ");

    let mut logical_vals: HashMap<&str, String> = HashMap::new();
    logical_vals.insert("expression", escape_html(&expr));
    logical_vals.insert("reading", escape_html(&reading));
    logical_vals.insert("furigana", furigana_html);
    logical_vals.insert("meaning", meaning_html);
    logical_vals.insert("sentence", sentence_html);
    logical_vals.insert(
        "sentenceAudio",
        sentence_audio_file
            .as_ref()
            .map(|f| format!("[sound:{f}]"))
            .unwrap_or_default(),
    );
    logical_vals.insert(
        "wordAudio",
        word_audio_file
            .as_ref()
            .map(|f| format!("[sound:{f}]"))
            .unwrap_or_default(),
    );
    logical_vals.insert(
        "screenshot",
        screenshot_file
            .as_ref()
            .map(|f| format!("<img src=\"{f}\">"))
            .unwrap_or_default(),
    );
    logical_vals.insert("pitchAccent", pitch_html);
    logical_vals.insert("pitchType", pitch_type);
    logical_vals.insert("frequency", escape_html(&freq_str));
    logical_vals.insert("source", escape_html(&resolved_source));
    logical_vals.insert(
        "sentenceCard",
        if card_style == "sentence" && !sentence_plain.is_empty() {
            "1".into()
        } else {
            String::new()
        },
    );

    let mut anki_fields: HashMap<String, String> = HashMap::new();
    for (logical, target_field) in &fmap {
        if let Some(val) = logical_vals.get(logical.as_str()) {
            anki_fields.insert(target_field.clone(), val.clone());
        }
    }
    if !anki_fields.contains_key(&expr_field) {
        anki_fields.insert(expr_field, escape_html(&expr));
    }

    let mut tags: Vec<String> = cfg
        .tags
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if req.is_test_card && !tags.iter().any(|t| t == "kyomi-test") {
        tags.push("kyomi-test".into());
    }

    let note_id = client
        .add_note(
            &cfg.deck,
            &cfg.model,
            &anki_fields,
            &tags,
            cfg.allow_duplicates || req.is_test_card,
        )
        .await?;

    // 4. Persist link & recap record in SQLite (skip DB pollution for Settings "Test Card")
    let mut card_id = 0i64;
    if !req.is_test_card {
        let meaning_plain = req
            .glossaries
            .iter()
            .map(|g| g.trim())
            .filter(|g| !g.is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join("\n");
        let conn = st.db();
        let resolved_word_id = req.word_id.or_else(|| {
            conn.query_row(
                "SELECT id FROM immersion_words WHERE expression = ?1 AND reading = ?2",
                params![expr, reading],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
        });

        if let Some(wid) = resolved_word_id {
            let _ = conn.execute(
                "UPDATE immersion_words SET anki_note_id = ?1, anki_mined_at = ?2 WHERE id = ?3",
                params![note_id, ts, wid],
            );
        }

        let _ = conn.execute(
            "INSERT OR REPLACE INTO anki_mined_cards (
                session_id, word_id, anki_note_id, deck_name, model_name, card_style,
                expression, reading, sentence, meaning, anilist_id, ep_key, show_title,
                screenshot_file, sentence_audio_file, word_audio_file, reviewed, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 0, ?17)",
            params![
                req.session_id.unwrap_or(0),
                resolved_word_id,
                note_id,
                cfg.deck,
                cfg.model,
                card_style,
                expr,
                reading,
                sentence_plain,
                meaning_plain,
                req.anilist_id,
                req.ep_key,
                resolved_source,
                screenshot_file,
                sentence_audio_file,
                word_audio_file,
                ts
            ],
        );
        card_id = conn.last_insert_rowid();
    }

    Ok(MineCardResult {
        note_id,
        card_id,
        duplicate: false,
        card_style,
        deck_name: cfg.deck,
        model_name: cfg.model,
        has_screenshot: screenshot_file.is_some(),
        has_sentence_audio: sentence_audio_file.is_some(),
        has_word_audio: word_audio_file.is_some(),
        warning: (!warnings.is_empty()).then(|| warnings.join(" · ")),
    })
}
