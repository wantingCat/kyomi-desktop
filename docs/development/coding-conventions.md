# Desktop change checklist

## Trace boundaries first

- Keep UI presentation in Svelte components and state coordination in the existing stores. Follow an API wrapper through its command name, argument casing, Rust types and handler registration. Check optional fields against older clients.
- Keep reusable decisions near their existing Rust service. Use explicit error propagation at command and storage boundaries. Preserve per-step failures when an operation can partially succeed. Redact credentials from messages.
- Extract owned data before awaiting or dispatching blocking work. Never hold a DB mutex while waiting for a callback that may need it. Verify cancellation immediately before the next irreversible action.
- For file changes, check the requested series and episode against the actual destination. Test failure between staging, publication and database updates. Leave unaffected files and history untouched.

## Review the diff

Use existing local formatting. Avoid formatting unrelated modules. Check `git diff --check`, staged paths, generated output and [targeted tests](testing.md). Verify ignored tests separately where relevant. Keep independent fixes and their regression cases reviewable. For a protocol change compare both contract copies, both fixture files and the actual handlers. Update the relevant subsystem page and register with evidence.

[Architecture map](../../ARCHITECTURE.md) · [Open risks](../stabilization.md)
