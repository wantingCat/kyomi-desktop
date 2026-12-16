use super::*;

// ---------------------------------------------------------------------------
// `ffmpeg` Auto-Detection & 1-Click Streaming Installer
// ---------------------------------------------------------------------------

pub fn managed_ffmpeg_path(data_dir: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    data_dir.join("bin").join(exe)
}

fn find_system_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        for reg_val in [
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey("Environment")
                .and_then(|k| k.get_value::<String, _>("Path"))
                .ok(),
            RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
                .and_then(|k| k.get_value::<String, _>("Path"))
                .ok(),
        ]
        .into_iter()
        .flatten()
        {
            for part in reg_val.split(';') {
                let t = part.trim();
                if !t.is_empty() {
                    let p = PathBuf::from(t);
                    if !dirs.contains(&p) {
                        dirs.push(p);
                    }
                }
            }
        }
        if let Some(la) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&la).join(r"Microsoft\WinGet\Links"));
        }
        if let Some(home) = std::env::var_os("USERPROFILE") {
            dirs.push(PathBuf::from(home).join(r"scoop\shims"));
        }
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));
    }

    #[cfg(not(windows))]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/usr/bin"));
    }

    for d in dirs {
        let cand = d.join(exe);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn probe_ffmpeg_version(path: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new(path);
    cmd.arg("-version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout.lines().next().map(|l| l.trim().to_string())
}

pub fn detect_ffmpeg(data_dir: &Path, custom_path: &str) -> FfmpegInfo {
    let custom = custom_path.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return FfmpegInfo {
                version: probe_ffmpeg_version(&p),
                path: Some(p.to_string_lossy().to_string()),
                source: "custom".into(),
            };
        }
    }
    let managed = managed_ffmpeg_path(data_dir);
    if managed.is_file() {
        return FfmpegInfo {
            version: probe_ffmpeg_version(&managed),
            path: Some(managed.to_string_lossy().to_string()),
            source: "managed".into(),
        };
    }
    if let Some(sys) = find_system_ffmpeg() {
        return FfmpegInfo {
            version: probe_ffmpeg_version(&sys),
            path: Some(sys.to_string_lossy().to_string()),
            source: "system".into(),
        };
    }
    FfmpegInfo {
        path: None,
        source: "missing".into(),
        version: None,
    }
}

/// Streaming single-entry ZIP extractor for `ffmpeg.exe` using Central Directory + `flate2`.
/// Uses <64KB RAM even on ~80MB archives and avoids adding any new Cargo crates.
pub fn extract_file_from_zip(
    zip_path: &Path,
    target_basename_lower: &str,
    dest_path: &Path,
) -> Result<()> {
    let mut file = std::fs::File::open(zip_path)?;
    let file_len = file.metadata()?.len();
    if file_len < 22 {
        bail!("Archive too small to be a valid ZIP");
    }

    // Locate End of Central Directory (EOCD) signature 0x06054b50 in the trailing <= 66KB
    let tail_len = file_len.min(65_557) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)?;

    let eocd_pos = tail
        .windows(4)
        .rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| anyhow!("Could not locate ZIP End of Central Directory"))?;

    let eocd = &tail[eocd_pos..];
    if eocd.len() < 22 {
        bail!("Truncated ZIP EOCD record");
    }
    let total_entries = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
    let cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as usize;
    let cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;

    if cd_offset + cd_size as u64 > file_len || cd_size > 32 * 1024 * 1024 {
        bail!("Invalid ZIP Central Directory bounds");
    }

    file.seek(SeekFrom::Start(cd_offset))?;
    let mut cd = vec![0u8; cd_size];
    file.read_exact(&mut cd)?;

    let mut cursor = 0usize;
    let mut found: Option<(u16, u64, u64)> = None; // (method, comp_size, local_header_offset)
    for _ in 0..total_entries {
        if cursor + 46 > cd.len() || &cd[cursor..cursor + 4] != b"PK\x01\x02" {
            break;
        }
        let method = u16::from_le_bytes([cd[cursor + 10], cd[cursor + 11]]);
        let comp_size = u32::from_le_bytes([
            cd[cursor + 20],
            cd[cursor + 21],
            cd[cursor + 22],
            cd[cursor + 23],
        ]) as u64;
        let name_len = u16::from_le_bytes([cd[cursor + 28], cd[cursor + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[cursor + 30], cd[cursor + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[cursor + 32], cd[cursor + 33]]) as usize;
        let local_offset = u32::from_le_bytes([
            cd[cursor + 42],
            cd[cursor + 43],
            cd[cursor + 44],
            cd[cursor + 45],
        ]) as u64;

        let name_start = cursor + 46;
        let name_end = (name_start + name_len).min(cd.len());
        let entry_name = String::from_utf8_lossy(&cd[name_start..name_end]);
        let base = entry_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&entry_name)
            .to_ascii_lowercase();

        if base == target_basename_lower {
            found = Some((method, comp_size, local_offset));
            break;
        }
        cursor = name_end + extra_len + comment_len;
    }

    let (method, comp_size, local_offset) =
        found.ok_or_else(|| anyhow!("ZIP archive did not contain {target_basename_lower}"))?;

    file.seek(SeekFrom::Start(local_offset))?;
    let mut lfh = [0u8; 30];
    file.read_exact(&mut lfh)?;
    if &lfh[0..4] != b"PK\x03\x04" {
        bail!("Invalid ZIP local file header");
    }
    let lfh_name_len = u16::from_le_bytes([lfh[26], lfh[27]]) as u64;
    let lfh_extra_len = u16::from_le_bytes([lfh[28], lfh[29]]) as u64;
    let data_start = local_offset + 30 + lfh_name_len + lfh_extra_len;
    file.seek(SeekFrom::Start(data_start))?;

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_dest = dest_path.with_extension("tmp");
    let _tmp_guard = TempFileGuard::new(tmp_dest.clone());

    let mut out = std::fs::File::create(&tmp_dest)?;
    let limited = file.take(comp_size);
    match method {
        0 => {
            let mut r = limited;
            std::io::copy(&mut r, &mut out)?;
        }
        8 => {
            let mut dec = DeflateDecoder::new(limited);
            std::io::copy(&mut dec, &mut out)?;
        }
        other => bail!("Unsupported ZIP compression method {other}"),
    }
    out.flush()?;
    drop(out);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp_dest, std::fs::Permissions::from_mode(0o755));
    }

    if dest_path.exists() {
        let _ = std::fs::remove_file(dest_path);
    }
    std::fs::rename(&tmp_dest, dest_path)?;
    Ok(())
}

