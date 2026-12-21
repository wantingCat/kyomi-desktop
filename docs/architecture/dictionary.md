# Desktop dictionaries and study data

[Dictionary engine](../../src-tauri/src/dictionary.rs) owns Yomitan ZIP import, deinflection, lookup, reading segmentation and pitch/kanji results. Follow [quick dictionary](../../src-tauri/src/quick_dict.rs) and [player RPC](../../src-tauri/src/player_bridge.rs) separately when one surface works but the other does not.

| Representation | Owner and use |
|---|---|
| `dictionary.db` | Local lookup tables opened through `open_dict_db`. Check import transaction and indexed content here |
| `player_dicts/` | Shared ZIPs persisted using safe filenames. `list_shared_dict_zips` supplies the Mobile transfer queue |
| `kyomi.db` | Personal words, contexts, study state, immersion activity and Anki mining records |

## Trace a lookup

Start with the text and character offset at the caller. Check lookup span, Japanese transforms and reading before inspecting glossary rendering. For the bundled player follow `session_init` and `word_lookup` into the bridge. A status change updates tracked forms and can affect review behavior. Check [study commands](../../src-tauri/src/commands/study.rs), [review scheduling](../../src/lib/srs.ts) and [Anki integration](../../src-tauri/src/anki.rs) if a lookup persists incorrectly.

A working lookup does not prove a shareable archive exists. For missing Mobile dictionaries inspect the ZIP list and HTTP outcome. A dictionary import is separate from vocabulary synchronization. The latter maps expressions, readings and contexts through [the contract](../contracts/desktop-mobile-protocol.md).

Test an inflected word, supplementary characters around the cursor, duplicate expressions with different readings, failed ZIP import, restart and a player session that receives a status change. Verify user history independently of dictionary installation.

[Architecture map](../../ARCHITECTURE.md) · [Test guide](../development/testing.md) · [Open risks](../stabilization.md)
