# Kyomi stabilization handoff

**Review baseline** — Desktop `0693354` and Mobile `00d915a`. This is a shared snapshot of the review of six Desktop and four Mobile commits. Documentation commits do not close any issue. Check subsequent history and the current working tree before acting.

Start with [the architecture map](../ARCHITECTURE.md), [identity rules](contracts/episode-identity.md) and [transfer contract](contracts/desktop-mobile-protocol.md). Use the source paths in the indicated repository. Keep both copies of this register in sync when recording shared outcomes.

## Open work

All eight entries are **open** at this baseline. The order below groups related work. Reproduce in the native implementation before changing behavior. Parser evidence came from replaying the expressions during review. Other findings were traced through source and tests. No physical-device reproduction is implied.

### Batch A — Episode identity and data integrity

**1 · High · Mobile — Version suffix can select the wrong OVA.** Parser replay and cleanup trace. `Show OVA 01v2.ja.srt` produces bonus number 1 and standalone fallback 2. Follow `EpisodeMatcher.progressNumber`, `extractEpisodeNumber`, `compatibleEpisodes` and `LibraryRepository.prepareCleanSubtitleReplacement`. Test an upload beside OVA 01 and 02. Verify selection for 01, no reset of 02's external pin or offset and no unintended AniList update.

**2 · High · Desktop — Fractional Jimaku name can rank as episode 5.** **Closed on Desktop** (this commit; Mobile copy of this register deferred to the Mobile pass). Failing scenario: `Show EP12.5.srt`, `Show 1x13.5.srt`, `Show #12.5.srt`, `Show EP12.25.srt`, `Show 第12.5話.srt`, recap archives (`Show S01E12.5.zip`), and conflicting-season recaps (`Show S02E12.5.srt`, `Show 2x13.5.srt`) — previously `extract_sub_episode` declined fractions (or rounded kanji), `SeriesIdentity::key` fell through to `DOTTED` reading `.5` as episode `5` (`Show EP12.5.srt` scored `115` for episode `5`), and integer `detected_episode` gave recap ZIPs a `+40` season-pack boost. Expected result: prefixed and bare fractional names resolve to `12.5`/`13.5`/`12.25` without episode `5`/`25` boosts, links, or overwrites; conflicting seasons are rejected; and search ranking, prefetch, direct download, and single-file ZIP extraction select the right recap while preserving neighboring episode `5` and `25` files/links. Regression tests: `subtitles::jimaku::identity::fractional_identity_forms_and_season_guards` and `subtitles::jimaku::fractional_jimaku_names_never_rank_or_install_as_episode_five_or_wrong_season`. Suites: Desktop `cargo test --lib` on Windows host using cached Jimaku payloads and temporary libraries (live Jimaku HTTP download path not exercised).

**3 · High · Desktop — A rejected season can re-enter through the offset fallback.** **Closed on Desktop** (this commit; Mobile copy of this register deferred to the Mobile pass). Failing scenario: local episode `1` with TVDB `S02E01`, `absolute_number = 13`, and `offset = 12` receiving `Show.S01E13.srt` (or `Show.S03E13.srt`, `Show.S01E02.srt`, `Show.S01E13.zip`, multi-cour `S01E13` on TVDB S2 episode `13`, or contradictory `pack/` rows during heal) — previously `SeriesIdentity::key` fell through after `resolve_episode_target` rejected `S01E13` and subtracted `offset = 12` to return `Some("1")`, and `heal_linked_subtitles_for_episode` checked `det_ep == num + prequel_offset` without rejecting conflicting seasons. Expected result: contradictory explicit seasons return `SxxEyy` keys and cannot rank, prefetch, write, or survive heal onto episode `1`, while valid absolute numbering without a season (`Show - 13.srt`), explicit matching season (`Show.S02E01.srt`, `Show.S02E13.srt`), and a unique TVDB season-zero mapping (`SpecialShow.S00E01.srt`) continue to work and unmapped or duplicate season-zero mappings are rejected. Regression tests: `subtitles::jimaku::identity::rejected_season_does_not_fall_back_through_offset_or_multi_season_targets` and `subtitles::jimaku::rejected_season_never_reenters_through_offset_fallback_across_search_download_zip_and_heal`. Suites: Desktop `cargo test --lib` on Windows host using cached Jimaku payloads and temporary libraries (live Jimaku HTTP path not exercised).

