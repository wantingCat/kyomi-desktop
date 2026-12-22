# Desktop technical debt

Open maintenance candidates from the review of Desktop `0693354`. Track user-visible failures and their reproductions in [stabilization](stabilization.md). Recheck current callers before removing code. Each item below is a proposal. When closing one, record the commit, tests and any remaining platform checks.

## D1 · Legacy player selection and control paths

[Player detection](../src-tauri/src/player/detection.rs) still defines several kinds, but `Kind::parse` returns Kyomi. [Preferences](../src-tauri/src/player/preferences.rs) and the [frontend type](../src/lib/api.ts) agree. [Player integration](../src-tauri/src/player.rs) still describes VLC, MPC and OS fallback as active choices.

**Follow-up.** Inventory callers of detection, control and installation helpers, including tests and platform-specific code. Update the source comments and retire unreachable paths only after checking compatibility with older preferences. Preserve mpv IPC used by Kyomi Player.

**Close when** supported choices agree across settings, launch and comments. Test library playback, opening a file directly, missing bundled executable, progress and autoplay.

## D2 · Standby state without a producer

[AppState](../src-tauri/src/service.rs) initializes `standby_player` empty. [Launch and shutdown](../src-tauri/src/player/launch.rs) take from that slot, while the current warmup process exits. [The bridge](../src-tauri/src/player_bridge.rs) still has a standby RPC helper. Names and comments can lead a maintainer to expect a waiting child.

**Follow-up.** Separate the short-lived warmup from any unused standby lifecycle. Trace every writer, process handle and shutdown path before removing anything. Keep the active session RPC and the user's prewarm preference intact.

**Close when** the documented [launch sequence](architecture/player.md) matches process observations with warmup enabled and disabled. Check first play, rapid relaunch, tray, quit and orphan processes.

## D3 · Asset permission helper name

[allow_all_library_folders_in_scope](../src-tauri/src/commands/mod.rs) registers individual artwork files. [Startup](../src-tauri/src/lib.rs) and [backup import](../src-tauri/src/commands/settings.rs) call it. The name overstates the access granted.

**Follow-up.** Rename it around local media artwork and align nearby comments. Keep existing extension and URL checks. Do not broaden scope to match the old name.

**Close when** local covers, banners and logos load after restart and import, and unrelated library files receive no additional permissions.

## D4 · Verification gaps at publication

[CI](../.github/workflows/ci.yml) runs Rust library tests. [Release](../.github/workflows/release.yml) can package a different ref without rerunning them. The [native smoke checks](../scripts/build-player.ps1) exercise startup flags only.

**Follow-up.** Evaluate requiring Rust evidence for the exact release commit and a playback check for changed native code. Preserve a build-only path for routine verification. Test proposed workflow changes without dispatching a release.

**Close when** the release checklist identifies the tested commit and clearly distinguishes frontend, Rust, native startup and media playback results.

[Architecture](../ARCHITECTURE.md) · [Testing](development/testing.md) · [Build and release](development/build-and-release.md)
