# 002 — Require explicit season-zero mapping for automatic regular targeting

**Status** — Current Desktop resolver policy. Related [risk 3](../stabilization.md) concerns a different season conflict after resolution.

## Context

A TV series can have a regular episode 1 and a special numbered S00E01. A standalone entry may legitimately map to TVDB season zero. Numeric equality cannot distinguish these cases.

## Decision

Desktop `resolve_episode_target` considers a unique exact TVDB match first. Reject an unmapped season-zero target for automatic regular assignment. Preserve deliberate special selection as a separate operation. Mobile uses its local media format and filename rules, so it cannot infer an exact Desktop mapping from the numeric part alone.

## Alternatives and consequences

Allowing an ordinary numeric fallback risks replacing another episode. Rejecting every season-zero reference prevents valid mapped entries. Explicit mapping requires metadata and sometimes a manual selection.

## Verification

Test no mapping, one match, two matches, an explicitly selected special and a conflicting season with a prequel offset. Verify that a rejected direct download or archive changes neither files nor links. See [episode identity](../contracts/episode-identity.md).
