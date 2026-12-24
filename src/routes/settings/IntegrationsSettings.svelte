<script lang="ts">
  import { onMount } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import {
    api,
    events,
    type AnilistAccount,
    type AnilistImmersionListsResponse,
    type AnilistSyncReport,
    type MobileStatus,
  } from "$lib/api";
  import { syncFeedback } from "$lib/mobileTransfer";
  import { app } from "$lib/app.svelte";
  import { formatBytes, relativeTime } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import KyomiLogo from "$lib/components/KyomiLogo.svelte";
  import { JA } from "$lib/ja";

  let anilist = $state<AnilistAccount | null>(app.anilist);
  let anilistConnecting = $state(false);
  let anilistSyncing = $state(false);
  let anilistSyncReport = $state<AnilistSyncReport | null>(null);
  let immersionListsData = $state<AnilistImmersionListsResponse | null>(null);
  let immersionListsLoading = $state(false);
  let anilistPoll: ReturnType<typeof setInterval> | null = null;

  // Kyomi Mobile LAN Sync (iOS & Android)
  let mobileHint = $state("");
  let mobileHintEdited = $state(false);
  let mobileHintVersion = 0;
  let mobileStatus = $state<MobileStatus | null>(null);
  let mobileChecking = $state(false);
  let mobileSyncingState = $state(false);
  const mobileTransfer = $derived(app.mobileTransfer);
  const mobileSendingDicts = $derived(mobileTransfer.active && mobileTransfer.kind === "dictionaries");

  function normalizeMobileHost(raw: string): string {
    const trimmed = raw.trim().replace(/\/+$/, "");
    if (!trimmed) return "";
    const withScheme = /^https?:\/\//i.test(trimmed)
      ? trimmed
      : trimmed.includes(":")
        ? `http://${trimmed}`
        : `http://${trimmed}:8080`;
    return withScheme.toLowerCase();
  }

  // Fanart.tv
  let fanartKeyInput = $state(app.fanartApiKey);
  let fanartSaved = $state(false);

  $effect(() => {
    fanartKeyInput = app.fanartApiKey;
  });

  function stopAnilistPoll() {
    if (anilistPoll) {
      clearInterval(anilistPoll);
      anilistPoll = null;
    }
  }

  onMount(() => {
    let disposed = false;
    let unsubAnilist: (() => void) | undefined;

    void loadAnilist();
    api
      .getPrefs()
      .then((p) => {
        if (!disposed && !mobileHintEdited && !mobileChecking && !mobileHint.trim() && !mobileStatus) {
          mobileHint = p.mobile_last_url || p.ipad_last_url || "";
        }
      })
      .catch(() => {});

    events
      .onAnilistChanged(async (acct) => {
        if (disposed) return;
        stopAnilistPoll();
        anilist = acct;
        anilistConnecting = false;
        if (acct.connected) void loadImmersionLists();
        await app.refresh();
      })
      .then((u) => {
        if (disposed) u();
        else unsubAnilist = u;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      stopAnilistPoll();
      unsubAnilist?.();
    };
  });

  async function loadAnilist() {
    try {
      const acct = await api.getAnilistAccount();
      anilist = acct;
      app.anilist = acct;
      if (acct.connected) void loadImmersionLists();
    } catch {
      anilist = null;
    }
  }

  async function loadImmersionLists() {
    immersionListsLoading = true;
    try {
      immersionListsData = await api.getAnilistImmersionLists();
    } catch {
      // ignore
    } finally {
      immersionListsLoading = false;
    }
  }

  async function selectImmersionList(listName: string) {
    immersionListsLoading = true;
    try {
      immersionListsData = await api.setAnilistImmersionList(listName || null);
      if (listName) {
        app.toast(
          `Synced "${listName}" (${immersionListsData.syncedShowCount} shows · ${immersionListsData.syncedHours}h) for Japanese Immersion!`,
          "info",
          5000,
        );
      } else {
        app.toast("Cleared AniList Japanese Immersion list.", "info", 4000);
      }
    } catch (e) {
      app.toast(`Couldn't update immersion list: ${e}`, "error", 6000);
    } finally {
      immersionListsLoading = false;
    }
  }

  async function startAnilistOauth() {
    anilistConnecting = true;
    stopAnilistPoll();
    try {
      await api.anilistStartOauth();
      const started = Date.now();
      anilistPoll = setInterval(async () => {
        try {
          const acct = await api.getAnilistAccount();
          if (acct.connected) {
            stopAnilistPoll();
            anilist = acct;
            app.anilist = acct;
            anilistConnecting = false;
            void loadImmersionLists();
            await app.refresh();
          } else if (Date.now() - started > 120_000) {
            stopAnilistPoll();
            anilistConnecting = false;
          }
        } catch {
          stopAnilistPoll();
          anilistConnecting = false;
        }
      }, 1200);
    } catch (e) {
      stopAnilistPoll();
      anilistConnecting = false;
      app.toast(String(e), "error", 8000);
    }
  }

  async function syncAnilistNow() {
    if (anilistSyncing) return;
    anilistSyncing = true;
    anilistSyncReport = null;
    try {
      anilistSyncReport = await api.anilistSyncNow();
      await loadAnilist();
      await app.refresh();
      app.toast("AniList sync complete.", "info", 4000);
    } catch (e) {
      app.toast(String(e), "error", 8000);
    } finally {
      anilistSyncing = false;
    }
  }

  async function toggleAnilistScrobble() {
    if (!anilist) return;
    const next = !anilist.autoScrobble;
    await api.setPref("anilist_auto_scrobble", next ? "1" : "0");
    anilist = { ...anilist, autoScrobble: next };
  }

  async function disconnectAnilist() {
    try {
      await api.anilistDisconnect();
      anilist = await api.getAnilistAccount();
      app.anilist = anilist;
      anilistSyncReport = null;
      app.toast("Disconnected from AniList.", "info", 4000);
    } catch (e) {
      app.toast(String(e), "error", 6000);
    }
  }

  async function discoverMobile() {
    if (mobileChecking) return;
    mobileChecking = true;
    const requestedHint = mobileHint.trim();
    const startVersion = mobileHintVersion;
    const persistExplicit = mobileHintEdited && requestedHint.length > 0;
    try {
      const res = await api.mobileDiscover(requestedHint || null);
      if (mobileHintVersion !== startVersion) return;
      mobileStatus = res;
      if (res) {
        mobileHint = res.baseUrl;
        if (persistExplicit && normalizeMobileHost(res.baseUrl) === normalizeMobileHost(requestedHint)) {
          mobileHintEdited = false;
          void api.setPref("mobile_last_url", res.baseUrl).catch(() => {});
        }
        app.toast(`Found Kyomi Mobile at ${res.baseUrl} (${res.seriesCount} series, ${res.dictionaryCount} dicts)!`, "info", 5000);
      } else {
        app.toast("Couldn't find Kyomi Mobile on your LAN — make sure Wi-Fi Transfer is open in the iOS or Android app.", "warn", 6500);
      }
    } catch (e) {
      app.toast(String(e), "error", 6000);
    } finally {
      mobileChecking = false;
    }
  }

  function formatTransferEta(secs: number | null | undefined): string {
    if (secs === null || secs === undefined || !Number.isFinite(secs)) return "";
    if (secs <= 0) return "Almost done";
    if (secs < 60) return `~${Math.ceil(secs)}s left`;
    const mins = Math.floor(secs / 60);
    const rem = Math.round(secs % 60);
    return rem > 0 ? `~${mins}m ${rem}s left` : `~${mins}m left`;
  }

  async function sendDictsToMobile() {
    const base = mobileStatus?.baseUrl || mobileHint.trim();
    if (!base || mobileTransfer.active || mobileSyncingState) return;
    await app.startMobileDictTransfer(base, mobileStatus?.deviceName || "Kyomi Mobile");
    // A failed batch can still install some dictionaries.
    const status = await api.mobileStatus(base).catch(() => null);
    if (status && normalizeMobileHost(mobileStatus?.baseUrl || mobileHint.trim()) === normalizeMobileHost(base)) {
      mobileStatus = status;
    }
  }

  async function syncMobileProgressAndWords() {
    const base = mobileStatus?.baseUrl || mobileHint.trim();
    if (!base || mobileSyncingState || mobileTransfer.active) return;
    mobileSyncingState = true;
    try {
      const feedback = syncFeedback(await api.mobileSyncState(base));
      app.toast(feedback.message, feedback.level, feedback.duration);
      const status = await api.mobileStatus(base).catch(() => null);
      if (status && normalizeMobileHost(mobileStatus?.baseUrl || mobileHint.trim()) === normalizeMobileHost(base)) {
        mobileStatus = status;
      }
    } catch (e) {
      app.toast(`Mobile sync failed: ${e}`, "error", 6500);
    } finally {
      mobileSyncingState = false;
    }
  }

  async function saveFanartKey() {
    await app.setFanartApiKey(fanartKeyInput);
    fanartSaved = true;
    setTimeout(() => (fanartSaved = false), 2000);
  }

  async function clearFanartKey() {
    fanartKeyInput = "";
    await app.setFanartApiKey("");
    fanartSaved = true;
    setTimeout(() => (fanartSaved = false), 2000);
  }
</script>

<section class="block" id="set-anilist">
  <h2 class="section-title">AniList Two-Way Sync <Ja text={JA.settings.sync} class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head">
      <h3>AniList Account &amp; Offline-Safe Auto-Scrobble</h3>
      <p class="faint">
        Sync Watching, Planning, and Completed lists with Kyomi. Episode progress scrobbles automatically at {app.playback.threshold}% (with an offline SQLite queue so nothing is lost without internet).
      </p>
    </div>

    {#if anilist?.connected}
      <div class="anilist-profile">
        {#if anilist.avatarUrl}
          <img class="anilist-avatar" src={anilist.avatarUrl} alt="" />
        {:else}
          <div class="anilist-avatar fallback"><Icon name="user" size={20} /></div>
        {/if}
        <div class="anilist-user">
          <div class="anilist-user-row">
            <strong>{anilist.userName ?? "AniList User"}</strong>
            <span class="badge badge-ok">Connected</span>
            {#if anilist.queuedCount > 0}
              <span class="badge badge-warn">{anilist.queuedCount} queued offline</span>
            {/if}
          </div>
          <small class="faint">
            {anilist.trackedCount.toLocaleString()} synced entries
            {#if anilist.lastSyncAt}· Last synced {relativeTime(anilist.lastSyncAt)}{/if}
          </small>
        </div>
        <div class="anilist-actions">
          <button class="btn btn-primary btn-sm" onclick={syncAnilistNow} disabled={anilistSyncing} id="anilist-sync-now">
            {#if anilistSyncing}<span class="spinner"></span> Syncing…{:else}<Icon name="refresh" size={14} /> Sync now{/if}
          </button>
          <button class="btn btn-ghost btn-sm btn-danger" onclick={disconnectAnilist} id="anilist-disconnect">
            Disconnect
          </button>
        </div>
      </div>

      {#if anilistSyncReport}
        <div class="ok-note">
          <Icon name="check" size={15} />
          <span>
            Synced {anilistSyncReport.totalRemote.toLocaleString()} AniList entries — pulled {anilistSyncReport.pulledEpisodes} episode updates ({anilistSyncReport.pulledSeries} shows), pushed {anilistSyncReport.pushedSeries} local updates{anilistSyncReport.flushedQueue ? `, flushed ${anilistSyncReport.flushedQueue} queued scrobbles` : ""}.
          </span>
        </div>
      {/if}

      <div class="rows">
        <div class="row" style="flex-wrap: wrap;">
          <div class="row-text">
            <strong>Japanese Immersion List (Custom / Private AniList List)</strong>
            <small>
              Choose an AniList custom list of anime watched in Japanese to include in All-Time Immersion hours.
              {#if immersionListsData?.selectedList}
                <strong style="color: var(--neon-violet); display: block; margin-top: 3px;">
                  ✓ Counting {immersionListsData.syncedShowCount} shows ({immersionListsData.syncedHours} hrs) from "{immersionListsData.selectedList}"
                </strong>
              {/if}
            </small>
          </div>
          <div class="inline-row">
            <select
              class="input select"
              style="min-width: 220px;"
              disabled={immersionListsLoading}
              value={immersionListsData?.selectedList ?? ""}
              onchange={(e) => selectImmersionList(e.currentTarget.value)}
              id="pref-anilist-immersion-list"
            >
              <option value="">— Only track Kyomi playback —</option>
              {#if immersionListsData}
                {#each immersionListsData.lists as lst (lst.name)}
                  <option value={lst.name}>
                    {lst.isCustomList ? "★ " : ""}{lst.name} ({lst.entryCount} shows · ~{lst.estimatedHours}h)
                  </option>
                {/each}
              {/if}
            </select>
            <button type="button" class="btn btn-sm" disabled={immersionListsLoading} onclick={loadImmersionLists} title="Refresh lists">
              <Icon name="refresh" size={14} />
            </button>
          </div>
        </div>

        <div class="row">
          <div class="row-text">
            <strong>Auto-scrobble watched episodes</strong>
            <small>Push episode progress to AniList automatically once an episode passes {app.playback.threshold}%.</small>
          </div>
          <button
            class="switch"
            class:on={anilist.autoScrobble}
            role="switch"
            aria-checked={anilist.autoScrobble}
            aria-label="Auto-scrobble watched episodes"
            onclick={toggleAnilistScrobble}
            id="pref-anilist-scrobble"
          ><span></span></button>
        </div>
      </div>
    {:else}
      <div style="margin-top: 16px;">
        <button class="btn btn-primary" onclick={startAnilistOauth} id="anilist-oauth-btn">
          {#if anilistConnecting}
            <span class="spinner"></span> Waiting for AniList sign-in…
          {:else}
            <Icon name="user" size={15} /> Sign in with AniList
          {/if}
        </button>
      </div>
    {/if}
  </div>
</section>

<section class="block" id="set-mobile">
  <h2 class="section-title">Kyomi Mobile Wi-Fi Sync <Ja text="モバイル転送" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head">
      <h3>iOS &amp; Android LAN Discovery, Dictionary Transfer &amp; Two-Way Sync</h3>
      <p class="faint">
        Open the <strong>Wi-Fi Transfer</strong> screen in Kyomi Mobile on your iPad, iPhone, or Android device. Kyomi Desktop auto-discovers your device over Wi-Fi and syncs <code>.mkv</code> episodes, retimed <code>.ja</code> sidecars, Yomitan <code>.zip</code> dictionaries, watch progress, and saved vocabulary.
      </p>
    </div>

    <div class="field">
      <label for="mobile-url-hint">Mobile LAN Address (auto-discovered or manual IP, e.g. <code>192.168.1.42:8080</code>)</label>
      <div class="inline-row">
        <input
          id="mobile-url-hint"
          class="input"
          bind:value={mobileHint}
          disabled={mobileChecking || mobileTransfer.active || mobileSyncingState}
          oninput={() => {
            mobileHintEdited = true;
            mobileHintVersion += 1;
            if (mobileStatus && normalizeMobileHost(mobileHint) !== normalizeMobileHost(mobileStatus.baseUrl)) {
              mobileStatus = null;
            }
          }}
          placeholder="Auto-discover on LAN (:8080) or enter IP…"
        />
        <button class="btn btn-primary btn-sm" onclick={discoverMobile} disabled={mobileChecking || mobileTransfer.active || mobileSyncingState} id="btn-mobile-discover">
          {#if mobileChecking}<span class="spinner"></span> Scanning…{:else}<Icon name="smartphone" size={14} /> Find Device{/if}
        </button>
        <button
          class="btn btn-sm"
          onclick={sendDictsToMobile}
          disabled={mobileTransfer.active || mobileSyncingState || (!mobileStatus?.reachable && !mobileHint.trim())}
          id="btn-mobile-send-dicts"
        >
          {#if mobileSendingDicts}<span class="spinner"></span> Sending…{:else}<Icon name="upload" size={14} /> Send Yomitan Dicts{/if}
        </button>
        {#if mobileStatus?.reachable && mobileStatus.protocolVersion >= 2}
          <button
            class="btn btn-sm"
            onclick={syncMobileProgressAndWords}
            disabled={mobileSyncingState || mobileTransfer.active}
            id="btn-mobile-sync-state"
          >
            {#if mobileSyncingState}<span class="spinner"></span> Syncing…{:else}<Icon name="refresh" size={14} /> Sync Progress &amp; Words{/if}
          </button>
        {/if}
      </div>
    </div>

    {#if mobileStatus?.reachable}
      <div class="ok-note">
        <Icon name="check" size={15} />
        <span>
          Connected to {mobileStatus.deviceName || "Kyomi Mobile"}{mobileStatus.platform ? ` (${mobileStatus.platform.toUpperCase()})` : ""} at <code>{mobileStatus.baseUrl}</code> · {mobileStatus.seriesCount} series ({mobileStatus.totalFormatted}) · {mobileStatus.dictionaryCount} {mobileStatus.dictionaryCount === 1 ? "dictionary" : "dictionaries"} installed
        </span>
      </div>
    {/if}

    {#if mobileTransfer.active && mobileTransfer.progress}
      {@const mp = mobileTransfer.progress}
      {@const indet = mp.stage === "preparing" || mp.stage === "syncing"}
      {@const pct = Math.min(100, Math.max(0, mp.batchPct || mp.pct || 0))}
      {@const eta = formatTransferEta(mp.etaSecs)}
      <div class="mobile-prog-card" role="status" aria-live="polite">
        <div class="mp-head">
          <div class="mp-left">
            <KyomiLogo size={22} mode="loading" />
            <div class="mp-titles">
              <strong>
                {#if mobileTransfer.cancelling}
                  Cancelling transfer…
                {:else if indet}
                  {mp.message || "Preparing transfer…"}
                {:else}
                  Sending {mobileTransfer.seriesTitle} ({mp.fileIndex}/{mp.totalFiles})
                {/if}
              </strong>
              <small class="faint">
                {mp.fileName || mobileTransfer.deviceLabel}
                {#if !indet && mp.batchTotalBytes > 0}
                  · {formatBytes(mp.batchBytesSent)} / {formatBytes(mp.batchTotalBytes)}
                {/if}
              </small>
            </div>
          </div>
          <div class="mp-right">
            {#if !indet}
              <strong>{Math.round(pct)}%</strong>
              <small class="faint">
                {#if mp.mbps > 0.05}{mp.mbps.toFixed(1)} MB/s{/if}
                {#if eta} · {eta}{/if}
              </small>
            {/if}
            <button
              type="button"
              class="btn btn-sm btn-ghost"
              onclick={() => app.cancelMobileTransfer()}
              disabled={mobileTransfer.cancelling}
            >
              Cancel
            </button>
          </div>
        </div>
        <div class="mp-track" class:indet>
          <span class="mp-fill" style:width={indet ? "35%" : `${Math.max(2, pct)}%`}></span>
        </div>
      </div>
    {/if}
  </div>
</section>

<section class="block" id="set-discord">
  <h2 class="section-title">Discord Rich Presence &amp; Artwork <Ja text="連携" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="rows" style="margin-top: 0;">
      <div class="row">
        <div class="row-text">
          <strong>Show watching activity on Discord</strong>
          <small>Displays your current anime, episode progress, and cover art on your Discord profile.</small>
        </div>
        <button
          class="switch"
          class:on={app.discord.enabled}
          role="switch"
          aria-checked={app.discord.enabled}
          aria-label="Show activity on Discord"
          onclick={() => app.setDiscord("enabled", !app.discord.enabled)}
          id="pref-discord-rpc"
        ><span></span></button>
      </div>

      {#if app.discord.enabled}
        <div class="row">
          <div class="row-text">
            <strong>Spoiler protection</strong>
            <small>Hide episode titles on Discord, showing only the episode number.</small>
          </div>
          <button
            class="switch"
            class:on={app.discord.spoilers}
            role="switch"
            aria-checked={app.discord.spoilers}
            aria-label="Spoiler protection"
            onclick={() => app.setDiscord("spoilers", !app.discord.spoilers)}
            id="pref-discord-spoilers"
          ><span></span></button>
        </div>

        <div class="row">
          <div class="row-text">
            <strong>Profile action buttons</strong>
            <small>Include "View on AniList" button on your Discord activity card.</small>
          </div>
          <button
            class="switch"
            class:on={app.discord.buttons}
            role="switch"
            aria-checked={app.discord.buttons}
            aria-label="Interactive profile buttons"
            onclick={() => app.setDiscord("buttons", !app.discord.buttons)}
            id="pref-discord-buttons"
          ><span></span></button>
        </div>
      {/if}
    </div>

    <div class="field" id="set-fanart" style="padding-top: 14px; border-top: 1px solid var(--line);">
      <label for="pref-fanart-key">Fanart.tv Personal API Key (optional, for ClearLogos &amp; 1080p backdrops)</label>
      <div class="inline-row" style="max-width: 540px;">
        <input
          id="pref-fanart-key"
          type="password"
          class="input"
          placeholder="Enter Fanart.tv project API key…"
          bind:value={fanartKeyInput}
          onblur={saveFanartKey}
        />
        <button class="btn btn-sm" onclick={saveFanartKey}>{fanartSaved ? "Saved" : "Save"}</button>
        {#if app.fanartApiKey}
          <button class="btn btn-ghost btn-sm" onclick={clearFanartKey}>Clear</button>
        {/if}
      </div>
      <small class="faint">
        Without a key, Kyomi uses bundled <code>ani.zip</code> mappings. Get a free personal key at
        <a
          href="https://fanart.tv/get-an-api-key/"
          target="_blank"
          rel="noreferrer"
          onclick={(e) => { e.preventDefault(); openUrl("https://fanart.tv/get-an-api-key/"); }}
        >fanart.tv</a>.
      </small>
    </div>
  </div>
</section>

<style>
  .block { margin-bottom: 34px; }
  .settings-card {
    padding: 20px;
    background: var(--surface);
    border-radius: var(--r-md);
    box-shadow: var(--shadow-sm);
  }
  .opt-head h3 { font-size: 16.5px; margin: 0; }
  .opt-head p { margin: 4px 0 0; font-size: 13px; line-height: 1.5; }
  .anilist-profile {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px;
    margin-top: 14px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    flex-wrap: wrap;
  }
  .anilist-avatar {
    width: 44px;
    height: 44px;
    border-radius: 50%;
    object-fit: cover;
    background: var(--surface-3);
    flex: none;
  }
  .anilist-avatar.fallback { display: grid; place-items: center; color: var(--text-2); }
  .anilist-user { flex: 1; min-width: 180px; display: flex; flex-direction: column; gap: 3px; }
  .anilist-user-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .anilist-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .ok-note {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 14px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: color-mix(in srgb, var(--ok) 10%, var(--surface-2));
    color: var(--text);
    font-size: 13px;
  }
  .ok-note :global(svg) { color: var(--ok); flex: none; }
  .field { display: flex; flex-direction: column; gap: 6px; margin-top: 14px; }
  .field label { font-size: 12.5px; font-weight: 600; color: var(--text-2); }
  .field a { color: var(--neon-violet); text-decoration: underline; }
  .inline-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .inline-row .input { flex: 1; min-width: 200px; }
  .rows { display: flex; flex-direction: column; margin-top: 14px; }
  .row {
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }
  .rows .row:first-child { border-top: none; }
  .row-text { flex: 1; min-width: 220px; display: flex; flex-direction: column; gap: 3px; }
  .row-text strong { font-size: 14.5px; font-weight: 600; }
  .row-text small { color: var(--text-2); font-size: 12.5px; line-height: 1.45; }
  .switch {
    position: relative;
    flex: none;
    width: 48px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: 99px;
    background: var(--surface-3);
    cursor: pointer;
    transition: background var(--t-fast) var(--ease);
  }
  .switch span {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--text-2);
    transition: transform var(--t-med) var(--bounce), background var(--t-fast) var(--ease);
  }
  .switch.on {
    background: var(--cta);
    box-shadow: 0 0 14px rgba(139, 92, 246, 0.4);
  }
  .switch.on span {
    transform: translateX(22px);
    background: #fff;
  }
  .mobile-prog-card {
    margin-top: 14px;
    padding: 13px 15px;
    border-radius: var(--r-md);
    background: linear-gradient(180deg, rgba(167, 139, 250, 0.08), var(--surface-2));
    border: 1px solid rgba(167, 139, 250, 0.42);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .mp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .mp-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    flex: 1;
  }
  .mp-titles {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 2px;
  }
  .mp-titles strong {
    font-size: 13px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mp-titles small {
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mp-right {
    display: flex;
    align-items: center;
    gap: 10px;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }
  .mp-right strong {
    font-size: 14px;
    color: var(--neon-violet);
  }
  .mp-track {
    position: relative;
    height: 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
  }
  .mp-fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--neon);
    box-shadow: 0 0 12px rgba(167, 139, 250, 0.6);
    transition: width 160ms linear;
  }
  .mp-track.indet .mp-fill {
    position: absolute;
    left: 0;
    top: 0;
    animation: mp-slide 1.25s ease-in-out infinite;
  }
  @keyframes mp-slide {
    0% { transform: translateX(-110%); }
    100% { transform: translateX(320%); }
  }
</style>
