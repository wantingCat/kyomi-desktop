# Desktop build and publication

Use [package scripts](../../package.json), [Tauri configuration](../../src-tauri/tauri.conf.json) and [Windows CI](../../.github/workflows/ci.yml) as executable references. The reviewed CI uses Node 22, npm, stable Rust, Windows tooling and MSYS2 UCRT64. See [README](../../README.md) for host prerequisites.

## Local development

1. Run `npm ci` for a clean dependency install. This replaces the existing dependency tree. Use `npm run dev` for frontend work or `npm run tauri dev` for the native application. The Tauri configuration starts Vite.
2. For the bundled player review [setup](../../scripts/setup-msys2.ps1) and [build](../../scripts/build-player.ps1) first. The build defaults to `C:\msys64` and stages the executable, libraries, Qt modules and dictionary resources under `src-tauri/bin/kyomi-player/`. A frontend rebuild cannot update those files.
3. Run [checks](testing.md). For a local Windows installer with player resources staged use `npx tauri build --bundles nsis`. Tauri runs the frontend build. Check `src-tauri/target/release/bundle/nsis/` with the default target path.

## Publication boundaries

- Pull requests and pushes to `main` trigger [Windows CI](../../.github/workflows/ci.yml). It runs the frontend checks and `cargo test --lib`, stages Kyomi Player and builds an NSIS installer without publishing a release.
- The [release workflow](../../.github/workflows/release.yml) runs on `v*` tag pushes or manual dispatch. It runs `npm run check` and `npm test` but omits `cargo test --lib`. Verify the Rust suite for the intended commit before release. It checks signing configuration, builds with the [release override](../../src-tauri/tauri.release.conf.json) and publishes release assets.
- Manual dispatch defaults the `tag` input to `v1.0.0`. Check the selected Git ref and intended tag before running. The workflow gives a selected tag ref precedence over the input.
- For an authorized release check version agreement, generated installer, signatures, updater metadata and user-facing notes against [agent rules](../../AGENTS.md). Do not include signing material in tickets or logs. A change to Mobile can have different publication consequences.

[Architecture map](../../ARCHITECTURE.md) · [Open risks](../stabilization.md)
