use super::*;

/// Locate `qbittorrent.exe` (or `qbittorrent` on Unix) via custom pref, standard Program Files, registry, or PATH.
pub fn detect_qbit_exe(conn: Option<&Connection>) -> Option<PathBuf> {
    if let Some(c) = conn {
        if let Ok(Some(custom)) = db::get_setting(c, "pref.qbit_exe_path") {
            let p = PathBuf::from(custom.trim());
            if p.is_file() {
                return Some(p);
            }
        }
    }

    #[cfg(windows)]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\qBittorrent\qbittorrent.exe"),
            PathBuf::from(r"C:\Program Files (x86)\qBittorrent\qbittorrent.exe"),
        ];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(&local).join(r"Programs\qBittorrent\qbittorrent.exe"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(PathBuf::from(&profile).join(r"scoop\apps\qbittorrent\current\qbittorrent.exe"));
        }
        for c in candidates {
            if c.is_file() {
                return Some(c);
            }
        }

        // Check Windows Registry App Paths
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        use winreg::RegKey;
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(k) = RegKey::predef(hive)
                .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\qbittorrent.exe", KEY_READ)
            {
                if let Ok(val) = k.get_value::<String, _>("") {
                    let clean = val.trim().trim_matches('"');
                    let pb = PathBuf::from(clean);
                    if pb.is_file() {
                        return Some(pb);
                    }
                }
            }
        }
    }

    let bin = if cfg!(windows) { "qbittorrent.exe" } else { "qbittorrent" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(bin);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    #[cfg(windows)]
    {
        // Check common secondary drives (`D:\`, `E:\`) just in case qBittorrent was installed off C:
        for drive in ["D:", "E:"] {
            for sub in [r"Program Files\qBittorrent\qbittorrent.exe", r"qBittorrent\qbittorrent.exe", r"Apps\qBittorrent\qbittorrent.exe"] {
                let p = PathBuf::from(format!(r"{drive}\{sub}"));
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    None
}

pub fn resolve_qbit_ini_path_for_exe(exe_opt: Option<&Path>) -> Option<PathBuf> {
    // Portable / Scoop installs store config in `<qbit_dir>/profile/qBittorrent/config/qBittorrent.ini`
    if let Some(exe) = exe_opt {
        if let Some(dir) = exe.parent() {
            let portable_profile = dir.join("profile");
            let portable_ini = portable_profile
                .join("qBittorrent")
                .join("config")
                .join(if cfg!(all(unix, not(target_os = "macos"))) {
                    "qBittorrent.conf"
                } else {
                    "qBittorrent.ini"
                });
            if portable_ini.is_file() || portable_profile.is_dir() {
                return Some(portable_ini);
            }
        }
    }

    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(|p| PathBuf::from(p).join("qBittorrent").join("qBittorrent.ini"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".config").join("qBittorrent").join("qBittorrent.ini"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|c| c.join("qBittorrent").join("qBittorrent.conf"))
    }
}

pub fn resolve_qbit_ini_path() -> Option<PathBuf> {
    resolve_qbit_ini_path_for_exe(None)
}

/// Read `WebUI\Port` from an existing `qBittorrent.ini` if present.
pub fn read_existing_webui_port(existing: &str) -> Option<u16> {
    let mut in_prefs = false;
    for line in existing.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_prefs = t.eq_ignore_ascii_case("[Preferences]");
            continue;
        }
        if in_prefs {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(r"WebUI\Port") {
                    if let Ok(p) = v.trim().parse::<u16>() {
                        if p > 0 {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }
    None
}

fn is_local_port_free(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(90)).is_ok() {
        return false;
    }
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
        && std::net::TcpListener::bind(("0.0.0.0", port)).is_ok()
}

// ---------------------------------------------------------------------------
// Pure-Rust FIPS 180-4 SHA-512 + PBKDF2-HMAC-SHA512 for qBittorrent v4.6+/v5.x
// `WebUI\Password_PBKDF2="@ByteArray(<salt_b64>:<derived_64b_b64>)"`
// ---------------------------------------------------------------------------

fn sha512_digest(data: &[u8]) -> [u8; 64] {
    const H_INIT: [u64; 8] = [
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    ];
    const K: [u64; 80] = [
        0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
        0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
        0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
        0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
        0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
        0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
        0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
        0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
        0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
        0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
        0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
        0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
        0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
        0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
    ];

    let mut h = H_INIT;
    let bit_len = (data.len() as u128) * 8;
    let mut padded = Vec::with_capacity(((data.len() + 17 + 127) / 128) * 128);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 128) != 112 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u64; 80];
    for chunk in padded.chunks_exact(128) {
        for i in 0..16 {
            let off = i * 8;
            w[i] = u64::from_be_bytes([
                chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3],
                chunk[off + 4], chunk[off + 5], chunk[off + 6], chunk[off + 7],
            ]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 64];
    for (i, word) in h.iter().enumerate() {
        out[i * 8..(i + 1) * 8].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha512(key: &[u8], msg: &[u8]) -> [u8; 64] {
    let mut k_block = [0u8; 128];
    if key.len() > 128 {
        let hashed = sha512_digest(key);
        k_block[..64].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 128];
    let mut opad = [0x5cu8; 128];
    for i in 0..128 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Vec::with_capacity(128 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let inner_hash = sha512_digest(&inner);

    let mut outer = [0u8; 192];
    outer[..128].copy_from_slice(&opad);
    outer[128..].copy_from_slice(&inner_hash);
    sha512_digest(&outer)
}

fn b64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Format a qBittorrent v4.2+/v5.x `WebUI\Password_PBKDF2` value (`PBKDF2-HMAC-SHA512`, 100,000 rounds, 16B salt, 64B key).
pub fn format_qbit_password_pbkdf2(password: &str, salt_16: &[u8; 16]) -> String {
    let mut salt_and_idx = [0u8; 20];
    salt_and_idx[..16].copy_from_slice(salt_16);
    salt_and_idx[16..].copy_from_slice(&1u32.to_be_bytes());

    let pw_bytes = password.as_bytes();
    let mut u = hmac_sha512(pw_bytes, &salt_and_idx);
    let mut derived = u;
    for _ in 1..100_000 {
        u = hmac_sha512(pw_bytes, &u);
        for j in 0..64 {
            derived[j] ^= u[j];
        }
    }
    format!("\"@ByteArray({}:{})\"", b64_encode(salt_16), b64_encode(&derived))
}

pub(super) fn ini_has_nonempty_pbkdf2(existing: &str) -> bool {
    let mut in_prefs = false;
    for line in existing.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_prefs = t.eq_ignore_ascii_case("[Preferences]");
            continue;
        }
        if in_prefs {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(r"WebUI\Password_PBKDF2") {
                    let val = v.trim().trim_matches('"');
                    if val.starts_with("@ByteArray(") && val.contains(':') && val.len() > 30 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub(super) fn pick_usable_webui_port(requested: u16, existing_ini: &str) -> u16 {
    if let Some(existing_port) = read_existing_webui_port(existing_ini) {
        if is_local_port_free(existing_port) {
            return existing_port;
        }
    }
    if is_local_port_free(requested) {
        return requested;
    }
    for candidate in [18080u16, 8088, 8090, 28080] {
        if is_local_port_free(candidate) {
            return candidate;
        }
    }
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(requested)
}

/// Non-destructively patch `[Preferences]` (and `[LegalNotice]`) in `qBittorrent.ini` so WebUI listens
/// on `127.0.0.1:<port>` with `LocalHostAuth=false`. If `new_pbkdf2` is provided (when no password hash
/// existed yet, required by qBittorrent v4.6.1+/v5.x!), injects `WebUI\Username=admin` + `WebUI\Password_PBKDF2`.
pub fn patch_qbit_ini_content(existing: &str, port: u16) -> String {
    patch_qbit_ini_content_with_auth(existing, port, None)
}

pub fn patch_qbit_ini_content_with_auth(
    existing: &str,
    port: u16,
    new_pbkdf2: Option<&str>,
) -> String {
    let mut desired: Vec<(&str, String)> = vec![
        (r"WebUI\Enabled", "true".to_string()),
        (r"WebUI\Address", "127.0.0.1".to_string()),
        (r"WebUI\Port", port.to_string()),
        (r"WebUI\LocalHostAuth", "false".to_string()),
        (r"WebUI\AuthSubnetWhitelistEnabled", "true".to_string()),
        (r"WebUI\AuthSubnetWhitelist", "127.0.0.1/32".to_string()),
        (r"WebUI\HostHeaderValidation", "false".to_string()),
        (r"WebUI\CSRFProtection", "false".to_string()),
        (r"WebUI\HTTPS\Enabled", "false".to_string()),
    ];
    if let Some(pbkdf2_val) = new_pbkdf2 {
        desired.push((r"WebUI\Username", "admin".to_string()));
        desired.push((r"WebUI\Password_PBKDF2", pbkdf2_val.to_string()));
    }

    let line_ending = if existing.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out_lines: Vec<String> = Vec::new();
    let mut in_preferences = false;
    let mut saw_preferences = false;
    let mut in_legal = false;
    let mut saw_legal = false;
    let mut saw_legal_accepted = false;
    let mut written_keys: std::collections::HashSet<String> = std::collections::HashSet::new();

    for raw_line in existing.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_preferences {
                for (k, v) in &desired {
                    if !written_keys.contains(&k.to_ascii_lowercase()) {
                        out_lines.push(format!("{k}={v}"));
                        written_keys.insert(k.to_ascii_lowercase());
                    }
                }
            }
            if in_legal && !saw_legal_accepted {
                out_lines.push("Accepted=true".to_string());
                saw_legal_accepted = true;
            }
            in_preferences = trimmed.eq_ignore_ascii_case("[Preferences]");
            in_legal = trimmed.eq_ignore_ascii_case("[LegalNotice]");
            if in_preferences {
                saw_preferences = true;
            }
            if in_legal {
                saw_legal = true;
            }
            out_lines.push(raw_line.to_string());
            continue;
        }

        if in_legal {
            if let Some((k_part, _)) = trimmed.split_once('=') {
                if k_part.trim().eq_ignore_ascii_case("Accepted") {
                    out_lines.push("Accepted=true".to_string());
                    saw_legal_accepted = true;
                    continue;
                }
            }
        }

        if in_preferences {
            if let Some((k_part, _)) = trimmed.split_once('=') {
                let key_clean = k_part.trim();
                if let Some((canonical_k, val)) = desired
                    .iter()
                    .find(|(dk, _)| dk.eq_ignore_ascii_case(key_clean))
                {
                    out_lines.push(format!("{canonical_k}={val}"));
                    written_keys.insert(canonical_k.to_ascii_lowercase());
                    continue;
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    if in_legal && !saw_legal_accepted {
        out_lines.push("Accepted=true".to_string());
    }
    if !saw_legal {
        let mut legal_header = vec!["[LegalNotice]".to_string(), "Accepted=true".to_string()];
        if !out_lines.is_empty() {
            legal_header.push(String::new());
        }
        legal_header.extend(out_lines);
        out_lines = legal_header;
    }

    if !saw_preferences {
        if !out_lines.is_empty() && !out_lines.last().unwrap().is_empty() {
            out_lines.push(String::new());
        }
        out_lines.push("[Preferences]".to_string());
        for (k, v) in &desired {
            out_lines.push(format!("{k}={v}"));
        }
    } else if in_preferences {
        for (k, v) in &desired {
            if !written_keys.contains(&k.to_ascii_lowercase()) {
                out_lines.push(format!("{k}={v}"));
            }
        }
    }

    let mut joined = out_lines.join(line_ending);
    joined.push_str(line_ending);
    joined
}
