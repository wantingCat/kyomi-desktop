# Kyomi LAN protocol v2

Mirrored reference for Desktop `src-tauri/src/mobile_sync.rs` and Mobile `lib/features/transfer/wifi_transfer_server.dart`. Mobile serves HTTP. Desktop initiates requests. Both applications may initiate separate AniList requests. See [local diagnostics](../architecture/wifi-transfer.md) and [episode identity](episode-identity.md).

**Privacy boundary.** The current Shelf routes do not require a pairing credential. The dashboard can modify files and the optional account handoff sends a bearer token. Use a trusted private network, confirm the intended device and avoid exposing the port or capturing real tokens in traces. Discovery identifies a candidate, not authenticated ownership.

## Discovery and capabilities

Mobile tries TCP ports 8080, 8088, 8765 then an OS-assigned port. UDP `KYOMI_DISCOVER` on 48888 can return the selected port. Bonjour uses `_kyomi._tcp.local.` where supported. Desktop verifies candidates via `GET /api/status`. A scan of the fixed ports cannot alone locate an arbitrary dynamic port. A manual address should include the actual port.

Status includes `app` (Kyomi), `protocolVersion` (2), `platform`, `deviceName`, `anilistConnected`, storage totals, `series` and `dictionaries`. Series can carry `anilistId` and episode records with `videoName` and `videoSizeBytes`. Missing metadata is possible. Desktop state sync returns early below v2. Preserve compatibility with devices missing newer status fields.

## Typical exchange

```mermaid
sequenceDiagram
  participant D as Desktop
  participant M as Mobile
  D->>M: GET /api/status
  D->>M: POST /api/series
  M-->>D: Folder name and optional ID
  loop Queued files
    D->>M: POST /api/upload with raw bytes
    M-->>D: File result or error
  end
  opt State sync v2
    D->>M: GET then POST /api/sync/progress
    D->>M: GET then POST /api/sync/words
    opt Desktop has credentials and Mobile appears disconnected
      D->>M: POST /api/sync/anilist-auth
    end
  end
```

State sync may run independently. Dictionary upload is a separate batch. Success of one request does not imply whole-batch success.

## HTTP surface

Paths below start with `/api/`. Use JSON unless raw bytes are specified. Percent-encode query values. Check HTTP status before decoding success fields. Errors may contain text.

| Method and path | Request | Success semantics |
|---|---|---|
| GET `status` | No body | Current snapshot above. A cold library scan may take time |
| POST `series` | Nonempty `name`, optional `anilistId`, `metadata`, `posterBase64`, `bannerBase64` | `ok`, folder `name`, optional ID. Metadata may precede video bytes |
| POST `upload?series=…&filename=…` | Raw file. Optional `skipIdentical=true` for subtitles | `ok`, `file`, `sizeBytes`, `unchanged`. A concurrent upload to the same active target can return 409 |
| POST `upload-dictionary?filename=…` | Raw Yomitan ZIP | `ok`, `dictionary`, `terms` after import. Desktop (`d78e9ec`) validates `ok: true`, non-empty `dictionary`, and non-negative integer `terms` before reporting completion |
| DELETE `file?path=…` | Dashboard request for a path within the media root | Destructive. Verify companion cleanup with disposable data |
| GET / POST `sync/progress` | GET returns `items`. POST accepts `items` and optional `playback` | POST replies with `ok` and `updated` |
| GET `sync/words?since=0` | Millisecond lower bound | `words` array |
| POST `sync/words` | `words` array, Mobile also accepts `items` | `ok` and `inserted` |
| POST `sync/anilist-auth` | `token` | Account validation and connection. Success includes `ok`, `userId`, `userName` and `avatarUrl` |

## Progress and conflicts

Example POST body with a fractional episode and illustrative timestamp:

```json
{
  "items": [{
    "seriesName": "Example", "anilistId": 42, "episodeNumber": 12.5,
    "positionMs": 42000, "durationMs": 1440000,
    "completed": false, "updatedAt": 1700000000123
  }],
  "playback": {"thresholdPercent": 85, "resume": true}
}
```

- Times on the wire are milliseconds. `updatedAt` is an epoch timestamp. A device clock error can affect conflict resolution. Do not replace a received clock with receipt time. GET can include `videoName`. Explicit `isSpecial: true` rows are skipped.
- Desktop compares against both watched and resume clocks, falling back to legacy seconds times 1000. Explicit completion or reaching the configured threshold can mark watched at an equal or newer clock and clear resume progress. Incomplete positive positions need a strictly newer clock. A partial rewatch can coexist with earlier watched history.
- Mobile validates time values and playback settings (integer threshold 50–100, boolean resume). It matches by ID and number, then compatible series and file names or numbers. It applies settings and eligible updates in one transaction. Older progress is ignored. A tied completion can move position to the existing duration when adopting a stricter threshold would otherwise lose completion. The clock stays unchanged.
- Sending settings with an empty items array is meaningful. Local subtitle offset and external subtitle selection are outside the progress payload.

## Saved words, retries and confirmation

Word records carry `expression`, `reading`, `glossarySummary`, `sentence`, `timestampMs` and `createdAt`. Mobile may include series and episode titles and its own ID. Desktop pulls from zero and sends batches of up to 200. Mobile sync deduplicates by expression, reading and sentence. Desktop separates word and context storage. Counts reflect local operations. There is no deletion tombstone in this exchange.

Video skipping uses status name and size, which cannot detect different same-size bytes. Desktop still sends paired subtitle bytes. Mobile compares the existing file when requested and retries pending cleanup even on equal bytes. A failed cleanup may follow a successful install. A cancelled dictionary upload may still finish importing. Confirm the remote state before destructive retries.

Keep confirmed counts, step errors and optional account warnings visible together. Test malformed responses, lost acknowledgements and retries after partial success. When extending a field, update both serializers, this document, fixtures and [cross-app checks](../development/testing.md).
