# Desktop episode resolution

Start with [the shared cases](../contracts/episode-identity.md). Desktop has several consumers. A fix in one path does not automatically affect the others.

| Question | Code to read |
|---|---|
| Which catalog entry owns a local video? | [Scan](../../src-tauri/src/scan.rs), [release parser](../../src-tauri/src/parser.rs), [matcher](../../src-tauri/src/matcher.rs) |
| Which owned video can accept a subtitle? | [matching.rs](../../src-tauri/src/subtitles/matching.rs) |
| How is a Jimaku result ranked or accepted? | [SeriesIdentity](../../src-tauri/src/subtitles/jimaku/identity.rs), [search and download](../../src-tauri/src/subtitles/jimaku.rs) |
| Can this key travel as progress? | [LAN conversion](../../src-tauri/src/mobile_sync.rs), [AniList](anilist.md) |

## Resolution order

`load_series_targets` associates owned video keys with TVDB and absolute numbering. It derives a positive offset from absolute minus local numbering or a prequel chain. `SeriesIdentity::load` supplements this with indexed regular episodes for streaming. Title stripping uses known media names so a number in a title need not become an episode.

`resolve_episode_target` checks explicit TVDB matches first. Multiple exact matches are ambiguous. Unmapped season zero fails. Among season-compatible targets it tries local numbering, absolute numbering and a prequel-relative number. A known conflicting season must survive every fallback.

`SeriesIdentity::key` handles bonuses, tries the integer resolver, then has additional fallback logic including special, recap and dotted-number cases. `accepts` permits an unknown key for manual selection. A resolver error can still reach fallback code. See open risks 2 and 3 before extending the fallback.

## Regression design

Use both a partial and a complete local season. Supply real metadata, titles containing numbers, an offset and a conflicting season. Check the chosen key and absence of links or writes on rejection. Cover direct download and a ZIP with one file as well as a multi-file preview. A ranking assertion alone cannot prove the eventual destination.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
