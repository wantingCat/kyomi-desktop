# Desktop playback

[Player integration](../../src-tauri/src/player.rs) is the boundary between an episode in Kyomi and an external process. [Launch](../../src-tauri/src/player/launch.rs), [detection](../../src-tauri/src/player/detection.rs), preferences and installation live under `src-tauri/src/player/`. The bundled player has its own [C++ entry point](../../kyomi-player/src/main.cpp) and build.

| Channel | Purpose |
|---|---|
| mpv-compatible JSON IPC | Control playback, query position and duration and load subtitles for a compatible session |
| [Kyomi RPC](../../src-tauri/src/player_bridge.rs) | Newline-delimited JSON over a named pipe or Unix socket. Session identity, player settings, lookup events and word status |
| VLC or MPC web control | Player-specific tracking with different availability and configuration requirements |
| OS default handler | Opens a file without the same tracking guarantees |

## Session checks

- Resolve the actual video path, episode key, preferred tracks and player executable. Distinguish a cold launch from a reused standby process. Inspect active path, IPC identity and RPC sender before applying a late event.
- [Progress logic](../../src-tauri/src/player/progress.rs) uses seconds. `reached` requires positive duration and a ratio at or above the threshold. The resume helper gives a three-second lead-in only beyond 15 seconds and below completion. Check the user's resume setting separately.
- Crossing the threshold, saving partial progress and selecting the next episode have different side effects. Inspect watched state, AniList queue, local ownership and franchise traversal. Exercise a missing next episode, a fractional key and switching shows during a lookup.
- For a broken lookup follow `session_init`, `word_lookup` and `set_word_status` into [dictionary and study](dictionary.md). For missing subtitles inspect [selection](subtitles.md) before changing rendering.

Native changes require rebuilding and staging the player. Confirm the executable being launched is the one rebuilt. Test start, seek, pause, close, resume, autoplay and process exit with disposable videos.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
