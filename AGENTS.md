---
description: Guidelines for writing Kyomi Desktop changelogs and release notes in plain, user-facing English.
---

# Kyomi Desktop Agent Rules

## User-Facing Changelogs & Release Notes

When writing or updating entries in `src/lib/changelog.ts`, GitHub Release notes, updater `notes`, or any "What's New" copy:

- **Write for everyday users, not developers.** Describe the visible benefit or the bug the user actually experienced—not how it was fixed under the hood.
- **Keep each bullet short and scannable.** Aim for one clear, plain-English sentence per item.
- **Avoid technical jargon and internals.** Do not include DLL/file counts, memory/timing benchmarks, compiler/build details, OS APIs (e.g. `\\?\` paths, Job Objects), renderer/GPU terms (e.g. FBO, MSAA, CurveRenderer), IPC/mutex/SQLite lock details, or internal file/class/function names.
- **Keep familiar user-facing names.** Product and feature names users see in the app (Kyomi Player, furigana, pitch accent, Jimaku, qBittorrent, SeaDex, Kyomi Mobile) are fine when helpful.
- **Match the existing badge type** (`new`, `improvement`, `fix`) cleanly without adding technical root-cause explanations.

### Examples

- **Good:** `Improved player launch time so episodes open much faster.`
  - **Avoid:** `Slimmed player bundle (188 → 61 DLLs), lazy-loaded OptionsWindow/MeCab/AudioPlayer, and added 0-RAM --warmup.`
- **Good:** `Fixed frame drops and stuttering during playback, including in fullscreen and with furigana subtitles enabled.`
  - **Avoid:** `Removed 8x MSAA FBO blit and switched furigana rendering to Qt 6 CurveRenderer.`
- **Good:** `Fixed a bug where the player wasn't auto-loading Japanese subtitles for episodes with long names or folder paths.`
  - **Avoid:** `Fixed \\?\ extended-length path normalization in subtitle auto-load and picker discovery.`