**7 · Lower · Mobile — Decimal frame rates leave false fractions.** Parser replay. `Show.S01E01.23.976fps.mkv` can become 1.23 and `Show.S01E01.29.97fps.mkv` can become 1.29. Check release-tag cleanup before number extraction. Expect episode 1, preserve an actual 1.5 recap and verify the eligible integer can still scrobble.

### Batch B — Network state and recovery

**4 · Medium · Desktop — Bonjour devices can appear late.** Source trace. In `mobile_sync/discovery.rs` observe picker callbacks with only a verified Bonjour result and a delayed fallback. Verify visibility before fallback completes, stable order, no duplicates and eventual discovery of a silent second device. Measure cold behavior on hardware separately.

**5 · Medium · Desktop — Late status can change the saved destination.** Source trace. Delay `check_mobile_status` for A, use B, then resolve A. The modal protects its selection but `remember_mobile_device` writes `pref.mobile_last_url`. Assert the active selection, persisted value and next session all retain B. A mocked UI response alone cannot test persistence.

**6 · Medium · Mobile — Marker can outlive an uninstalled replacement.** Crash-window hypothesis. Interrupt `_handleRawFileUpload` after marker creation and before rename. Restart and resend the original unchanged source with skip enabled. Check that valid timing and pin survive. Also test failed cleanup after successful rename, where retry must complete the reset. Check whether an empty marker directory prevents final folder removal. Preserve unrelated files.

### Batch C — Confirmation tests

**8 · Coverage · Desktop — Dictionary stub returns a status payload.** The mock in `mobile_sync/integration.rs` replies with device status for a successful import. Desktop accepts any successful HTTP status. Mobile normally returns import fields. Specify whether compatibility requires accepting older success bodies before tightening validation. Exercise a real receipt, unrelated 2xx body, rejected import, timeout and late completion. No production rejection of a valid Mobile receipt was observed in the review.

## What the prior commits established

| Platform and commit | Change to retain | Guard against |
|---|---|---|
| Desktop `f06d1a1` | Shared Jimaku identity and exact TVDB season-zero mapping | Conflicting seasons, ambiguous ownership and fractional names |
| Desktop `a35f3d7` | Full picker fallback, longer cold status window and passive candidate cache | Late Bonjour visibility, stale status writes |
| Desktop `02649b7` | Visible selection survives a previous device refresh | Backend preference diverging from UI |
| Desktop `39b3245` | Wait for a response when cancelling a fully sent dictionary | Equating bytes with import success |
| Desktop `76b4923` | Partial sync counts, failed steps and AniList warnings coexist | Losing one outcome when multiple steps fail |
| Desktop `0693354` | Fixture comparison before loopback | Mistaking file equality for parser equivalence |
| Mobile `b4ee3ac` | Fractional standalone bonuses, release years and integer FPS cases | Versions and decimal FPS |
| Mobile `4389474` | Pending cleanup retried across restarts after DB failure | Marker before rename |
| Mobile `761029f` | Cold status exercised by the Desktop peer | A preflight warming the library |
| Mobile `00d915a` | Fractional OVA sync and isolated test accounts | Accidental whole episode publication or leaked account state |

## Evidence and closure

The prior review ran an existing Desktop Rust library test binary with the `subtitles::` and `mobile_sync::` filters. Of the 70 selected tests, 69 passed and the Flutter-driven `resend_with_active_retime` peer was ignored. The binary's full inventory at this baseline was 179 tests (178 active, one ignored). Listing tests establishes the count only. The review did not run the full suite, rebuild the binary or verify physical Wi-Fi. Run [the current test plan](development/testing.md) against the actual working tree.

For each change record the failing scenario, expected result, regression test name, fix commit, suites run and remaining device checks. Keep a risk open when only the happy path passes. If a hypothesis is disproved, record the exact fixture and the guard preventing it. Avoid real accounts, private libraries and production releases during reproduction.
