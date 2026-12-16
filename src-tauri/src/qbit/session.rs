use super::*;

pub(super) fn qbit_base_url(conn: &Connection) -> String {
    if let Ok(Some(saved)) = db::get_setting(conn, "pref.qbit_url") {
        let clean = saved.trim().trim_end_matches('/').to_string();
        if !clean.is_empty() && clean != "http://127.0.0.1:8080" {
            return clean;
        }
    }
    // If qBittorrent.ini already specifies a custom WebUI\Port (e.g. 8090), respect it automatically
    let exe_opt = detect_qbit_exe(Some(conn));
    if let Some(ini_path) = resolve_qbit_ini_path_for_exe(exe_opt.as_deref()) {
        if let Ok(text) = std::fs::read_to_string(&ini_path) {
            if let Some(port) = read_existing_webui_port(&text) {
                return format!("http://127.0.0.1:{port}");
            }
        }
    }
    "http://127.0.0.1:8080".to_string()
}

pub(super) fn qbit_credentials(conn: &Connection) -> (String, String, bool) {
    let u = db::get_setting(conn, "pref.qbit_username")
        .ok()
        .flatten()
        .unwrap_or_default();
    let p = db::get_setting(conn, "pref.qbit_password")
        .ok()
        .flatten()
        .unwrap_or_default();
    let auto_launch = db::get_setting(conn, "pref.qbit_auto_launch")
        .ok()
        .flatten()
        .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    (u, p, auto_launch)
}

