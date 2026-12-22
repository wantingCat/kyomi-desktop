# Kyomi Desktop architecture

Kyomi indexes local video files, associates them with AniList media, launches a player and records watch and language study activity. The Windows app combines a SvelteKit UI, Tauri 2 with Rust services and a separately built Qt/libmpv player. Mobile is a separate HTTP peer with its own database.

## Where to read next

| Task | Reference |
|---|---|
| Understand keys, clocks, migrations and ownership | [Storage](docs/architecture/database.md) |
| Match files and distinguish bonuses | [Local matching](docs/architecture/episode-identification.md) · [Shared examples](docs/contracts/episode-identity.md) |
| Replace, select or retime subtitles | [Subtitles](docs/architecture/subtitles.md) |
| Launch, resume or complete a video | [Playback](docs/architecture/player.md) |
| Reconcile the local library with AniList | [AniList](docs/architecture/anilist.md) |
| Import dictionaries and sync saved words | [Dictionary](docs/architecture/dictionary.md) |
| Find a device or diagnose a partial transfer | [Wi-Fi](docs/architecture/wifi-transfer.md) · [HTTP contract](docs/contracts/desktop-mobile-protocol.md) |
| Prepare and verify a change | [Tests](docs/development/testing.md) · [Build and release](docs/development/build-and-release.md) · [Conventions](docs/development/coding-conventions.md) |
| Understand previous tradeoffs and open risks | [Decisions](docs/decisions/README.md) · [Stabilization](docs/stabilization.md) |
| Plan maintenance after stabilization | [Technical debt](docs/technical-debt.md) |

For agent instructions start at [AGENTS.md](AGENTS.md). Paths in prose are relative to this repository root unless stated otherwise. The two contracts are mirrored in both projects. Review both implementations before changing them.

## Execution model

```mermaid
flowchart LR
  UI[Svelte routes and components] --> API[api.ts]
  API -->|invoke| Cmd[Tauri commands]
  Cmd --> State[AppState and Rust services]
  Workers[Watcher and background jobs] --> State
  State --> DB[(kyomi.db)]
  State --> Dict[(dictionary.db)]
  State --> FS[Library and app files]
  State <-->|IPC| Player[Kyomi Player]
  State <-->|HTTP| Phone[Kyomi Mobile]
  State <-->|events| UI
```

1. [main.rs](src-tauri/src/main.rs) enters [lib.rs](src-tauri/src/lib.rs). Tauri setup opens `kyomi.db` and manages an [AppState](src-tauri/src/service.rs) shared by the services. It allows the app's images and audio cache directories in the asset scope. Despite its name, [allow_all_library_folders_in_scope](src-tauri/src/commands/mod.rs) adds only individual local cover, banner and logo files with recognized image extensions from `media`. Library folders receive no blanket access from that helper.
2. Existing folders can trigger a startup scan. Setup starts watching, automatic backups, AniList sync, Jimaku retries, qBittorrent progress, RSS and storage workers. It schedules a short-lived [player warmup](docs/architecture/player.md) and initializes the quick dictionary. These can operate independently of an open feature screen.
3. [The layout](src/routes/+layout.svelte) runs `app.init()` for normal routes. The quick dictionary has a separate path. [app.svelte.ts](src/lib/app.svelte.ts) coordinates UI state and transfers. Follow [api.ts](src/lib/api.ts) to [commands](src-tauri/src/commands) and the invoke handler in `lib.rs`. Check both serialized field names and event listeners if UI state diverges from the database.
4. Closing a window and exiting the app can have different effects. Check tray handling and the safety copy in `lib.rs` before changing shutdown or cleanup.

## Trace a feature

Paths below `src-tauri/src/` unless indicated.

| Area | Start here | Follow through |
|---|---|---|
| Scan and match | `scan.rs`, `watcher.rs` | `parser.rs` extracts release information, `matcher.rs` helps associate media and `db.rs` stores the results. The [Needs review page](src/routes/review/+page.svelte) lets users resolve library matches. |
| Discover and display | `commands/catalog.rs`, `providers.rs` | `franchise.rs`, `src/routes/discover`, `src/routes/calendar` and `src/lib/mediaDetail.svelte.ts` |
| Acquire and remove media | `commands/downloader.rs` | `indexers.rs`, `qbit.rs` and `qbit/` for searches, RSS and downloads. Check `storage.rs` for automatic removal, protection and queued work. |
| Playback and subtitles | `player.rs`, `subtitles.rs` | Submodules, `player_bridge.rs` and [the bundled player](kyomi-player/src). Desktop and the player have different process lifetimes. |
| Study and statistics | `commands/immersion.rs`, `commands/study.rs` | [Study](src/routes/study), `src/lib/srs.ts` and [Stats](src/routes/stats). The [immersion route](src/routes/immersion/+page.svelte) redirects to `/stats`. |
| Lookups and mining | [Quick Dictionary](src/routes/quick-dict), `commands/anki.rs` | `quick_dict.rs` and `dictionary.rs` handle lookups, `audio.rs` provides pronunciation audio and `anki.rs` handles Anki integration. |
| Data portability | `commands/settings.rs`, `commands/mobile.rs` | `backup.rs` and `backup/` handle backup operations. `mobile_sync.rs` exchanges selected data independently. |

A useful debugging path is to identify the first wrong value at an interface. For a wrong episode inspect the local file association, selected subtitle key, queued transfer name and phone interpretation in that order. For stale UI inspect the persisted result, event emission and active selection before adding another refresh.
