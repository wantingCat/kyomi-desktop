# Desktop subtitles

[The facade](../../src-tauri/src/subtitles.rs) exposes linked subtitle operations, reference extraction, retiming and candidate selection. Trace the caller in [commands](../../src-tauri/src/commands/subtitles.rs) before changing a helper. A saved link, file on disk and subtitle currently loaded by a player may all differ.

## Search to playback

1. Jimaku search uses [episode identity](episode-identification.md) when scoring candidates. Search results and file names are external input. Verify the target again during download.
2. [process_download](../../src-tauri/src/subtitles/jimaku.rs) checks a direct file against the requested key. For archives inspect [extraction](../../src-tauri/src/subtitles/archive.rs), preview matches and the one-file branch. General preview can see library sidecars. Download processing filters matches to the extracted paths.
3. Inspect originals under `sub_originals/<anilist_id>` in application data and `linked_subtitles` records together. Track pending link updates and errors. Preserve unrelated links if a pack partially fails. Check local folder discovery and language preferences before inferring that a download was necessary.
4. [Alignment](../../src-tauri/src/subtitles/alignment.rs) parses timed spans, fits a model against reference timing and rewrites timestamps. Inspect [Matroska handling](../../src-tauri/src/subtitles/matroska.rs) and [cue loading](../../src-tauri/src/subtitles/cues.rs) for missing dialogue or wrong tracks. A missing reference is distinct from an invalid target.
5. Player hot loading depends on the active session. LAN transfer has its own subtitle selection and destination naming. A successful local retime does not establish what was installed on Mobile.

## Verify a change

Exercise SRT/VTT and ASS timing boundaries, missing reference, language filtering, duplicate versions and ZIP contents. Compare original bytes and links after rejection. For retries inspect [background work](../../src-tauri/src/subtitles/background.rs) and `jimaku_retry_queue`. Use [regressions](../../src-tauri/src/subtitles/tests/regression.rs) plus a playback check for live loading.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
