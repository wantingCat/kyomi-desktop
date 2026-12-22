# Desktop playback

[Player integration](../../src-tauri/src/player.rs) is the boundary between an episode in Kyomi and an external process. [Launch](../../src-tauri/src/player/launch.rs), [detection](../../src-tauri/src/player/detection.rs), preferences and installation live under `src-tauri/src/player/`. The bundled player has its own [C++ entry point](../../kyomi-player/src/main.cpp) and build.

The [frontend player type](../../src/lib/api.ts) exposes only `kyomi`. [Preferences](../../src-tauri/src/player/preferences.rs) select `Kind::Kyomi` and `play_with_extra_subs_from` resolves that executable even for [open_file](../../src-tauri/src/commands/library.rs). If detection fails, the launch returns an error. Legacy VLC, MPC and system-handler branches are outside this playback path.

| Channel | Purpose |
|---|---|
| mpv-compatible JSON IPC | Control playback, query position and duration and load subtitles for a compatible session |
| [Kyomi RPC](../../src-tauri/src/player_bridge.rs) | Newline-delimited JSON over a named pipe or Unix socket. Session identity, player settings, lookup events and word status |

## Warmup and launch

[Startup](../../src-tauri/src/lib.rs) schedules `warm_standby_delayed`. When enabled by `pref.player_prewarm` and allowed by the playback checks, it runs `kyomi-player --warmup` to prime caches and exits. The [standby slot](../../src-tauri/src/service.rs) starts empty and the current warmup never populates it. A normal playback launch starts a fresh player process. Distinguish this from advancing to another episode inside an active session.

## Session checks

- Resolve the actual video path, episode key, preferred tracks and player executable. Inspect active path, IPC identity and RPC sender before applying a late event.
- [Progress logic](../../src-tauri/src/player/progress.rs) uses seconds. `reached` requires positive duration and a ratio at or above the threshold. The resume helper gives a three-second lead-in only beyond 15 seconds and below completion. Check the user's resume setting separately.
- Crossing the threshold, saving partial progress and selecting the next episode have different side effects. Inspect watched state, AniList queue, local ownership and franchise traversal. Exercise a missing next episode, a fractional key and switching shows during a lookup.
- For a broken lookup follow `session_init`, `word_lookup` and `set_word_status` into [dictionary and study](dictionary.md). For missing subtitles inspect [selection](subtitles.md) before changing rendering.

Native changes require rebuilding and staging the player. Confirm the executable being launched is the one rebuilt. Test start, seek, pause, close, resume, autoplay and process exit with disposable videos.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
