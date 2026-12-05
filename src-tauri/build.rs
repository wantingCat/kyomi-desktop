fn main() {
    tauri_build::build();
    // Ensure `cargo test --lib` on Windows also links the Win32 Common-Controls v6
    // manifest compiled by `tauri_build` (`tauri_build` only sets `rustc-link-arg-bins`),
    // otherwise `comctl32.dll` v5 fails at startup with STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139).
    #[cfg(windows)]
    if std::env::var("PROFILE").as_deref() != Ok("release") {
        if let Ok(out_dir) = std::env::var("OUT_DIR") {
            let res = std::path::Path::new(&out_dir).join("resource.lib");
            if res.exists() {
                println!("cargo:rustc-link-arg={}", res.display());
            }
        }
    }
}
