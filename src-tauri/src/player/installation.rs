use super::*;

// ---------------------------------------------------------------------------
// MPV Detection, Auto-Installer & Kura Theme Script
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MpvStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub has_winget: bool,
    pub has_choco: bool,
    pub package_manager: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InstallMpvResult {
    pub success: bool,
    pub method: String,
    pub message: String,
    pub path: Option<String>,
}

pub fn check_tool_exists(name: &str) -> bool {
    if cfg!(windows) {
        let exe = if name.ends_with(".exe") { name.to_string() } else { format!("{name}.exe") };
        if on_path(&[&exe]).is_some() {
            return true;
        }
        let env = |k: &str| std::env::var(k).ok().map(PathBuf::from);
        if name == "winget" {
            if let Some(local) = env("LOCALAPPDATA") {
                if local.join(r"Microsoft\WindowsApps\winget.exe").is_file() {
                    return true;
                }
            }
        }
        if name == "choco" {
            if PathBuf::from(r"C:\ProgramData\chocolatey\bin\choco.exe").is_file() {
                return true;
            }
        }
        let mut cmd = std::process::Command::new("where.exe");
        cmd.arg(name)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.status().map(|s| s.success()).unwrap_or(false)
    } else {
        std::process::Command::new("which")
            .arg(name)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

pub fn check_mpv_status() -> MpvStatus {
    let detected = detect(Kind::Mpv);
    let has_winget = check_tool_exists("winget");
    let has_choco = check_tool_exists("choco");
    let package_manager = if has_winget {
        Some("winget".to_string())
    } else if has_choco {
        Some("choco".to_string())
    } else {
        None
    };

    MpvStatus {
        installed: detected.is_some(),
        path: detected.map(|p| p.to_string_lossy().to_string()),
        has_winget,
        has_choco,
        package_manager,
    }
}

pub async fn install_mpv(app: AppHandle, st: Arc<AppState>) -> Result<InstallMpvResult> {
    let status = check_mpv_status();
    if status.installed {
        return Ok(InstallMpvResult {
            success: true,
            method: "already_installed".to_string(),
            message: "MPV is already installed.".to_string(),
            path: status.path,
        });
    }

    #[cfg(windows)]
    {
        if status.has_winget {
            let _ = app.emit("mpv-install-progress", "Installing MPV via Windows Package Manager (winget)...");
            let res = tokio::task::spawn_blocking(|| {
                std::process::Command::new("winget")
                    .args([
                        "install",
                        "--id",
                        "shinchiro.mpv",
                        "-e",
                        "--source",
                        "winget",
                        "--accept-source-agreements",
                        "--accept-package-agreements",
                    ])
                    .status()
            })
            .await;

            // Re-detect even on a non-zero exit: winget reports "already installed"
            // / "no upgrade available" as errors, but mpv is there all the same.
            if matches!(res, Ok(Ok(_))) {
                {
                    let _ = app.emit("mpv-install-progress", "Verifying MPV installation...");
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    if let Some(p) = detect(Kind::Mpv) {
                        let path_str = p.to_string_lossy().to_string();
                        let conn = st.db();
                        let _ = db::set_setting(&conn, "pref.player", "mpv");
                        let _ = db::set_setting(&conn, "pref.player_path", &path_str);
                        return Ok(InstallMpvResult {
                            success: true,
                            method: "winget".to_string(),
                            message: "MPV successfully installed and configured!".to_string(),
                            path: Some(path_str),
                        });
                    }
                }
            }
        }

        if status.has_choco {
            let _ = app.emit("mpv-install-progress", "Installing MPV via Chocolatey...");
            let res = tokio::task::spawn_blocking(|| {
                std::process::Command::new("choco")
                    .args(["install", "mpvio", "-y"])
                    .status()
            })
            .await;

            if matches!(res, Ok(Ok(_))) {
                {
                    let _ = app.emit("mpv-install-progress", "Verifying MPV installation...");
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    if let Some(p) = detect(Kind::Mpv) {
                        let path_str = p.to_string_lossy().to_string();
                        let conn = st.db();
                        let _ = db::set_setting(&conn, "pref.player", "mpv");
                        let _ = db::set_setting(&conn, "pref.player_path", &path_str);
                        return Ok(InstallMpvResult {
                            success: true,
                            method: "choco".to_string(),
                            message: "MPV successfully installed via Chocolatey!".to_string(),
                            path: Some(path_str),
                        });
                    }
                }
            }
        }

        let _ = app.emit("mpv-install-progress", "Opening MPV official download page...");
        let _ = tauri_plugin_opener::open_url("https://mpv.io/installation/", None::<&str>);
        Ok(InstallMpvResult {
            success: false,
            method: "website".to_string(),
            message: "Opened MPV installation page in your default browser.".to_string(),
            path: None,
        })
    }

    #[cfg(target_os = "macos")]
    {
        if check_tool_exists("brew") {
            let _ = app.emit("mpv-install-progress", "Installing MPV via Homebrew...");
            let res = tokio::task::spawn_blocking(|| {
                std::process::Command::new("brew")
                    .args(["install", "mpv"])
                    .status()
            })
            .await;
            if let Ok(Ok(exit)) = res {
                if exit.success() {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    if let Some(p) = detect(Kind::Mpv) {
                        let path_str = p.to_string_lossy().to_string();
                        let conn = st.db();
                        let _ = db::set_setting(&conn, "pref.player", "mpv");
                        let _ = db::set_setting(&conn, "pref.player_path", &path_str);
                        return Ok(InstallMpvResult {
                            success: true,
                            method: "brew".to_string(),
                            message: "MPV successfully installed via Homebrew!".to_string(),
                            path: Some(path_str),
                        });
                    }
                }
            }
        }
        let _ = tauri_plugin_opener::open_url("https://mpv.io/installation/", None::<&str>);
        Ok(InstallMpvResult {
            success: false,
            method: "website".to_string(),
            message: "Opened MPV installation page in your default browser.".to_string(),
            path: None,
        })
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if check_tool_exists("pkexec") {
            let pm: Option<(&str, &[&str])> = if check_tool_exists("dnf") {
                Some(("dnf", &["dnf", "install", "-y", "mpv"]))
            } else if check_tool_exists("apt-get") {
                Some(("apt", &["apt-get", "install", "-y", "mpv"]))
            } else if check_tool_exists("zypper") {
                Some(("zypper", &["zypper", "--non-interactive", "install", "mpv"]))
            } else if check_tool_exists("pacman") {
                Some(("pacman", &["pacman", "-S", "--noconfirm", "mpv"]))
            } else {
                None
            };

            if let Some((method, args)) = pm {
                let _ = app.emit(
                    "mpv-install-progress",
                    format!("Installing MPV via {method} (check system password prompt)..."),
                );
                let owned_args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
                let res = tokio::task::spawn_blocking(move || {
                    std::process::Command::new("pkexec")
                        .args(&owned_args)
                        .status()
                })
                .await;
                if let Ok(Ok(exit)) = res {
                    if exit.success() {
                        tokio::time::sleep(Duration::from_millis(800)).await;
                        if let Some(p) = detect(Kind::Mpv) {
                            let path_str = p.to_string_lossy().to_string();
                            let conn = st.db();
                            let _ = db::set_setting(&conn, "pref.player", "mpv");
                            let _ = db::set_setting(&conn, "pref.player_path", &path_str);
                            return Ok(InstallMpvResult {
                                success: true,
                                method: method.to_string(),
                                message: format!("MPV successfully installed via {method}!"),
                                path: Some(path_str),
                            });
                        }
                    }
                }
            }
        }

        let _ = tauri_plugin_opener::open_url("https://mpv.io/installation/", None::<&str>);
        Ok(InstallMpvResult {
            success: false,
            method: "website".to_string(),
            message: "Opened MPV installation page in your default browser.".to_string(),
            path: None,
        })
    }
}