/// Check whether `qbittorrent` is currently running.
pub fn is_qbit_process_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("tasklist.exe")
            .args(["/NH", "/FI", "IMAGENAME eq qbittorrent.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
            return s.contains("qbittorrent.exe");
        }
        false
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("pgrep")
            .args(["-x", "qbittorrent"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

/// Stop an already-running qBittorrent instance cleanly before patching `qBittorrent.ini`
/// so qBittorrent does not overwrite our `.ini` changes when exiting.
async fn stop_running_qbit_for_reconfig() {
    if !is_qbit_process_running() {
        return;
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // 1. Try graceful WM_CLOSE first so qBittorrent saves fastresume state cleanly
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/IM", "qbittorrent.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if !is_qbit_process_running() {
                return;
            }
        }

        // 2. If CloseToTray intercepted WM_CLOSE, terminate so `.ini` reload takes effect
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/F", "/IM", "qbittorrent.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if !is_qbit_process_running() {
                break;
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("pkill")
            .args(["-TERM", "-x", "qbittorrent"])
            .output();
        for _ in 0..12 {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if !is_qbit_process_running() {
                break;
            }
        }
    }
}

/// Spawn `qbittorrent.exe` with optional CLI arguments using Win32 `SW_SHOWMINNOACTIVE`
/// (zero `cmd.exe` wrapper, so paths like `C:\Program Files\qBittorrent\qbittorrent.exe` never break on spaces).
pub(super) fn spawn_qbit_process(exe: &Path, args: &[String]) -> Result<()> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        #[repr(C)]
        struct StartupInfoW {
            cb: u32,
            lp_reserved: *mut u16,
            lp_desktop: *mut u16,
            lp_title: *mut u16,
            dw_x: u32,
            dw_y: u32,
            dw_x_size: u32,
            dw_y_size: u32,
            dw_x_count_chars: u32,
            dw_y_count_chars: u32,
            dw_fill_attribute: u32,
            dw_flags: u32,
            w_show_window: u16,
            cb_reserved2: u16,
            lp_reserved2: *mut u8,
            h_std_input: isize,
            h_std_output: isize,
            h_std_error: isize,
        }

        #[repr(C)]
        struct ProcessInformation {
            h_process: isize,
            h_thread: isize,
            dw_process_id: u32,
            dw_thread_id: u32,
        }

        extern "system" {
            fn CreateProcessW(
                lpApplicationName: *const u16,
                lpCommandLine: *mut u16,
                lpProcessAttributes: *const std::ffi::c_void,
                lpThreadAttributes: *const std::ffi::c_void,
                bInheritHandles: i32,
                dwCreationFlags: u32,
                lpEnvironment: *const std::ffi::c_void,
                lpCurrentDirectory: *const u16,
                lpStartupInfo: *const StartupInfoW,
                lpProcessInformation: *mut ProcessInformation,
            ) -> i32;
            fn CloseHandle(hObject: isize) -> i32;
        }

        fn quote_win32_arg(arg: &str) -> String {
            if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
                return arg.to_string();
            }
            let mut out = String::from("\"");
            let mut backslashes = 0usize;
            for ch in arg.chars() {
                if ch == '\\' {
                    backslashes += 1;
                } else if ch == '"' {
                    for _ in 0..(backslashes * 2 + 1) {
                        out.push('\\');
                    }
                    out.push('"');
                    backslashes = 0;
                } else {
                    for _ in 0..backslashes {
                        out.push('\\');
                    }
                    backslashes = 0;
                    out.push(ch);
                }
            }
            for _ in 0..(backslashes * 2) {
                out.push('\\');
            }
            out.push('"');
            out
        }

        let exe_str = exe.to_string_lossy();
        let mut cmd_line = quote_win32_arg(&exe_str);
        for a in args {
            cmd_line.push(' ');
            cmd_line.push_str(&quote_win32_arg(a));
        }

        let app_wide: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut cmd_wide: Vec<u16> = OsStr::new(&cmd_line)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        const STARTF_USESHOWWINDOW: u32 = 0x0000_0001;
        const SW_SHOWMINNOACTIVE: u16 = 7;

        let si = StartupInfoW {
            cb: std::mem::size_of::<StartupInfoW>() as u32,
            lp_reserved: std::ptr::null_mut(),
            lp_desktop: std::ptr::null_mut(),
            lp_title: std::ptr::null_mut(),
            dw_x: 0,
            dw_y: 0,
            dw_x_size: 0,
            dw_y_size: 0,
            dw_x_count_chars: 0,
            dw_y_count_chars: 0,
            dw_fill_attribute: 0,
            dw_flags: STARTF_USESHOWWINDOW,
            w_show_window: SW_SHOWMINNOACTIVE,
            cb_reserved2: 0,
            lp_reserved2: std::ptr::null_mut(),
            h_std_input: 0,
            h_std_output: 0,
            h_std_error: 0,
        };
        let mut pi = ProcessInformation {
            h_process: 0,
            h_thread: 0,
            dw_process_id: 0,
            dw_thread_id: 0,
        };

        let ok = unsafe {
            CreateProcessW(
                app_wide.as_ptr(),
                cmd_wide.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                std::ptr::null(),
                std::ptr::null(),
                &si,
                &mut pi,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            bail!("Failed to launch {}: {err}", exe.display());
        }
        unsafe {
            if pi.h_thread != 0 {
                CloseHandle(pi.h_thread);
            }
            if pi.h_process != 0 {
                CloseHandle(pi.h_process);
            }
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(exe)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .with_context(|| format!("Failed to launch {}", exe.display()))?;
        Ok(())
    }
}

/// Launch `qbittorrent.exe` minimized/background without stealing window focus.
pub fn launch_qbit_minimized(exe: &Path) -> Result<()> {
    spawn_qbit_process(exe, &[])
}

pub(super) async fn login_if_needed(base_url: &str, username: &str, password: &str) -> Result<Option<String>> {
    if username.trim().is_empty() && password.is_empty() {
        return Ok(None);
    }
    let resp = qbit_http()
        .post(format!("{base_url}/api/v2/auth/login"))
        .header("Referer", base_url)
        .header("Origin", base_url)
        .form(&[("username", username), ("password", password)])
        .send()
        .await?;
    if !resp.status().is_success() {
        bail!("qBittorrent login failed with HTTP {}", resp.status());
    }
    for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(sid_part) = s.split(';').next() {
                let trimmed = sid_part.trim();
                // Support both classic `SID=` and qBittorrent v5.2+ `QBT_SID_<port>=` session cookies!
                if trimmed.starts_with("SID=") || trimmed.starts_with("QBT_SID") {
                    let cookie = trimmed.to_string();
                    let mtx = QBIT_SID_COOKIE.get_or_init(|| Mutex::new(None));
                    *mtx.lock().unwrap_or_else(|e| e.into_inner()) = Some(cookie.clone());
                    return Ok(Some(cookie));
                }
            }
        }
    }
    Ok(None)
}

