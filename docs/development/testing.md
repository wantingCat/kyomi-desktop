# Desktop verification

Run from the repository root after [setup](build-and-release.md). Start with a failing case for the behavior being changed. Confirm a filter actually selects tests.

```powershell
npm run check
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

| Change | Focused check | Additional evidence |
|---|---|---|
| UI transfer selection and counts | `npm test -- src/lib/__tests__/mobileScreens.test.ts src/lib/__tests__/mobileTransfer.test.ts` | Check backend persistence after delayed replies. UI mocks do not execute Rust |
| Jimaku and local subtitles | `cargo test --manifest-path src-tauri/Cargo.toml --lib subtitles::` | Include search, extraction, rejection without writes and neighboring episode |
| LAN client | `cargo test --manifest-path src-tauri/Cargo.toml --lib mobile_sync::` | Exercise timeout, non-success response, late receipt and partial state |
| Database and list sync | Full library suite with old DB fixtures | Inspect reopened data, backup round trip and pending mutation on failure |
| Bundled player | Rebuild the native executable and launch it | Check playback, live lookup and resume. Cargo does not compile or test the C++/Qt player |

[build-player.ps1](../../scripts/build-player.ps1) smoke-tests the staged player with `--version` and `--warmup`. Neither invocation plays media. Verify playback, subtitles and player communication separately with a disposable video.

[Vitest files](../../src/lib/__tests__) and [Rust integration scenarios](../../src-tauri/src/mobile_sync/integration.rs) cover different layers. Compare [shared fixtures](../../src-tauri/tests/fixtures) with Mobile. The script below compares episode identity only. Run the local subtitle regression suites for timing and cue changes.

## Real uploader and server

From the Desktop root on Windows, with Rust, PowerShell, Flutter and both projects' dependencies available, run:

```powershell
.\scripts\test-mobile-transfer.ps1 -MobileRoot ..\ani-jimaku
```

Adjust the path to the Mobile checkout. The script compares the two episode fixture files, obtains the Rust library test executable from Cargo JSON and runs Flutter with `--no-pub` and a name filter. Flutter registers the special resend scenario when `KYOMI_DESKTOP_TEST_BIN` is set. It provides `KYOMI_TEST_PORT` for the ignored Rust peer `resend_with_active_retime` and sets `KYOMI_TEST_EDIT` for the changed-source pass.

Confirm the named test actually ran. It checks the initial status and resend with an active retime, then replacement after the source bytes change. This uses temporary files, a real HTTP exchange and a test event recorder. It does not render either UI, discover physical devices or exercise live AniList credentials.

## Physical checks for a transfer change

Use disposable media on a trusted LAN. Record OS, app commits, connection method and observed results without private addresses. Try a cold first request, two phones, a busy default port, manual connection and resume. Confirm destination after switching phones mid-refresh. Test unchanged and edited subtitles with a pinned track, interrupt an import and inspect the resulting phone state after restart.

[Architecture map](../../ARCHITECTURE.md) · [Open risks](../stabilization.md)
