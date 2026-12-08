fn main() {
    tauri_build::build();
    // Ensure `cargo test --lib` on Windows also gets the Win32 Common-Controls v6
    // manifest dependency (otherwise `comctl32.dll` v5 fails at startup with 0xc0000139),
    // without linking `resource.lib` a second time (which causes CVT1100 duplicate VERSION in `tauri dev`).
    #[cfg(windows)]
    if std::env::var("PROFILE").as_deref() != Ok("release") {
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