pub(super) fn attach_qbit_headers(
    req: reqwest::RequestBuilder,
    base_url: &str,
) -> reqwest::RequestBuilder {
    let mut r = req.header("Referer", base_url).header("Origin", base_url);
    if let Some(mtx) = QBIT_SID_COOKIE.get() {
        if let Some(ref sid) = *mtx.lock().unwrap_or_else(|e| e.into_inner()) {
            r = r.header(reqwest::header::COOKIE, sid);
        }
    }
    r
}

pub async fn get_status(st: &AppState) -> QbitStatus {
    let (base_url, username, password, exe_opt) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, _) = qbit_credentials(&conn);
        let exe = detect_qbit_exe(Some(&conn));
        (base, u, p, exe)
    };
    let ini_path = resolve_qbit_ini_path_for_exe(exe_opt.as_deref())
        .map(|p| p.to_string_lossy().to_string());

    let ver_url = format!("{base_url}/api/v2/app/version");
    let mut resp_res = attach_qbit_headers(qbit_http().get(&ver_url), &base_url)
        .timeout(Duration::from_millis(1200))
        .send()
        .await;

    if let Ok(ref resp) = resp_res {
        if resp.status() == reqwest::StatusCode::FORBIDDEN && (!username.is_empty() || !password.is_empty()) {
            if login_if_needed(&base_url, &username, &password).await.is_ok() {
                resp_res = attach_qbit_headers(qbit_http().get(&ver_url), &base_url)
                    .timeout(Duration::from_millis(1200))
                    .send()
                    .await;
            }
        }
    }

    let (reachable, auth_required, version) = match resp_res {
        Ok(resp) if resp.status().is_success() => {
            let v = resp.text().await.ok().map(|s| s.trim().to_string());
            (true, false, v)
        }
        Ok(resp) if resp.status() == reqwest::StatusCode::FORBIDDEN || resp.status() == reqwest::StatusCode::UNAUTHORIZED => {
            (true, true, None)
        }
        _ => (false, false, None),
    };

    QbitStatus {
        installed: exe_opt.is_some(),
        exe_path: exe_opt.map(|p| p.to_string_lossy().to_string()),
        reachable,
        version,
        webui_url: base_url,
        auth_required,
        ini_path,
    }
}

