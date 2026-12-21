# Architecture decisions

These retrospective records describe behavior supported by the reviewed code and tests. They summarize tradeoffs rather than attributing historical intent to individual contributors. Each record distinguishes the intended invariant from known implementation gaps in [stabilization](../stabilization.md).

| Record | Read before changing |
|---|---|
| [001 — Fractional identity](001-preserve-fractional-episode-identity.md) | Filename parsing, progress keys or scrobbling |
| [002 — Season zero](002-require-explicit-season-zero-mapping.md) | TVDB targeting, Jimaku preview or manual special selection |
| [003 — Subtitle resend](003-preserve-identical-subtitle-offsets.md) | Duplicate detection, cleanup, offsets or retiming |
| [004 — Dictionary confirmation](004-confirm-dictionary-import-before-success.md) | Upload progress, cancellation, receipts or dictionary revisions |

For a new durable tradeoff, add the next numbered record with status, context, decision, alternatives, consequences and verification. Link the affected contract and source or test entry points. Mark superseded decisions with a link to their replacements. Keep records relevant to both apps synchronized.

[Architecture](../../ARCHITECTURE.md) · [Tests](../development/testing.md)
