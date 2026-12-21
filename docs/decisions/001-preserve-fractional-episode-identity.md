# 001 — Preserve fractional episode identity

**Status** — Current policy with parser gaps. See [risks 1, 2 and 7](../stabilization.md).

## Context

Episode 12 and recap 12.5 can coexist. A filename can also contain a frame rate, version, release year or resolution. AniList list progress accepts whole episodes while local playback can exist for both files.

## Decision

Preserve the decimal identity in local matching and LAN progress. Determine list eligibility separately. Desktop stores episode keys as strings. Mobile can use a fractional numeric result. Exchange numeric progress using the [episode contract](../contracts/episode-identity.md).

## Alternatives and consequences

Truncating 12.5 collides with 12. Ignoring every recap loses resumable local playback. Keeping the fraction requires consumers to distinguish number, special and unknown, and to test parsing beyond a single naming form. A database repair must not move existing watched history on filename evidence alone.

## Verification

Compare 12, 12.5 and 12.25 across matching and sync. Inspect actual file selection and preserve adjacent progress. Verify no whole-episode mutation for a completed recap. See [local matching](../architecture/episode-identification.md) and [AniList](../architecture/anilist.md).