/// 1-click zero-setup configuration: stops any running qBittorrent instance cleanly so `.ini` isn't overwritten,
/// patches `qBittorrent.ini` (`127.0.0.1:<port>`, `LocalHostAuth=false`), and relaunches qBittorrent minimized.
pub async fn configure_qbit_webui_localhost(st: &AppState, port: u16) -> Result<QbitStatus> {
    let cur = get_status(st).await;
    if cur.reachable && !cur.auth_required {
        return Ok(cur);
    }

    let exe_opt = detect_qbit_exe(Some(&st.db_read()));
    let ini_path = resolve_qbit_ini_path_for_exe(exe_opt.as_deref())
        .ok_or_else(|| anyhow!("Could not determine qBittorrent configuration directory"))?;

    // Stop any running qBittorrent process FIRST so it flushes state and cannot overwrite our `.ini` edit!
    stop_running_qbit_for_reconfig().await;

    // Remove any orphaned qBittorrent `lockfile` left behind by an unclean exit
    if let Some(cfg_dir) = ini_path.parent() {
        let _ = std::fs::remove_file(cfg_dir.join("lockfile"));
    }

    let existing = if ini_path.is_file() {
        std::fs::read_to_string(&ini_path).unwrap_or_default()
    } else {
        String::new()
    };
    let chosen_port = pick_usable_webui_port(port, &existing);

    // qBittorrent v4.6.1+ / v5.x requires a valid `WebUI\Password_PBKDF2` hash in `[Preferences]` to initialize WebUI cleanly!
    // Only generate one if the user hasn't set a WebUI password yet — never overwrite an existing user password!
    let generated_creds: Option<(String, String)> = if !ini_has_nonempty_pbkdf2(&existing) {
        let raw_pw = format!("kyomi-{}", db::random_hex_token(8));
        let salt_hex = db::random_hex_token(16);
        let mut salt = [0u8; 16];
        for (i, b) in salt.iter_mut().enumerate() {
            *b = u8::from_str_radix(&salt_hex[i * 2..i * 2 + 2], 16).unwrap_or(0x42);
        }
        let pbkdf2_str = format_qbit_password_pbkdf2(&raw_pw, &salt);
        Some((raw_pw, pbkdf2_str))
    } else {
        None
    };

    let patched = patch_qbit_ini_content_with_auth(
        &existing,
        chosen_port,
        generated_creds.as_ref().map(|(_, hash)| hash.as_str()),
    );
    if let Some(parent) = ini_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&ini_path, patched.as_bytes())
        .with_context(|| format!("Failed writing {}", ini_path.display()))?;

    // On Windows, if `%LOCALAPPDATA%\qBittorrent\qBittorrent.ini` also exists alongside `%APPDATA%`, keep it in sync too
    #[cfg(windows)]
    if let Some(local_appdata) = std::env::var_os("LOCALAPPDATA") {
        let alt_dir = PathBuf::from(local_appdata).join("qBittorrent");
        let _ = std::fs::remove_file(alt_dir.join("lockfile"));
        for fname in ["qBittorrent.ini", "qBittorrent.conf"] {
            let alt_ini = alt_dir.join(fname);
            if alt_ini != ini_path && alt_ini.is_file() {
                let alt_existing = std::fs::read_to_string(&alt_ini).unwrap_or_default();
                let alt_patched = patch_qbit_ini_content_with_auth(
                    &alt_existing,
                    chosen_port,
                    if !ini_has_nonempty_pbkdf2(&alt_existing) {
                        generated_creds.as_ref().map(|(_, h)| h.as_str())
                    } else {
                        None
                    },
                );
                let _ = std::fs::write(&alt_ini, alt_patched.as_bytes());
            }
        }
    }

    let target_url = format!("http://127.0.0.1:{chosen_port}");
    {
        let conn = st.db();
        db::set_setting(&conn, "pref.qbit_url", &target_url)?;
        if let Some((ref raw_pw, _)) = generated_creds {
            db::set_setting(&conn, "pref.qbit_username", "admin")?;
            db::set_setting(&conn, "pref.qbit_password", raw_pw)?;
        }
    }
    crate::backup::mark_dirty();

    if let Some(exe) = exe_opt {
        launch_qbit_minimized(&exe)?;
        let mut saw_auth_required: Option<QbitStatus> = None;
        for _ in 0..35 {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let st_now = get_status(st).await;
            if st_now.reachable && !st_now.auth_required {
                return Ok(st_now);
            }
            if st_now.reachable && st_now.auth_required {
                saw_auth_required = Some(st_now);
            }
        }
        if let Some(auth_st) = saw_auth_required {
            bail!(
                "qBittorrent WebUI is running at {}, but requires your existing qBittorrent WebUI username & password. Enter them below and click Save, or open 'Set Up Manually'.",
                auth_st.webui_url
            );
        }
        bail!(
            "Patched {} and launched qBittorrent, but WebUI at {} did not respond within 14s. Click 'Set Up Manually' below for the 30-second manual WebUI steps.",
            ini_path.display(),
            target_url
        );
    }

    bail!("qBittorrent is not installed (or could not be found). Install qBittorrent or click 'Locate qbittorrent.exe' below.")
}

