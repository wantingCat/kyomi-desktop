# Episode identity across Kyomi

Shared specification for Desktop and Mobile. Keep this file identical in both repositories. See [local matching](../architecture/episode-identification.md) for implementation details and [open exceptions](../stabilization.md) before assuming a rule holds everywhere.

## What a number means

1. Resolve the **series** first. A known AniList ID distinguishes different entries with identical display names. Only attempt a name fallback where known IDs do not conflict.
2. Interpret the **file** in context. Season, episode, special marker, standalone media format and release metadata are separate inputs. A filename alone may be ambiguous. Keep an ambiguous file out of automatic replacement.
3. Determine the **operation**. A valid subtitle target can lack a numeric sync identity. A valid numeric sync identity can still be ineligible for AniList. Local storage keys are application-specific.
4. Match subtitle language and variant separately. Never use a timing adjustment or an existing pin as proof of episode identity.

| Stem and context | Numeric progress expectation | Why |
|---|---|---|
| `Show S01E01.24fps` in TV | 1 | Frame rate is metadata |
| `Show S01E12.25` in TV | 12.25 | Preserve a recap locally and on the wire. Never round into a scrobble |
| `Show S00E01` in TV without a mapping | absent | A bonus cannot implicitly advance TV episode 1 |
| `Show OVA 01` in TV | absent | Separate bonus identity |
| `Show OVA 12.5` in OVA | 12.5 | Standalone entry owns its numbers |
| `Show.OVA.2024.1080p` in OVA | no parsed number | A release year and resolution provide no episode evidence |
| `[SP] Show - 01` in TV | 1 | Leading release group can resemble a special marker |

Desktop uses string `ep_key` values including special keys such as `S1`. An exact, unique TVDB season-zero mapping can legitimately identify an owned episode. Do not generalize it to an unmapped special. Mobile derives progress from format and filename. Its single-episode and movie defaults are context-specific. Do not manufacture an equivalent TVDB mapping on Mobile.

For wire progress use a JSON number, e.g. `12.5`. Match within the intended series. Mobile compares numeric candidates within 0.001. Desktop stores canonical numeric keys on progress pull. AniList updates require an eligible whole episode. Never equate a missing number with zero.

## How to change the rules

The shared fixture rows are `[stem, format, numericResultOrNull]` in Desktop `src-tauri/tests/fixtures/episode_identity.json` and Mobile `test/fixtures/episode_identity.json`. Edit both together. Rust `shared_episode_identities` compares numeric conversion of the Jimaku key, Dart `episode_identity_test.dart` checks progress. A null result alone cannot distinguish a correct special key from an unrecognized file.

For each new case test the exact local key, search ranking and direct/ZIP destination on Desktop, then progress, selected subtitle and cleanup target on Mobile. Include a neighboring episode whose subtitle, offset and pin must survive. For fractional cases check round-trip precision and absence of a regular AniList mutation. Run [the cross-app harness](../development/testing.md). Its fixture comparison checks text equality after removing carriage returns. It cannot prove agreement of every consumer.
