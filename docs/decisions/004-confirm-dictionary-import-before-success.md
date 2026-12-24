# 004 — Distinguish dictionary upload from import confirmation

**Status** — Implemented in Desktop `d78e9ec` (closes [risk 8](../stabilization.md)).

## Context

An archive can be fully transmitted before the server validates its index, imports banks or publishes a revision. Stopping the client cannot reliably roll back work already accepted by the phone.

## Decision

Account separately for streamed bytes, queued files and acknowledged requests. After cancellation with a completed request body Desktop can wait up to 60 seconds for the current response (and bounds normal confirmation waits to 300 seconds) and stops subsequent files. Mobile returns a JSON receipt (`ok: true`, non-empty `dictionary`, non-negative integer `terms`) after import, and Desktop validates those fields before reporting completion so unrelated HTTP 2xx payloads are rejected.

## Alternatives and consequences

Counting bytes as success hides rejected imports. Immediately treating cancellation as a rollback can mislead a user whose dictionary is already installed. Waiting introduces latency. A missing response leaves uncertainty even when the UI reports failure. Inspect the installed revision before retrying.

## Verification

Cover cancellation mid-body, cancellation after sending, rejected ZIP, late success, timeout and mixed batches. Include a valid import body and an unrelated success body to establish the intended receipt policy. See [dictionaries](../architecture/dictionary.md) and [the protocol](../contracts/desktop-mobile-protocol.md).