pub async fn ensure_qbit_running(st: &AppState) -> Result<String> {
    let status = get_status(st).await;
    if status.reachable && !status.auth_required {
        return Ok(status.webui_url);
    }

    let (base_url, username, password, auto_launch, exe_opt) = {
        let conn = st.db_read();
        let base = qbit_base_url(&conn);
        let (u, p, al) = qbit_credentials(&conn);
        let exe = detect_qbit_exe(Some(&conn));
        (base, u, p, al, exe)
    };

    if status.reachable && status.auth_required {
        login_if_needed(&base_url, &username, &password).await?;
        return Ok(base_url);
    }

    if !auto_launch {
        bail!("qBittorrent WebUI is not reachable at {base_url}. Launch qBittorrent or enable Auto-Launch in Settings → Downloader.");
    }

    let exe = exe_opt.ok_or_else(|| {
        anyhow!("qBittorrent is not installed or could not be found. Install qBittorrent or set its path in Settings → Downloader.")
    })?;

    if is_qbit_process_running() {
        // qBittorrent is already open in the tray, so re-spawning without args won't enable WebUI.
        // Only wait briefly in case it is mid-startup with WebUI enabled; otherwise fail fast to CLI handoff!
        let webui_enabled_in_ini = resolve_qbit_ini_path_for_exe(Some(&exe))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.lines().any(|l| l.trim().eq_ignore_ascii_case(r"WebUI\Enabled=true")))
            .unwrap_or(false);
        if webui_enabled_in_ini {
            for _ in 0..6 {
                tokio::time::sleep(Duration::from_millis(350)).await;
                let cur = get_status(st).await;
                if cur.reachable {
                    if cur.auth_required {
                        login_if_needed(&cur.webui_url, &username, &password).await?;
                    }
                    return Ok(cur.webui_url);
                }
            }
        }
        bail!(
            "qBittorrent is running with WebUI disabled at {base_url}. Click '1-Click Auto-Configure' in Settings → Downloader."
        );
    }

    // qBittorrent isn't running yet: if WebUI isn't enabled or lacks a PBKDF2 hash in qBittorrent.ini, auto-enable localhost WebUI before launching!
    if let Some(ini_path) = resolve_qbit_ini_path_for_exe(Some(&exe)) {
        if let Some(cfg_dir) = ini_path.parent() {
            let _ = std::fs::remove_file(cfg_dir.join("lockfile"));
        }
        let existing = std::fs::read_to_string(&ini_path).unwrap_or_default();
        let already_enabled = existing
            .lines()
            .any(|l| l.trim().eq_ignore_ascii_case(r"WebUI\Enabled=true"));
        let has_pbkdf2 = ini_has_nonempty_pbkdf2(&existing);
        if !already_enabled || !has_pbkdf2 {
            let req_port = reqwest::Url::parse(&base_url)
                .ok()
                .and_then(|u| u.port())
                .unwrap_or(8080);
            let chosen = pick_usable_webui_port(req_port, &existing);
            let gen_creds = if !has_pbkdf2 {
                let raw_pw = format!("kyomi-{}", db::random_hex_token(8));
                let salt_hex = db::random_hex_token(16);
                let mut salt = [0u8; 16];
                for (i, b) in salt.iter_mut().enumerate() {
                    *b = u8::from_str_radix(&salt_hex[i * 2..i * 2 + 2], 16).unwrap_or(0x42);
                }
                let hash = format_qbit_password_pbkdf2(&raw_pw, &salt);
                Some((raw_pw, hash))
            } else {
                None
            };
            let patched = patch_qbit_ini_content_with_auth(
                &existing,
                chosen,
                gen_creds.as_ref().map(|(_, h)| h.as_str()),
            );
            if let Some(parent) = ini_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&ini_path, patched.as_bytes());
            let updated_url = format!("http://127.0.0.1:{chosen}");
            let conn = st.db();
            let _ = db::set_setting(&conn, "pref.qbit_url", &updated_url);
            if let Some((ref pw, _)) = gen_creds {
                let _ = db::set_setting(&conn, "pref.qbit_username", "admin");
                let _ = db::set_setting(&conn, "pref.qbit_password", pw);
            }
        }
    }

    launch_qbit_minimized(&exe)?;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let cur = get_status(st).await;
        if cur.reachable {
            if cur.auth_required {
                login_if_needed(&cur.webui_url, &username, &password).await?;
            }
            return Ok(cur.webui_url);
        }
    }

    bail!("Launched qBittorrent, but WebUI at {base_url} did not respond in time. Click '1-Click Auto-Configure' in Settings → Downloader.")
}
