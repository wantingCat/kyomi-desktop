//! Global Quick Japanese Dictionary popup window & OS-wide hotkey management.
//!
//! Registers a user-configurable global shortcut via `tauri-plugin-global-shortcut` so the
//! learner can press one key combination from any desktop app (even when Kyomi is minimized
//! to the system tray) to toggle a compact Tokyo Night Japanese dictionary popup anchored
//! to the right-hand corner of the active monitor.

use crate::db;
use crate::service::AppState;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const WINDOW_LABEL: &str = "quick-dict";
pub const POPUP_WIDTH: f64 = 400.0;
pub const POPUP_HEIGHT: f64 = 480.0;
const EDGE_MARGIN_LOGICAL: f64 = 16.0;
pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+D";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickDictOpenPayload {
    pub shortcut: String,
    pub corner: String,
    pub hide_on_blur: bool,
}

#[derive(Debug, Clone)]
pub struct QuickDictConfig {
    pub enabled: bool,
    pub shortcut: String,
    pub corner: String,
    pub hide_on_blur: bool,
}

pub fn normalize_corner(raw: &str) -> &'static str {
    if raw.trim().eq_ignore_ascii_case("top-right") {
        "top-right"
    } else {
        "bottom-right"
    }
}

pub fn read_config(st: &AppState) -> QuickDictConfig {
    let conn = st.db_read();
    let get = |k: &str, d: &str| -> String {
        db::get_setting(&conn, &format!("pref.{k}"))
            .ok()
            .flatten()
            .unwrap_or_else(|| d.to_string())
    };
    let enabled_raw = get("quick_dict_enabled", "1");
    let enabled = enabled_raw != "0" && !enabled_raw.eq_ignore_ascii_case("false");
    let shortcut = get("quick_dict_shortcut", DEFAULT_SHORTCUT).trim().to_string();
    let corner = normalize_corner(&get("quick_dict_corner", "bottom-right")).to_string();
    let hide_raw = get("quick_dict_hide_on_blur", "1");
    let hide_on_blur = hide_raw != "0" && !hide_raw.eq_ignore_ascii_case("false");
    QuickDictConfig {
        enabled,
        shortcut,
        corner,
        hide_on_blur,
    }
}

/// Compute physical `(x, y)` coordinates placing a `win_w × win_h` window inside the
/// target monitor's work area (`work_x, work_y, work_w, work_h`) with `margin` pixels
/// of breathing room on either the `"bottom-right"` or `"top-right"` corner.
pub fn compute_corner_position(
    work_x: i32,
    work_y: i32,
    work_w: i32,
    work_h: i32,
    win_w: i32,
    win_h: i32,
    margin: i32,
    corner: &str,
) -> (i32, i32) {
    let right_x = work_x + work_w - win_w - margin;
    let x = right_x.max(work_x + margin.min((work_w - win_w).max(0)));
    let y = if normalize_corner(corner) == "top-right" {
        work_y + margin
    } else {
        (work_y + work_h - win_h - margin).max(work_y + margin)
    };
    (x, y)
}

fn position_popup_window(app: &AppHandle, w: &WebviewWindow, corner: &str) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|pos| app.monitor_from_point(pos.x, pos.y).ok().flatten())
        .or_else(|| w.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());

    if let Some(mon) = monitor {
        let scale = mon.scale_factor().max(1.0);
        let work = mon.work_area();
        let win_w = (POPUP_WIDTH * scale).round() as i32;
        let win_h = (POPUP_HEIGHT * scale).round() as i32;
        let margin = (EDGE_MARGIN_LOGICAL * scale).round() as i32;
        let (x, y) = compute_corner_position(
            work.position.x,
            work.position.y,
            work.size.width as i32,
            work.size.height as i32,
            win_w,
            win_h,
            margin,
            corner,
        );
        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    }
}

fn ensure_popup_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(existing) = app.get_webview_window(WINDOW_LABEL) {
        return Ok(existing);
    }
    WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::App("quick-dict".into()))
        .title("Kyomi Quick Dictionary")
        .inner_size(POPUP_WIDTH, POPUP_HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(true)
        .visible(false)
        .build()
        .map_err(|e| format!("Failed to create Quick Dictionary window: {e}"))
}

pub fn current_payload(app: &AppHandle) -> QuickDictOpenPayload {
    if let Some(st) = app.try_state::<Arc<AppState>>() {
        let cfg = read_config(st.inner());
        QuickDictOpenPayload {
            shortcut: cfg.shortcut,
            corner: cfg.corner,
            hide_on_blur: cfg.hide_on_blur,
        }
    } else {
        QuickDictOpenPayload {
            shortcut: DEFAULT_SHORTCUT.to_string(),
            corner: "bottom-right".to_string(),
            hide_on_blur: true,
        }
    }
}