pub async fn install_ffmpeg(app: &AppHandle, data_dir: &Path) -> Result<FfmpegInfo> {
    if !cfg!(windows) {
        bail!(
            "Automatic ffmpeg download is currently built for Windows. On macOS/Linux install ffmpeg with your package manager (e.g. `brew install ffmpeg`) and click Refresh."
        );
    }

    let dest = managed_ffmpeg_path(data_dir);
    let tmp_zip = data_dir
        .join("bin")
        .join(format!("ffmpeg_dl_{}.zip", db::random_hex_token(4)));
    if let Some(parent) = tmp_zip.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let zip_guard = TempFileGuard::new(tmp_zip.clone());

    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(600))
        .build()?;

    let mut last_err = String::new();
    let mut downloaded = false;

    for url in [FFMPEG_PRIMARY_URL, FFMPEG_FALLBACK_URL] {
        let _ = app.emit(
            "anki-ffmpeg-progress",
            FfmpegProgressPayload {
                percent: 0.0,
                downloaded_mb: 0.0,
                total_mb: 0.0,
                stage: "Connecting…".into(),
            },
        );
        match http
            .get(url)
            .header(reqwest::header::USER_AGENT, "KyomiDesktop/1.2")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                let total = resp.content_length().unwrap_or(0);
                let mut stream = resp.bytes_stream();
                let mut file = std::fs::File::create(zip_guard.path())?;
                let mut got: u64 = 0;
                let mut last_emit = std::time::Instant::now();

                while let Some(chunk_res) = stream.next().await {
                    let chunk = chunk_res.context("Interrupted while downloading ffmpeg")?;
                    file.write_all(&chunk)?;
                    got += chunk.len() as u64;

                    if last_emit.elapsed() >= Duration::from_millis(120) {
                        last_emit = std::time::Instant::now();
                        let pct = if total > 0 {
                            ((got as f64 / total as f64) * 90.0).min(90.0)
                        } else {
                            0.0
                        };
                        let _ = app.emit(
                            "anki-ffmpeg-progress",
                            FfmpegProgressPayload {
                                percent: pct,
                                downloaded_mb: (got as f64) / (1024.0 * 1024.0),
                                total_mb: (total as f64) / (1024.0 * 1024.0),
                                stage: "Downloading ffmpeg…".into(),
                            },
                        );
                    }
                }
                file.flush()?;
                downloaded = true;
                break;
            }
            Ok(resp) => {
                last_err = format!("HTTP {} from {url}", resp.status());
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    if !downloaded {
        bail!("Failed to download ffmpeg: {last_err}");
    }

    let _ = app.emit(
        "anki-ffmpeg-progress",
        FfmpegProgressPayload {
            percent: 94.0,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            stage: "Extracting ffmpeg.exe…".into(),
        },
    );

    let zip_path_owned = zip_guard.path().to_path_buf();
    let dest_owned = dest.clone();
    tokio::task::spawn_blocking(move || extract_file_from_zip(&zip_path_owned, "ffmpeg.exe", &dest_owned))
        .await
        .map_err(|e| anyhow!("Extraction task failed: {e}"))??;

    // Temp zip deleted automatically when `zip_guard` drops here!
    drop(zip_guard);

    let _ = app.emit(
        "anki-ffmpeg-progress",
        FfmpegProgressPayload {
            percent: 100.0,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            stage: "Installed!".into(),
        },
    );

    let version = probe_ffmpeg_version(&dest);
    if version.is_none() {
        bail!("Extracted ffmpeg.exe did not respond to -version");
    }
    Ok(FfmpegInfo {
        path: Some(dest.to_string_lossy().to_string()),
        source: "managed".into(),
        version,
    })
}

