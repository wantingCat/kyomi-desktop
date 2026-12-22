# Desktop AniList reconciliation

Desktop exposes OAuth through [anilist_start_oauth](../../src-tauri/src/commands/settings.rs). The [OAuth flow](../../src-tauri/src/anilist_sync.rs) calls `connect_with_token` internally after receiving a token. Manual token entry is available on Mobile only.

The service also handles account lookup, a cached list, mutation queue and background synchronization. Catalog metadata and a user's list entry have different lifetimes. A media match does not imply account access.

## How progress moves

- `local_watched_progress` considers nonempty digit-only keys in `watch_state`. It uses the greater of count and highest numeric key. Gaps therefore matter. Watching episode 8 alone can imply progress 8. Fractional and special keys are excluded.
- `decide_merge` ordinarily takes the greater progress. Remote progress ahead requests a pull. Local ahead requests a push only for owned media or an existing remote entry. A known total can imply COMPLETED. An absent or PLANNING status can become CURRENT.
- REPEATING is handled separately. Ordinary merge preserves remote rewatch progress because lifetime watched history cannot identify the current pass. Inspect `on_episode_watched` for event-specific behavior.
- Explicit unwatch can enqueue a lowering mutation. Protect pending work from a later cached reconciliation. Review `sync_lock` and the locked versus unlocked queue functions when changing concurrency.

## Failure handling

Trace `anilist_entries` and `anilist_scrobble_queue` before and after a failed mutation, retry and pull. A LAN completion can create watch state before an external mutation succeeds. [Mobile account handoff](wifi-transfer.md) can fail independently of local progress. Do not log token values, OAuth redirects or backup secrets.

Test offline unwatch followed by reconciliation, an unknown total, a rewatch, a missing list entry and a fractional completion. Assert queue contents, remote request variables and local watched keys independently.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
