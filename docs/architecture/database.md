# Desktop storage and migration

[Startup](../../src-tauri/src/lib.rs) chooses the app data directory and opens `kyomi.db`. [db.rs](../../src-tauri/src/db.rs) defines the schema, configures WAL and foreign keys, and checks `PRAGMA user_version`. Fresh databases use the consolidated schema (still named `SCHEMA_V1`) at version 7 in the reviewed baseline. Older versions take incremental upgrade paths.

| Concern | Primary records | Also check |
|---|---|---|
| Scanned library | `libraries`, `library_folders`, `match_groups`, `local_files` | File paths, watcher scope and incomplete downloads |
| Catalog | `media`, `media_relations`, `episodes` | AniList identity versus TVDB season/episode and absolute numbering |
| Playback | `watch_state`, `watch_progress`, `media_track_prefs` | Watched history and partial position can coexist. Compare both timestamps |
| Subtitle availability | `linked_subtitles`, `jimaku_cache`, `jimaku_retry_queue` | Originals, retimed outputs and adjacent files on disk |
| External list | `anilist_entries`, `anilist_scrobble_queue` | Cached remote state and outstanding local intent |
| Study | `immersion_words`, `immersion_contexts`, `immersion_sessions`, `study_scores`, `anki_mined_cards` | Separate dictionary data and external Anki state |
| Preferences and integration state | `settings` | Key/value store including `pref.quick_dict_shortcut` and `pref.mobile_last_url`. Sensitive keys are filtered on export. |
| Storage policy | `storage_protected_media`, `storage_auto_delete_queue` | Verify ownership before file removal |

## Transactions and time

[AppState](../../src-tauri/src/service.rs) owns a mutex-protected writer and pooled reads. `db_read()` may also use an ephemeral connection or fall back to a writer guard. Do not acquire a second guard while holding the first. Extract values, release the guard, perform slow work and recheck state before publishing results. Use the same transaction for related writes.

The watch key combines AniList ID and string episode key. Positions and durations here are seconds. Version 7 added millisecond clocks alongside legacy seconds. Read `COALESCE(updated_at_ms, updated_at * 1000)` and the corresponding watched clock when comparing LAN updates. Keep units explicit when writing both representations.

## Backup coverage

[Backup and snapshot](../../src-tauri/src/backup.rs) define the JSON export. It includes filtered settings, libraries, watched rows, resume progress, track preferences, manual matches, indexers and protected media IDs. It excludes `immersion_*` tables, `study_scores`, `anki_mined_cards` and `linked_subtitles`. Restoring track preferences therefore cannot reconstruct subtitle links. Verify these boundaries before relying on an export for migration.

## Changing persisted state

1. Update fresh creation and the migration from the last released schema. Test both against disposable databases, including legacy null millisecond clocks.
2. Trace affected commands, backup snapshot and import options, and protocol conversion. [backup.rs](../../src-tauri/src/backup.rs) handles sensitive settings, URL sanitization, safety copies and restoration. Check whether a new write must mark backup data dirty.
3. Test rollback, reopening, rescan and restoration. A logical backup covers the fields in its snapshot. Do not assume it contains video files, `dictionary.db`, shared ZIPs or every preference. Never copy a live WAL database as a lone main file.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
