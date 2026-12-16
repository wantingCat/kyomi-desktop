use super::*;

// ---------------------------------------------------------------------------
// Player kinds & detection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Kyomi,
    System,
    Mpv,
    Vlc,
    Mpc,
}

impl Kind {
    pub fn parse(_s: &str) -> Kind {
        Kind::Kyomi
    }
    pub fn id(self) -> &'static str {
        match self {
            Kind::Kyomi => "kyomi",
            Kind::System => "system",
            Kind::Mpv => "mpv",
            Kind::Vlc => "vlc",
            Kind::Mpc => "mpc",
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub kind: &'static str,
    pub path: String,
}

fn exe_names(kind: Kind) -> &'static [&'static str] {
    if cfg!(windows) {
        match kind {
            Kind::Kyomi => &["kyomi-player.exe", "memento.exe"],
            Kind::Mpv => &["mpv.exe"],
            Kind::Vlc => &["vlc.exe"],
            Kind::Mpc => &["mpc-hc64.exe", "mpc-hc.exe", "mpc-be64.exe", "mpc-be.exe"],
            Kind::System => &[],
        }
    } else {
        match kind {
            Kind::Kyomi => &["kyomi-player", "memento"],
            Kind::Mpv => &["mpv"],
            Kind::Vlc => &["vlc"],
            Kind::Mpc => &[],
            Kind::System => &[],
        }
    }
}

