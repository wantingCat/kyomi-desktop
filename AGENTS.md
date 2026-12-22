---
description: Kyomi Desktop development, documentation, verification and user-facing release notes.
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

## Desktop development

This is Kyomi Desktop. The companion is Kyomi Mobile (often checked out as `../ani-jimaku`). Desktop uses SvelteKit, Tauri/Rust and a separate Qt player. Preserve the release-copy rules above.

## Start here

1. Read [the architecture map](ARCHITECTURE.md) and the relevant section of [the stabilization register](docs/stabilization.md). Check `git status -sb` and the current diff before editing. Preserve unrelated changes.
2. Use the map to open just the relevant feature notes and [decision records](docs/decisions/README.md). Follow links to the implementation and tests. If a document and code disagree, establish the intended behavior with a failing example and record the discrepancy.
3. For episode matching, read [the identity contract](docs/contracts/episode-identity.md) first. For transfers, sync or discovery, read [the protocol](docs/contracts/desktop-mobile-protocol.md) and inspect the peer handler. Confirm the other checkout is available before claiming parity.
4. Reproduce a bug at the closest public boundary before changing behavior. Cover the failure, a successful retry and preservation of unrelated data. Keep fixes reviewable and separate unrelated refactors.
5. Use [the verification guide](docs/development/testing.md). Report the commands run, any failures or skipped checks and which platform was exercised. State explicitly when a mock, loopback or existing binary was used.

## Protect user data

- Use temporary libraries, test accounts and isolated databases. Never use a personal library for destructive tests. Keep credentials, private payloads, signing material and absolute user paths out of logs and fixtures.
- Treat a title as a display label. Preserve known media IDs, seasons and fractional numbers. A special in a TV folder must not advance regular AniList progress. Check both matching and downstream cleanup.
- Keep local subtitle offsets and selections on ordinary progress sync. A replacement can invalidate timing only for the intended video and language. Check crash recovery between filesystem and database changes.
- Preserve confirmed partial successes and report failures separately. A transfer can finish sending bytes before the phone finishes importing. Test delayed responses and cancellation.
- Keep explicit user choices intact across asynchronous refreshes. Check persisted settings as well as visible state.

## Verify runtime behavior before documenting it

- Trace a real entry point to the implementation and its observable effect. Check the caller, registration, defaults, feature flags and platform conditions. A function name, comment, enum variant or test double alone cannot establish reachability.
- For Desktop, follow a UI action through the API and registered Tauri command, or start from setup for a background worker. For shared state, find who populates it and who consumes it. For native playback, verify which executable and arguments the launch path actually selects.
- Link the relevant source. Distinguish active behavior from legacy code, intended policy and unverified hypotheses. Say what was inspected, built or actually run. For test counts include filters and skips. Record maintenance candidates in [technical debt](docs/technical-debt.md) and user-facing regressions in [stabilization](docs/stabilization.md).

## Keep the next session useful

Update affected docs with changes to ownership, schema, protocols, test commands or release triggers. Mirror shared contract changes in both repositories and keep fixtures aligned. Record durable tradeoffs in a decision record. Update the stabilization entry with evidence and remaining verification when fixing a tracked issue. See [development conventions](docs/development/coding-conventions.md).

Keep Git operations within the user's request. Check the destination and [release triggers](docs/development/build-and-release.md) before publishing. A local commit is separate from permission to push or release.

## Desktop checks

- Follow a UI action through `src/lib/api.ts`, command registration in `src-tauri/src/lib.rs` and `commands/` to its service. Check IPC casing and event listeners together.
- Scope DB guards tightly. Read access can fall back to the writer mutex. Release guards before another acquisition, network I/O or an await. Account for concurrent scan, watcher, player and sync work.
- Check fresh and upgraded DBs for schema changes. Check backup import/export if persisted fields change. Distinguish `kyomi.db`, `dictionary.db` and files on disk.
- UI changes typically need `npm run check` and `npm test`. Rust changes need `cargo test --manifest-path src-tauri/Cargo.toml --lib`. Changes under `kyomi-player/` also need a native build and playback verification.
- Use `scripts/test-mobile-transfer.ps1` for the cross-app resend scenario. Ordinary Rust tests alone skip that peer. A push of a `v*` tag can publish a release.
