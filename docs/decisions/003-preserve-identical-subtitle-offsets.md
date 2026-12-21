# 003 — Preserve user timing on identical subtitle resend

**Status** — Implemented for the skip-identical path with [an interruption gap](../stabilization.md).

## Context

The phone may use a derived retimed file or a manually selected track. Its status response may therefore describe a different file from the uploaded source. Equal length does not prove equal text or timing.

## Decision

Desktop sends paired subtitle bytes even when it skips the video. With `skipIdentical=true` Mobile compares the stored destination to the staged source. An unchanged upload without pending cleanup preserves the user's work. A replacement can invalidate derived files and settings. Record outstanding cleanup so an identical retry can finish it.

## Alternatives and consequences

Skipping by size misses same-length edits. Resetting on every upload discards local changes. Byte comparison adds transfer and read cost. A marker helps when the DB operation fails after rename, but a marker created before rename is not proof of installation.

## Verification

Use [the resend harness](../development/testing.md), then inject failures before and after installation. Check all subtitle languages, neighboring video rows and the marker after restart. See [subtitles](../architecture/subtitles.md).