// ---------------------------------------------------------------------------
// Scene Media Extraction (`ffmpeg` -> temp -> base64 -> immediate Drop delete)
// ---------------------------------------------------------------------------

pub fn build_screenshot_args(
    video_path: &str,
    pos_sec: f64,
    max_width: i64,
    out_path: &str,
) -> Vec<String> {
    let clamped_pos = pos_sec.max(0.0);
    let w = max_width.clamp(480, 1920);
    vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format!("{clamped_pos:.3}"),
        "-i".into(),
        video_path.into(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        format!("scale='min({w},iw)':-2"),
        "-q:v".into(),
        "3".into(),
        out_path.into(),
    ]
}

pub fn build_dialogue_audio_args(
    video_path: &str,
    start_sec: f64,
    end_sec: f64,
    pad_ms: i64,
    audio_track_idx: Option<i64>,
    out_path: &str,
) -> Vec<String> {
    let pad = (pad_ms.clamp(0, 1000) as f64) / 1000.0;
    let clip_start = (start_sec - pad).max(0.0);
    let raw_dur = (end_sec + pad) - clip_start;
    let clip_dur = raw_dur.clamp(0.4, 15.0);
    // mpv `aid` is 1-based; ffmpeg `-map 0:a:<idx>` is 0-based
    let stream_idx = audio_track_idx.map(|a| (a - 1).max(0)).unwrap_or(0);
    vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format!("{clip_start:.3}"),
        "-t".into(),
        format!("{clip_dur:.3}"),
        "-i".into(),
        video_path.into(),
        "-map".into(),
        format!("0:a:{stream_idx}?"),
        "-vn".into(),
        "-acodec".into(),
        "libmp3lame".into(),
        "-b:a".into(),
        "128k".into(),
        out_path.into(),
    ]
}

async fn run_ffmpeg_cmd(ffmpeg_exe: &str, args: &[String]) -> Result<()> {
    let mut cmd = tokio::process::Command::new(ffmpeg_exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| anyhow!("ffmpeg timed out while extracting scene media"))??;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("ffmpeg exited with error: {}", stderr.trim());
    }
    Ok(())
}

pub(super) async fn extract_screenshot_bytes(
    ffmpeg_exe: &str,
    video_path: &str,
    pos_sec: f64,
    max_width: i64,
) -> Result<Vec<u8>> {
    let tmp = std::env::temp_dir().join(format!("kyomi_shot_{}.jpg", db::random_hex_token(6)));
    let guard = TempFileGuard::new(tmp);
    let out_str = guard.path().to_string_lossy().to_string();
    let args = build_screenshot_args(video_path, pos_sec, max_width, &out_str);
    run_ffmpeg_cmd(ffmpeg_exe, &args).await?;
    let bytes = std::fs::read(guard.path())?;
    if bytes.len() < 100 {
        bail!("ffmpeg produced an empty screenshot");
    }
    Ok(bytes)
}

pub(super) async fn extract_dialogue_audio_bytes(
    ffmpeg_exe: &str,
    video_path: &str,
    start_sec: f64,
    end_sec: f64,
    pad_ms: i64,
    audio_track_idx: Option<i64>,
) -> Result<Vec<u8>> {
    let tmp = std::env::temp_dir().join(format!("kyomi_clip_{}.mp3", db::random_hex_token(6)));
    let guard = TempFileGuard::new(tmp);
    let out_str = guard.path().to_string_lossy().to_string();
    let args = build_dialogue_audio_args(
        video_path,
        start_sec,
        end_sec,
        pad_ms,
        audio_track_idx,
        &out_str,
    );
    if run_ffmpeg_cmd(ffmpeg_exe, &args).await.is_err() && audio_track_idx.unwrap_or(1) != 1 {
        // Fallback cleanly to primary audio stream 0:a:0 if requested track index wasn't present
        let fallback_args =
            build_dialogue_audio_args(video_path, start_sec, end_sec, pad_ms, Some(1), &out_str);
        run_ffmpeg_cmd(ffmpeg_exe, &fallback_args).await?;
    }
    let bytes = std::fs::read(guard.path())?;
    if bytes.len() < 200 {
        bail!("ffmpeg produced an empty dialogue clip");
    }
    Ok(bytes)
}
