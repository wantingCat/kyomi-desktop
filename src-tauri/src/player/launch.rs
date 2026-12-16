use super::*;

// ---------------------------------------------------------------------------
// Launching
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackEvent {
    /// "tracking" | "untracked" | "stopped"
    state: &'static str,
    player: &'static str,
    anilist_id: i64,
    ep_key: String,
    position: f64,
    duration: f64,
    hint: Option<String>,
}

pub(super) fn emit(app: &AppHandle, state: &'static str, kind: Kind, ep: &Ep, pos: f64, dur: f64, hint: Option<String>) {
    if let Some(h) = &hint {
        crate::klog!("[kura] playback ({}) {state}: {h}", kind.id());
    }
    let _ = app.emit(
        "playback",
        PlaybackEvent { state, player: kind.id(), anilist_id: ep.anilist_id, ep_key: ep.ep_key.clone(), position: pos, duration: dur, hint },
    );
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port()).unwrap_or(48123)
}

fn token() -> String {
    db::random_hex_token(16)
}

/// Guard MPC-HC / MPC-BE positional media arguments so a leading `/` can never be parsed as a CLI switch (`M-05`).
pub(super) fn sanitize_mpc_media_arg(raw_path: &str) -> Option<String> {
    if raw_path.starts_with("http://") || raw_path.starts_with("https://") {
        return Some(raw_path.to_string());
    }
    if cfg!(windows) && raw_path.starts_with('/') {
        if let Ok(canon) = std::fs::canonicalize(raw_path) {
            return Some(canon.to_string_lossy().to_string());
        }
        return None;
    }
    Some(raw_path.to_string())
}