fn known_locations(kind: Kind) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let env = |k: &str| std::env::var(k).ok().map(PathBuf::from);
    if cfg!(windows) {
        let roots: Vec<PathBuf> = [
            env("ProgramFiles"),
            env("ProgramFiles(x86)"),
            env("ProgramW6432"),
            env("LOCALAPPDATA").map(|p| p.join("Programs")),
            env("LOCALAPPDATA").map(|p| p.join(r"Microsoft\WinGet\Links")),
            env("ProgramFiles").map(|p| p.join(r"WinGet\Links")),
            Some(PathBuf::from(r"C:\ProgramData\chocolatey\bin")),
            Some(PathBuf::from(r"C:\ProgramData")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let sub: &[&str] = match kind {
            Kind::Mpv => &[
                "mpv",
                // winget `shinchiro.mpv` (Inno installer) uses this folder name.
                "MPV Player",
                "mpv-x86_64",
                "mpv.net",
                "",
                r"chocolatey\lib\mpvio.install\tools",
                r"chocolatey\lib\mpv.install\tools",
                r"chocolatey\lib\mpvio\tools",
                r"chocolatey\lib\mpv\tools",
            ],
            Kind::Vlc => &["VideoLAN\\VLC", ""],
            Kind::Mpc => &["MPC-HC", "MPC-HC x64", "MPC-BE x64", "MPC-BE", "K-Lite Codec Pack\\MPC-HC64", ""],
            Kind::Kyomi => &["kyomi-player", "Memento", ""],
            Kind::System => &[],
        };
        for r in &roots {
            for s in sub {
                for exe in exe_names(kind) {
                    let candidate = if s.is_empty() { r.join(exe) } else { r.join(s).join(exe) };
                    out.push(candidate);
                }
            }
        }
        if let Some(home) = env("USERPROFILE") {
            let scoop = match kind {
                Kind::Mpv => Some("mpv"),
                Kind::Vlc => Some("vlc"),
                Kind::Mpc => Some("mpc-hc-fork"),
                _ => None,
            };
            if let Some(app) = scoop {
                for exe in exe_names(kind) {
                    out.push(home.join("scoop\\apps").join(app).join("current").join(exe));
                }
            }
        }
        // winget portable packages: <root>\WinGet\Packages\<Id>_<Source>\[subdir\]exe
        let pkg_roots = [
            env("LOCALAPPDATA").map(|p| p.join(r"Microsoft\WinGet\Packages")),
            env("ProgramFiles").map(|p| p.join(r"WinGet\Packages")),
        ];
        for root in pkg_roots.into_iter().flatten() {
            let Ok(entries) = std::fs::read_dir(&root) else { continue };
            for e in entries.flatten() {
                let dir = e.path();
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                let wanted = match kind {
                    Kind::Mpv => name.contains("mpv"),
                    Kind::Vlc => name.contains("vlc"),
                    Kind::Mpc => name.contains("mpc-"),
                    Kind::Kyomi => name.contains("memento") || name.contains("kyomi"),
                    Kind::System => false,
                };
                if !wanted {
                    continue;
                }
                for exe in exe_names(kind) {
                    out.push(dir.join(exe));
                    // One level of nesting (zip archives often contain a top folder).
                    if let Ok(inner) = std::fs::read_dir(&dir) {
                        for i in inner.flatten() {
                            if i.path().is_dir() {
                                out.push(i.path().join(exe));
                            }
                        }
                    }
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        match kind {
            Kind::Mpv => {
                out.push("/Applications/mpv.app/Contents/MacOS/mpv".into());
                out.push("/opt/homebrew/bin/mpv".into());
                out.push("/usr/local/bin/mpv".into());
            }
            Kind::Vlc => out.push("/Applications/VLC.app/Contents/MacOS/VLC".into()),
            _ => {}
        }
    }
    out
}

/// Directories on PATH. On Windows this also re-reads the *current* user and
/// machine PATH from the registry: installers (winget, choco, scoop) update the
/// registry, but Kura's own process PATH is a snapshot from when it (or Explorer)
/// started, so newly installed players would otherwise stay invisible.
fn path_dirs() -> Vec<PathBuf> {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    #[cfg(windows)]
    for raw in win::registry_path_values() {
        for part in raw.split(';') {
            let expanded = win::expand_env(part.trim());
            if !expanded.is_empty() {
                let p = PathBuf::from(expanded);
                if !dirs.contains(&p) {
                    dirs.push(p);
                }
            }
        }
    }
    dirs
}

pub(super) fn on_path(names: &[&str]) -> Option<PathBuf> {
    for dir in path_dirs() {
        for n in names {
            let p = dir.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(windows)]
pub(super) mod win {
    use std::path::{Path, PathBuf};
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    /// Expand `%VAR%` references (REG_EXPAND_SZ values are returned unexpanded).
    pub fn expand_env(s: &str) -> String {
        let mut out = String::new();
        let mut rest = s;
        while let Some(start) = rest.find('%') {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            match after.find('%') {
                Some(end) => {
                    let var = &after[..end];
                    match std::env::var(var) {
                        Ok(v) => out.push_str(&v),
                        Err(_) => {
                            out.push('%');
                            out.push_str(var);
                            out.push('%');
                        }
                    }
                    rest = &after[end + 1..];
                }
                None => {
                    out.push_str(&rest[start..]);
                    rest = "";
                }
            }
        }
        out.push_str(rest);
        out
    }

    pub fn registry_path_values() -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment") {
            if let Ok(v) = k.get_value::<String, _>("Path") {
                out.push(v);
            }
        }
        if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
        {
            if let Ok(v) = k.get_value::<String, _>("Path") {
                out.push(v);
            }
        }
        out
    }

    /// Turn a registry value like `"C:\x\mpv.exe",0` or `C:\x\mpv.exe "%1"` into a path.
    fn exe_from_command(raw: &str) -> Option<PathBuf> {
        let raw = expand_env(raw.trim());
        let s = if let Some(stripped) = raw.strip_prefix('"') {
            stripped.split('"').next()?.to_string()
        } else {
            let lower = raw.to_ascii_lowercase();
            let end = lower.find(".exe").map(|i| i + 4).unwrap_or(raw.len());
            raw[..end].to_string()
        };
        let s = s.split(',').next().unwrap_or(&s).trim().to_string();
        (!s.is_empty()).then(|| PathBuf::from(s))
    }

    const VIEWS: [u32; 2] = [KEY_WOW64_64KEY, KEY_WOW64_32KEY];

    #[repr(C)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(
            lp_job_attributes: *const std::ffi::c_void,
            lp_name: *const u16,
        ) -> isize;
        fn SetInformationJobObject(
            h_job: isize,
            job_object_information_class: i32,
            lp_job_object_information: *const std::ffi::c_void,
            cb_job_object_information_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: isize, h_process: isize) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    fn child_job_handle() -> Option<isize> {
        static JOB: std::sync::OnceLock<Option<isize>> = std::sync::OnceLock::new();
        *JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job == 0 {
                return None;
            }
            let mut info: JobObjectExtendedLimitInformation = std::mem::zeroed();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            );
            if ok == 0 {
                let _ = CloseHandle(job);
                return None;
            }
            Some(job)
        })
    }

    /// Bind a spawned player process to Kyomi's process-lifetime Win32 Job Object so that if
    /// `kyomi.exe` exits or is terminated by an installer/updater, Windows automatically closes
    /// `kyomi-player.exe` and releases all DLL locks (`Qt6Core.dll`, `libmpv-2.dll`, etc.).
    pub fn attach_child_to_kill_on_close_job(child: &std::process::Child) {
        use std::os::windows::io::AsRawHandle;
        if let Some(job) = child_job_handle() {
            unsafe {
                let _ = AssignProcessToJobObject(job, child.as_raw_handle() as isize);
            }
        }
    }

    /// `App Paths\<exe>` default value (HKLM + HKCU, both registry views).
    pub fn app_path(exe: &str) -> Option<PathBuf> {
        let sub = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for view in VIEWS {
                let Ok(k) = RegKey::predef(hive).open_subkey_with_flags(&sub, KEY_READ | view) else { continue };
                if let Ok(v) = k.get_value::<String, _>("") {
                    if let Some(p) = exe_from_command(&v).filter(|p| p.is_file()) {
                        return Some(p);
                    }
                }
                if let Ok(dir) = k.get_value::<String, _>("Path") {
                    let p = Path::new(&expand_env(&dir)).join(exe);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
        None
    }

    /// Scan installed-programs entries (what "Apps & features" shows) for a
    /// matching DisplayName and resolve its InstallLocation / DisplayIcon.
    pub fn uninstall_entries(name_hint: &str, exes: &[&str]) -> Option<PathBuf> {
        let hint = name_hint.to_lowercase();
        let sub = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for view in VIEWS {
                let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(sub, KEY_READ | view) else { continue };
                for key_name in root.enum_keys().flatten() {
                    let Ok(app) = root.open_subkey_with_flags(&key_name, KEY_READ | view) else { continue };
                    let display: String = app.get_value("DisplayName").unwrap_or_default();
                    // First word only: "MPV Player", "mpv.net", "VLC media player", "MPC-HC"…
                    // but not "Memento - An mpv-based video player".
                    let first_word = |s: &str| {
                        s.to_lowercase()
                            .split(|c: char| !c.is_alphanumeric())
                            .find(|w| !w.is_empty())
                            .map(str::to_string)
                    };
                    let matches = first_word(&display).as_deref() == Some(hint.as_str())
                        || (display.is_empty() && first_word(&key_name).as_deref() == Some(hint.as_str()));
                    if !matches {
                        continue;
                    }
                    if let Ok(loc) = app.get_value::<String, _>("InstallLocation") {
                        let dir = PathBuf::from(expand_env(loc.trim().trim_matches('"')));
                        for exe in exes {
                            let p = dir.join(exe);
                            if p.is_file() {
                                return Some(p);
                            }
                        }
                    }
                    for value in ["DisplayIcon", "UninstallString"] {
                        let Ok(v) = app.get_value::<String, _>(value) else { continue };
                        let Some(p) = exe_from_command(&v) else { continue };
                        let fname = p.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
                        if exes.iter().any(|e| e.eq_ignore_ascii_case(&fname)) && p.is_file() {
                            return Some(p);
                        }
                        // e.g. UninstallString points at unins000.exe in the app folder.
                        if let Some(dir) = p.parent() {
                            for exe in exes {
                                let c = dir.join(exe);
                                if c.is_file() {
                                    return Some(c);
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parses_registry_commands() {
            assert_eq!(
                exe_from_command(r#""C:\Program Files\MPV Player\mpv.exe",0"#),
                Some(PathBuf::from(r"C:\Program Files\MPV Player\mpv.exe"))
            );
            assert_eq!(
                exe_from_command(r#"C:\Program Files\MPV Player\mpv.exe "%1""#),
                Some(PathBuf::from(r"C:\Program Files\MPV Player\mpv.exe"))
            );
            assert_eq!(
                exe_from_command(r#""C:\Program Files\MPV Player\unins000.exe""#),
                Some(PathBuf::from(r"C:\Program Files\MPV Player\unins000.exe"))
            );
            assert_eq!(
                exe_from_command(r#"C:\İ\mpv.exe "%1""#),
                Some(PathBuf::from(r"C:\İ\mpv.exe"))
            );
        }

        #[test]
        fn expands_env_vars() {
            std::env::set_var("KURA_TEST_DIR", r"C:\kura");
            assert_eq!(expand_env(r"%KURA_TEST_DIR%\bin"), r"C:\kura\bin");
            assert_eq!(expand_env(r"%NOPE_NOT_SET%\x"), r"%NOPE_NOT_SET%\x");
            assert_eq!(expand_env("plain"), "plain");
        }

        #[test]
        fn creates_kill_on_close_job_object() {
            assert!(
                child_job_handle().is_some(),
                "Win32 JobObjectExtendedLimitInformation must initialize cleanly"
            );
        }
    }
}

pub fn bundled_player_path(kind: Kind) -> Option<PathBuf> {
    let exes = exe_names(kind);
    if exes.is_empty() {
        return None;
    }
    let exe_path = std::env::current_exe().ok()?;
    let exe_dir = exe_path.parent()?;

    let mut candidate_dirs = vec![
        exe_dir.join("resources").join("mpv"),
        exe_dir.join("mpv"),
        exe_dir.to_path_buf(),
    ];
    if let Some(parent) = exe_dir.parent() {
        candidate_dirs.push(parent.join("Resources").join("resources").join("mpv"));
        candidate_dirs.push(parent.join("lib").join("kura").join("resources").join("mpv"));
        candidate_dirs.push(parent.join("resources").join("mpv"));
    }

    for dir in candidate_dirs {
        for exe in exes {
            let p = dir.join(exe);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn detect(kind: Kind) -> Option<PathBuf> {
    if kind == Kind::Kyomi {
        if let Some(kp) = crate::player_bridge::resolve_kyomi_player_exe() {
            return Some(kp);
        }
    }
    let exes = exe_names(kind);
    if exes.is_empty() {
        return None;
    }

    if let Some(p) = bundled_player_path(kind) {
        return Some(p);
    }

    #[cfg(windows)]
    for exe in exes {
        if let Some(p) = win::app_path(exe) {
            return Some(p);
        }
    }

    if let Some(p) = known_locations(kind).into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    if let Some(p) = on_path(exes) {
        return Some(p);
    }

    // Last resort: whatever "Apps & features" knows about (any installer, any folder).
    #[cfg(windows)]
    {
        let hint = match kind {
            Kind::Kyomi => "memento",
            Kind::Mpv => "mpv",
            Kind::Vlc => "vlc",
            Kind::Mpc => "mpc",
            Kind::System => return None,
        };
        if let Some(p) = win::uninstall_entries(hint, exes) {
            return Some(p);
        }
    }
    None
}

pub fn detect_all() -> Vec<Detected> {
    detect(Kind::Kyomi)
        .into_iter()
        .map(|p| Detected {
            kind: Kind::Kyomi.id(),
            path: p.to_string_lossy().to_string(),
        })
        .collect()
}