pub fn show_popup(app: &AppHandle) -> Result<(), String> {
    let payload = current_payload(app);
    let w = ensure_popup_window(app)?;
    position_popup_window(app, &w, &payload.corner);
    let _ = w.set_always_on_top(true);
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    let _ = w.emit("quick-dict-open", &payload);
    Ok(())
}

pub fn hide_popup(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(WINDOW_LABEL) {
        let _ = w.hide();
    }
}

pub fn toggle_popup(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(WINDOW_LABEL) {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
            return;
        }
    }
    if let Err(e) = show_popup(app) {
        crate::klog!("[kyomi] quick_dict show failed: {e}");
    }
}

pub fn refresh_visible_popup(app: &AppHandle) {
    let payload = current_payload(app);
    if let Some(w) = app.get_webview_window(WINDOW_LABEL) {
        if w.is_visible().unwrap_or(false) {
            position_popup_window(app, &w, &payload.corner);
        }
        let _ = w.emit("quick-dict-prefs", &payload);
    }
}

pub fn close_popup(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(WINDOW_LABEL) {
        let _ = w.destroy();
    }
}

#[cfg(desktop)]
pub fn apply_shortcut(
    app: &AppHandle,
    enabled: bool,
    shortcut_str: &str,
    rollback: Option<(bool, String)>,
) -> Result<(), String> {
    use std::str::FromStr;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

    let gs = app.global_shortcut();
    let trimmed = shortcut_str.trim();

    if !enabled || trimmed.is_empty() {
        let _ = gs.unregister_all();
        return Ok(());
    }

    let parsed = Shortcut::from_str(trimmed)
        .map_err(|e| format!("Invalid shortcut \"{trimmed}\": {e}"))?;

    let _ = gs.unregister_all();
    match gs.on_shortcut(parsed, |app_handle, _shortcut, event| {
        if event.state() == ShortcutState::Pressed {
            toggle_popup(app_handle);
        }
    }) {
        Ok(()) => {
            crate::klog!("[kyomi] registered global quick-dictionary shortcut: {trimmed}");
            Ok(())
        }
        Err(e) => {
            // Roll back to previous working shortcut so the user isn't left without one.
            if let Some((prev_enabled, prev_sc)) = rollback {
                if prev_enabled && !prev_sc.trim().is_empty() {
                    if let Ok(prev_parsed) = Shortcut::from_str(prev_sc.trim()) {
                        let _ = gs.on_shortcut(prev_parsed, |app_handle, _shortcut, event| {
                            if event.state() == ShortcutState::Pressed {
                                toggle_popup(app_handle);
                            }
                        });
                    }
                }
            }
            Err(format!(
                "Could not register \"{trimmed}\" — it may already be in use by Windows or another app ({e})."
            ))
        }
    }
}

#[cfg(not(desktop))]
pub fn apply_shortcut(
    _app: &AppHandle,
    _enabled: bool,
    _shortcut_str: &str,
    _rollback: Option<(bool, String)>,
) -> Result<(), String> {
    Ok(())
}

pub fn init_from_db(app: &AppHandle, st: &AppState) {
    let cfg = read_config(st);
    if !cfg.enabled || cfg.shortcut.is_empty() {
        return;
    }
    if let Err(e) = apply_shortcut(app, cfg.enabled, &cfg.shortcut, None) {
        crate::klog!("[kyomi] startup quick-dict shortcut skipped: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_positions_respect_work_area_and_margins() {
        // 1920x1080 display with 40px Windows taskbar at bottom (work_h = 1040)
        let (bx, by) = compute_corner_position(0, 0, 1920, 1040, 400, 480, 16, "bottom-right");
        assert_eq!((bx, by), (1504, 544));

        let (tx, ty) = compute_corner_position(0, 0, 1920, 1040, 400, 480, 16, "top-right");
        assert_eq!((tx, ty), (1504, 16));

        // Secondary monitor to the left (negative origin X = -1920, 150% DPI scaled popup 600x720)
        let (lx, ly) = compute_corner_position(-1920, 0, 1920, 1020, 600, 720, 24, "bottom-right");
        assert_eq!((lx, ly), (-624, 276));

        // Unknown corner string safely defaults to bottom-right
        assert_eq!(normalize_corner("anything"), "bottom-right");
        assert_eq!(normalize_corner("TOP-RIGHT"), "top-right");
    }
}