pub(super) fn resolve_media_show_title(conn: &Connection, anilist_id: i64) -> String {
    conn.query_row(
        "SELECT COALESCE(title_english, title_romaji, title_native) FROM media WHERE anilist_id = ?1",
        [anilist_id],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
    .unwrap_or_else(|| "Anime".to_string())
}

fn ipc_address(tag: &str) -> String {
    if cfg!(windows) {
        format!(r"\\.\pipe\kura-mpv-{tag}")
    } else {
        std::env::temp_dir().join(format!("kura-mpv-{tag}.sock")).to_string_lossy().to_string()
    }
}

pub fn sync_discord_activity(st: &AppState, ep: &Ep, pos: f64, dur: f64, is_playing: bool) {
    let conn = st.db();
    let rpc_enabled = db::get_setting(&conn, "pref.discord_rpc")
        .ok()
        .flatten()
        .map(|v| v != "0")
        .unwrap_or(true);
    if !rpc_enabled {
        st.discord.clear();
        return;
    }

    let client_id = db::get_setting(&conn, "pref.discord_client_id")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| crate::discord::DEFAULT_CLIENT_ID.to_string());

    let spoiler_protection = db::get_setting(&conn, "pref.discord_spoilers")
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(false);

    let show_buttons = db::get_setting(&conn, "pref.discord_buttons")
        .ok()
        .flatten()
        .map(|v| v != "0")
        .unwrap_or(true);

    let media_info: Option<(Option<String>, Option<String>, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT title_english, title_romaji, title_native, cover_url FROM media WHERE anilist_id = ?1",
            params![ep.anilist_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .unwrap_or(None);

    let (title_en, title_ro, title_nat, cover_url) = media_info.unwrap_or((None, None, None, None));
    let title = title_en.or(title_ro).or(title_nat).unwrap_or_else(|| "Anime".to_string());

    let ep_info: Option<(Option<String>, Option<String>, Option<String>, i64, i64)> = conn
        .query_row(
            "SELECT title_en, title_romaji, title_ja, is_special, number FROM episodes WHERE anilist_id = ?1 AND ep_key = ?2",
            params![ep.anilist_id, ep.ep_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .unwrap_or(None);

    let episode_text = if let Some((en, ro, ja, is_special, num)) = ep_info {
        let ep_title = en.or(ro).or(ja);
        let prefix = if is_special != 0 || ep.ep_key.starts_with('S') {
            format!("Special {:02}", num)
        } else {
            format!("Episode {:02}", num)
        };
        if let Some(t) = ep_title.filter(|t| !t.trim().is_empty()) {
            format!("{prefix} — {t}")
        } else {
            prefix
        }
    } else if ep.ep_key.starts_with("extra:") {
        let name = ep.ep_key.strip_prefix("extra:").unwrap_or(&ep.ep_key);
        format!("Extra — {name}")
    } else if let Ok(num) = ep.ep_key.parse::<i64>() {
        format!("Episode {:02}", num)
    } else {
        format!("Episode {}", ep.ep_key)
    };

    let now = chrono::Utc::now().timestamp();
    let (start_timestamp, end_timestamp) = if is_playing && dur > 0.0 {
        let start = now - pos.max(0.0) as i64;
        let end = now + (dur - pos).max(0.0) as i64;
        (Some(start), Some(end))
    } else if is_playing {
        (Some(now), None)
    } else {
        (None, None)
    };

    st.discord.update(crate::discord::ActivityPayload {
        client_id,
        title,
        episode_text,
        cover_url,
        anilist_id: Some(ep.anilist_id),
        is_playing,
        start_timestamp,
        end_timestamp,
        spoiler_protection,
        show_buttons,
    });
}

/// Check whether background standby pre-warming for `kyomi-player` is enabled (default: `true`).
pub fn is_prewarm_enabled(conn: &Connection) -> bool {
    db::get_setting(conn, "pref.player_prewarm")
        .ok()
        .flatten()
        .as_deref()
        != Some("0")
}

/// Terminate any hidden standby `kyomi-player` worker (called when minimizing to tray, disabling pre-warm, or quitting).
pub fn shutdown_standby(st: &AppState) {
    let existing = st
        .standby_player
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(mut entry) = existing {
        drop(entry.activate_tx);
        let _ = entry.child.kill();
        let _ = entry.child.wait();
    }
}

/// Lightweight 0-RAM background DLL/Defender cache warmup for `kyomi-player`.
/// Runs `kyomi-player --warmup` (which primes OS page cache + Defender scan cache for
/// Qt6/libmpv DLLs without creating a window, D3D11 device, or SQLite lock, then exits immediately).
/// Rate-limited to at most once every 30 minutes so tray restores after long idle stay fast
/// with zero lingering RAM or GPU overhead.
pub fn warm_standby_delayed(_app: AppHandle, st: Arc<AppState>, delay_ms: u64) {
    static WARMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static LAST_WARMUP_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    const MIN_INTERVAL_SECS: u64 = 12 * 60;

    tauri::async_runtime::spawn(async move {
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        if st.window_hidden_to_tray.load(Ordering::SeqCst) {
            return;
        }
        // Never spawn warmup while an episode is actively playing
        if st
            .active_playing_path
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
        {
            return;
        }
        if !is_prewarm_enabled(&st.db_read()) {
            return;
        }

        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let prev = LAST_WARMUP_SECS.load(Ordering::SeqCst);
        if prev > 0 && now_secs.saturating_sub(prev) < MIN_INTERVAL_SECS {
            return;
        }
        if WARMING.swap(true, Ordering::SeqCst) {
            return;
        }

        let _ = tokio::task::spawn_blocking(move || {
            let Some(exe) = detect(Kind::Kyomi) else {
                return;
            };
            let is_kyomi_fork = exe
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_ascii_lowercase().contains("kyomi-player"))
                .unwrap_or(false);
            if !is_kyomi_fork {
                return;
            }

            let mut cmd = std::process::Command::new(&exe);
            cmd.arg("--warmup")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            if let Ok(mut child) = cmd.spawn() {
                #[cfg(windows)]
                win::attach_child_to_kill_on_close_job(&child);
                let deadline = std::time::Instant::now() + Duration::from_secs(20);
                while std::time::Instant::now() < deadline {
                    match child.try_wait() {
                        Ok(Some(_)) => {
                            LAST_WARMUP_SECS.store(now_secs, Ordering::SeqCst);
                            return;
                        }
                        Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                        Err(_) => break,
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            }
        })
        .await;

        WARMING.store(false, Ordering::SeqCst);
    });
}

#[derive(Clone)]
pub(super) struct LaunchSpec {
    pub(super) exe: PathBuf,
    pub(super) start: f64,
    pub(super) track_prefs: EffectiveTrackPrefs,
    pub(super) linked_subs: Vec<String>,
    pub(super) has_next_ep: Option<bool>,
}

pub(super) fn spawn_player_process(
    app: &AppHandle,
    st: &Arc<AppState>,
    p: &Prefs,
    ep: &Ep,
    spec: &LaunchSpec,
    session: u64,
) -> Result<(Pending, std::process::Child)> {
    let tag = token();
    let mut cmd = std::process::Command::new(&spec.exe);

    let audio_args: Option<String> = spec.track_prefs.audio.as_deref().and_then(|a| {
        let list = expand_lang_list(a);
        if list.is_empty() { None } else { Some(list.join(",")) }
    });

    enum SubArg {
        Off,
        Langs(String),
        Default,
    }

    let sub_arg = match spec.track_prefs.sub.as_deref().map(|s| s.trim().to_ascii_lowercase()) {
        Some(s) if s == "off" || s == "none" => SubArg::Off,
        Some(s) if !s.is_empty() && s != "any" && s != "default" => {
            let mut list = expand_lang_list(&s);
            if let Some(fb) = spec.track_prefs.sub_fallback.as_deref() {
                let fb_clean = fb.trim().to_ascii_lowercase();
                if fb_clean != "off" && fb_clean != "none" && fb_clean != "any" && fb_clean != s {
                    for lang in expand_lang_list(&fb_clean) {
                        if !list.contains(&lang) {
                            list.push(lang);
                        }
                    }
                }
            }
            if list.is_empty() {
                SubArg::Default
            } else {
                SubArg::Langs(list.join(","))
            }
        }
        _ => SubArg::Default,
    };

    let pending = match p.kind {
        Kind::Kyomi | Kind::Mpv => {
            let addr = ipc_address(&tag);
            cmd.arg(format!("--input-ipc-server={addr}"));
            if p.kind == Kind::Mpv {
                cmd.arg("--force-window=yes");
            }
            if p.kind == Kind::Kyomi {
                let rpc_addr = crate::player_bridge::rpc_address(&tag);
                let dict_dir = crate::dictionary::player_dicts_dir(&st.data_dir);
                let _ = std::fs::create_dir_all(&dict_dir);
                let is_kyomi_fork = spec
                    .exe
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_ascii_lowercase().contains("kyomi-player"))
                    .unwrap_or(false);
                if is_kyomi_fork {
                    crate::player_bridge::spawn_rpc_server(
                        Some(app.clone()),
                        st.clone(),
                        rpc_addr.clone(),
                        session,
                        ep.anilist_id,
                        ep.ep_key.clone(),
                        spec.has_next_ep,
                    );
                    cmd.arg(format!("--kyomi-rpc={rpc_addr}"));
                    cmd.arg(format!("--kyomi-dict-dir={}", dict_dir.display()));
                }
            }
            if p.autoplay {
                cmd.arg("--keep-open=yes");
            }
            if spec.start > 0.0 {
                cmd.arg(format!("--start=+{:.0}", spec.start));
            }
            if let Some(ref a) = audio_args {
                cmd.arg(format!("--alang={a}"));
            }
            match &sub_arg {
                SubArg::Off => {
                    cmd.arg("--sid=no");
                }
                SubArg::Langs(s) => {
                    cmd.arg(format!("--slang={s}"));
                    cmd.arg("--subs-with-matching-audio=yes");
                }
                SubArg::Default => {}
            }

            if p.kind == Kind::Mpv {
                if let Ok(script_path) = ensure_kura_mpv_script(&st.data_dir) {
                    cmd.arg(format!("--script={}", script_path.display()));
                }
            }
            cmd.arg("--sub-auto=fuzzy");
            for sub_path in &spec.linked_subs {
                cmd.arg(format!("--sub-file={}", win_long_path(sub_path)));
            }
            cmd.args([
                "--osd-font=sans-serif",
                "--osd-font-size=28",
                "--osd-color=#F4F2FF",
                "--osd-border-color=#0B0D14",
                "--osd-border-size=2.4",
                "--osd-shadow-offset=1.5",
                "--osd-shadow-color=#0B0D14",
                "--osd-bar-align-y=0.92",
                "--osd-bar-h=3.2",
                "--osd-bar-w=65",
                "--sub-font=sans-serif",
                "--sub-color=#F4F2FF",
                "--sub-border-color=#0B0D14",
                "--sub-border-size=2.5",
                "--sub-shadow-offset=1.2",
                "--sub-shadow-color=#0B0D14",
            ]);

            cmd.arg("--").arg(win_long_path(&ep.path));
            Pending::Mpv(addr)
        }
        Kind::Vlc => {
            let port = free_port();
            let password = tag.clone();
            cmd.args(["--no-one-instance", "--extraintf=http", "--http-host=127.0.0.1"])
                .arg(format!("--http-port={port}"))
                .arg(format!("--http-password={password}"));
            if spec.start > 0.0 {
                cmd.arg(format!("--start-time={:.0}", spec.start));
            }
            if let Some(ref a) = audio_args {
                cmd.arg(format!("--audio-language={a}"));
            }
            match &sub_arg {
                SubArg::Off => {
                    cmd.args(["--no-sub-autodetect-file", "--sub-track=99999"]);
                }
                SubArg::Langs(s) => {
                    cmd.arg(format!("--sub-language={s}"));
                }
                SubArg::Default => {}
            }
            if let Some(sub_path) = spec.linked_subs.first() {
                cmd.arg(format!("--sub-file={sub_path}"));
            }
            cmd.arg("--").arg(&ep.path);
            Pending::Vlc { base: format!("http://127.0.0.1:{port}"), password }
        }
        Kind::Mpc => {
            let safe_arg = sanitize_mpc_media_arg(&ep.path)
                .ok_or_else(|| anyhow!("Invalid media path for MPC: {}", ep.path))?;
            cmd.arg(&safe_arg);
            for sub_path in &spec.linked_subs {
                if let Some(safe_sub) = sanitize_mpc_media_arg(sub_path) {
                    cmd.arg("/sub").arg(safe_sub);
                }
            }
            if spec.start > 0.0 {
                cmd.arg("/start").arg(((spec.start * 1000.0) as i64).to_string());
            }
            Pending::Mpc { base: format!("http://127.0.0.1:{}", p.mpc_port), exe: spec.exe.clone() }
        }
        Kind::System => unreachable!(),
    };

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let child = cmd
        .spawn()
        .map_err(|e| anyhow!("Couldn't start {}: {e}", spec.exe.display()))?;
    #[cfg(windows)]
    if p.kind == Kind::Kyomi {
        win::attach_child_to_kill_on_close_job(&child);
    }
    Ok((pending, child))
}

/// Start playing an episode with the configured player. Returns immediately; tracking runs in the background.
pub fn play(app: AppHandle, st: Arc<AppState>, ep: Ep) -> Result<()> {
    play_with_extra_subs_from(app, st, ep, Vec::new(), None)
}

/// Start playing an episode from an explicit timestamp (e.g. Jump to Scene from Study Hub).
pub fn play_from(app: AppHandle, st: Arc<AppState>, ep: Ep, start_override: Option<f64>) -> Result<()> {
    play_with_extra_subs_from(app, st, ep, Vec::new(), start_override)
}

/// Start playing an episode (local file, localhost torrent stream, or proxied web stream) with optional
/// extra subtitle paths/URLs. On non-Windows platforms where the Win32 `HWND` embedded surface is unavailable,
/// `Kind::Builtin` automatically routes to native single-window `mpv` with Kura's Tokyo Night OSD script,
/// Anime4K shaders, subtitle sync, and IPC progress tracking.
pub fn play_with_extra_subs(
    app: AppHandle,
    st: Arc<AppState>,
    ep: Ep,
    extra_subs: Vec<String>,
) -> Result<()> {
    play_with_extra_subs_from(app, st, ep, extra_subs, None)
}

pub fn play_with_extra_subs_from(
    app: AppHandle,
    st: Arc<AppState>,
    ep: Ep,
    extra_subs: Vec<String>,
    start_override: Option<f64>,
) -> Result<()> {
    let (p, start, track_prefs, mut linked_subs) = {
        let conn = st.db_read();
        let p = prefs(&conn);
        let start = if let Some(override_sec) = start_override {
            override_sec.max(0.0)
        } else if p.resume {
            resume_point(saved_progress(&conn, ep.anilist_id, &ep.ep_key), p.threshold)
        } else {
            0.0
        };
        let track_prefs = effective_track_prefs(&conn, ep.anilist_id);
        let mut linked_subs = crate::subtitles::episode_subtitle_paths_for_pref(
            &conn,
            ep.anilist_id,
            &ep.ep_key,
            track_prefs.sub.as_deref(),
        );
        // Also auto-discover any `.ja.srt`/`.ja.ass` sidecar sitting next to the video!
        if linked_subs.is_empty() {
            if let Some(sc) = crate::subtitles::discover_existing_ja_sidecar(Path::new(&ep.path)) {
                linked_subs.push(sc.to_string_lossy().to_string());
            }
        }
        (p, start, track_prefs, linked_subs)
    };
    for s in extra_subs {
        if !s.trim().is_empty() && !linked_subs.contains(&s) {
            linked_subs.push(s);
        }
    }
    let session = st.play_session.fetch_add(1, Ordering::SeqCst) + 1;
    st.next_episode_requested.store(false, Ordering::SeqCst);

    let exe = detect(Kind::Kyomi).ok_or_else(|| {
        anyhow!("Bundled Kyomi Player (kyomi-player) was not found. Please reinstall Kyomi Desktop.")
    })?;

    // Fast path (<100ms): claim pre-warmed standby `kyomi-player` process if ready!
    let claimed_standby = st
        .standby_player
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(mut sb) = claimed_standby {
        if matches!(sb.child.try_wait(), Ok(None)) {
            let app_c = app.clone();
            let st_c = st.clone();
            let ep_c = ep.clone();
            let p_c = p.clone();
            let tracks_c = track_prefs.clone();
            let subs_c = linked_subs.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(mut mpv_ctl) = Mpv::connect(&sb.ipc_addr).await {
                    let _ = mpv_ctl
                        .call(serde_json::json!([
                            "set_property",
                            "keep-open",
                            if p_c.autoplay { "yes" } else { "no" }
                        ]))
                        .await;
                    let mut ctl = Controller::Mpv(mpv_ctl);
                    if ctl.load(&ep_c.path, start, &tracks_c, &subs_c).await {
                        let has_next = has_next_episode_for(&st_c.db_read(), ep_c.anilist_id, &ep_c.ep_key);
                        let _ = sb.activate_tx.send((
                            session,
                            ep_c.anilist_id,
                            ep_c.ep_key.clone(),
                            has_next,
                        ));
                        // Pre-warm a fresh spare worker in the background for the next play click
                        warm_standby_delayed(app_c.clone(), st_c.clone(), 2500);
                        track(
                            app_c,
                            st_c,
                            p_c,
                            ep_c,
                            Pending::Mpv(sb.ipc_addr),
                            sb.child,
                            session,
                            None,
                        )
                        .await;
                        return;
                    }
                }
                let _ = sb.child.kill();
                let _ = sb.child.wait();
            });
            return Ok(());
        } else {
            let _ = sb.child.kill();
            let _ = sb.child.wait();
        }
    }

    crate::klog!(
        "[kyomi] play {} / {} with {} ({}) from {:.0}s",
        ep.anilist_id,
        ep.ep_key,
        p.kind.id(),
        exe.display(),
        start
    );

    let spec = LaunchSpec {
        exe,
        start,
        track_prefs,
        linked_subs,
        has_next_ep: None,
    };
    let (pending, child) = spawn_player_process(&app, &st, &p, &ep, &spec, session)?;
    let retry_spec = if p.kind == Kind::Kyomi { Some(spec) } else { None };
    tauri::async_runtime::spawn(track(app, st, p, ep, pending, child, session, retry_spec));
    Ok(())
}
