# Desktop Wi-Fi transfer

Follow [the picker](../../src/lib/components/MobileTransferModal.svelte) → [application state](../../src/lib/app.svelte.ts) or [API](../../src/lib/api.ts) → [commands](../../src-tauri/src/commands/mobile.rs) → [mobile_sync.rs](../../src-tauri/src/mobile_sync.rs). See [the wire contract](../contracts/desktop-mobile-protocol.md) for routes and payloads.

## Discovery and preference

[Discovery](../../src-tauri/src/mobile_sync/discovery.rs) overlaps Bonjour and UDP collection with known host checks. It normalizes and deduplicates candidates, verifies groups up to 48 requests concurrently and restores candidate order. The probe client has a 380 ms connection limit and an eight-second request limit. Group collection can wait for a slow peer.

The quick lookup can return after a successful group. The full picker continues through fixed-port fallback. Known and UDP groups publish early. Verified Bonjour results can wait for another update or completion. Keep the active selection separate from newly discovered candidates. `remember_discovery` refreshes recent candidates. `check_mobile_status` can still write `pref.mobile_last_url` after an await. Verify both UI and DB after a late response.

## Transfers

- `transfer_episodes` checks status, creates the series, then queues local video and optional Japanese subtitle bytes. A subtitle is named for the video stem with `.ja` and optional `.cc` before the extension. Skipping the video need not skip the subtitle. Inspect `mobile-transfer-progress` events separately from the final report.
- `transfer_dictionaries` sends shared ZIPs. Cancellation before the stream completes differs from cancellation after the final bytes. In the latter case the desktop can wait up to 60 seconds for a response. A timeout leaves the actual import uncertain.
- `sync_mobile_state` pulls and pushes progress, exchanges words and can offer an account token. Typical sync requests use six seconds and account handoff uses 25. Preserve verified counts alongside `sync_error` and `anilist_warning`. [Feedback formatting](../../src/lib/mobileTransfer.ts) serves several UI paths.

Use [integration tests](../../src-tauri/src/mobile_sync/integration.rs) for controlled delays and errors, frontend tests for late events, then the real uploader harness. A loopback connection cannot establish that Bonjour or Wi-Fi works on a device.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
