<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    api,
    events,
    type EpisodeRow,
    type MediaDetail,
    type MobileStatus,
    type MobileTransferProgress,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { epTitle, formatBytes } from "$lib/format";
  import Icon from "./Icon.svelte";

  let {
    detail,
    title,
    onclose,
  }: {
    detail: MediaDetail;
    title: string;
    onclose: () => void;
  } = $props();

  let discovering = $state(true);
  let devices = $state<MobileStatus[]>([]);
  let mobile = $state<MobileStatus | null>(null);
  let manualHost = $state("");
  let selectedKeys = $state<Set<string>>(new Set());
  let skipExisting = $state(true);
  let transferring = $state(false);
  let dictSyncing = $state(false);
  let stateSyncing = $state(false);
  let progress = $state<MobileTransferProgress | null>(null);
  let error = $state<string | null>(null);
  let statusNote = $state<string | null>(null);
  let unlisten: (() => void) | null = null;

  const localEpisodes = $derived(
    detail.episodeList.filter((e) => !e.isSpecial && e.files.length > 0),
  );

  const remoteEpisodeNames = $derived.by(() => {
    const names = new Set<string>();
    if (!mobile?.series) return names;
    const match = mobile.series.find(
      (s) =>
        (s.anilistId && s.anilistId === detail.anilistId) ||
        s.name.toLowerCase() === title.toLowerCase(),
    );
    if (match) {
      for (const ep of match.episodes) {
        names.add(ep.videoName.toLowerCase());
      }
    }
    return names;
  });

  function jaSubtitleFor(e: EpisodeRow) {
    return (
      e.subtitles.find((s) => s.exists && (s.lang === "ja" || s.lang === "jpn")) ??
      e.subtitles.find((s) => s.exists) ??
      null
    );
  }

  function formatDeviceLabel(dev: MobileStatus): string {
    const plat =
      dev.platform === "ios"
        ? "iOS / iPadOS"
        : dev.platform === "android"
          ? "Android"
          : null;
    if (dev.deviceName && plat) return `${dev.deviceName} (${plat})`;
    if (dev.deviceName) return dev.deviceName;
    if (plat) return `Kyomi ${plat}`;
    return dev.baseUrl.replace(/^https?:\/\//, "");
  }

  async function discover(hint?: string) {
    discovering = true;
    error = null;
    try {
      const foundList = await api.mobileDiscoverAll(hint?.trim() || null);
      devices = foundList;
      const first = foundList[0] ?? null;
      mobile = first;
      if (first) {
        manualHost = first.baseUrl.replace(/^https?:\/\//, "");
      }
    } catch (e) {
      error = String(e);
    } finally {
      discovering = false;
    }
  }

  function selectDevice(dev: MobileStatus) {
    mobile = dev;
    manualHost = dev.baseUrl.replace(/^https?:\/\//, "");
  }

  onMount(async () => {
    const unwatched = localEpisodes.filter((e) => !e.watchedAt).slice(0, 3);
    const initial = unwatched.length > 0 ? unwatched : localEpisodes.slice(0, 1);
    selectedKeys = new Set(initial.map((e) => e.epKey));

    unlisten = await events.onMobileTransferProgress((p) => {
      progress = p;
    });
    await discover();
  });

  onDestroy(() => {
    if (unlisten) unlisten();
  });

  function toggleEp(key: string) {
    const next = new Set(selectedKeys);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    selectedKeys = next;
  }

  function selectAllLocal() {
    if (selectedKeys.size === localEpisodes.length) {
      selectedKeys = new Set();
    } else {
      selectedKeys = new Set(localEpisodes.map((e) => e.epKey));
    }
  }

  async function sendEpisodes() {
    if (!mobile?.baseUrl || selectedKeys.size === 0 || transferring) return;
    transferring = true;
    error = null;
    statusNote = null;
    try {
      const items = localEpisodes
        .filter((e) => selectedKeys.has(e.epKey))
        .map((e) => ({
          epKey: e.epKey,
          videoPath: e.files[0].path,
          subtitlePath: jaSubtitleFor(e)?.path ?? null,
        }));
      const rep = await api.mobileTransferEpisodes({
        baseUrl: mobile.baseUrl,
        anilistId: detail.anilistId,
        seriesTitle: title,
        items,
        skipExisting,
      });
      const skipPart =
        rep.skippedFiles > 0
          ? ` (skipped ${rep.skippedFiles} identical file${rep.skippedFiles === 1 ? "" : "s"} already on device)`
          : "";
      statusNote = `Transferred ${rep.uploadedFiles} file${rep.uploadedFiles === 1 ? "" : "s"} to Kyomi Mobile${skipPart}!`;
      app.toast(statusNote, "info", 6000);
      mobile = (await api.mobileStatus(mobile.baseUrl)) ?? mobile;
    } catch (e) {
      error = String(e);
    } finally {
      transferring = false;
    }
  }

  async function sendDictionaries() {
    if (!mobile?.baseUrl || dictSyncing) return;
    dictSyncing = true;
    error = null;
    statusNote = null;
    try {
      const count = await api.mobileTransferDictionaries(mobile.baseUrl);
      statusNote = `Synced ${count} Yomitan dictionary archive${count === 1 ? "" : "s"} to Kyomi Mobile!`;
      app.toast(statusNote, "info", 6000);
      mobile = (await api.mobileStatus(mobile.baseUrl)) ?? mobile;
    } catch (e) {
      error = String(e);
    } finally {
      dictSyncing = false;
    }
  }

  async function syncProgressAndWords() {
    if (!mobile?.baseUrl || stateSyncing) return;
    stateSyncing = true;
    error = null;
    statusNote = null;
    try {
      const rep = await api.mobileSyncState(mobile.baseUrl);
      if (rep.protocolVersion < 2) {
        statusNote = "Connected device is running Protocol v1 — update Kyomi Mobile for two-way progress & vocabulary sync.";
      } else {
        statusNote = `Two-way sync complete: progress (↓${rep.pulledProgress} / ↑${rep.pushedProgress}), saved words (↓${rep.pulledWords} / ↑${rep.pushedWords})${rep.linkedAnilist ? " · Linked AniList!" : ""}`;
      }
      app.toast(statusNote, "info", 5500);
      mobile = (await api.mobileStatus(mobile.baseUrl)) ?? mobile;
    } catch (e) {
      error = String(e);
    } finally {
      stateSyncing = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !transferring && !dictSyncing && !stateSyncing) {
      e.preventDefault();
      e.stopImmediatePropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="backdrop" role="presentation" onclick={() => !transferring && onclose()}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="mobile-modal-title">
  <header>
    <div>
      <div class="eyebrow">
        <span class="badge badge-accent"><Icon name="smartphone" size={11} /> Kyomi Mobile Companion (iOS &amp; Android)</span>
      </div>
      <h2 id="mobile-modal-title">Send to Kyomi Mobile</h2>
      <p class="faint">{title}</p>
    </div>
    <button class="btn btn-ghost btn-icon" onclick={onclose} disabled={transferring} aria-label="Close">
      <Icon name="x" />
    </button>
  </header>

  <div class="body">
    <section class="device-card">
      <div class="dev-top">
        <div class="dev-status">
          {#if discovering}
            <span class="spinner spinner-sm"></span>
            <strong>Scanning local Wi-Fi for Kyomi Mobile…</strong>
          {:else if mobile?.reachable}
            <span class="dot ok"></span>
            <div>
              <strong>Connected · {formatDeviceLabel(mobile)} ({mobile.baseUrl})</strong>
              <small class="muted">
                {mobile.seriesCount} series · {mobile.dictionaryCount} Yomitan dict{mobile.dictionaryCount === 1 ? "" : "s"} · {mobile.totalFormatted} on device
              </small>
            </div>
          {:else}
            <span class="dot offline"></span>
            <div>
              <strong>Kyomi Mobile not detected yet</strong>
              <small class="muted">Open Kyomi on your iPad, iPhone, or Android device → tap <strong>Wi-Fi Transfer</strong>, then click Scan LAN or enter IP below.</small>
            </div>
          {/if}
        </div>
        <button class="btn btn-sm" onclick={() => discover(manualHost)} disabled={discovering || transferring}>
          <Icon name="wifi" size={14} /> {discovering ? "Scanning…" : "Scan LAN"}
        </button>
      </div>

      {#if devices.length > 1}
        <div class="device-pills">
          {#each devices as dev (dev.baseUrl)}
            <button
              type="button"
              class="dev-pill"
              class:active={mobile?.baseUrl === dev.baseUrl}
              onclick={() => selectDevice(dev)}
            >
              <Icon name="smartphone" size={12} />
              {formatDeviceLabel(dev)}
            </button>
          {/each}
        </div>
      {/if}

      <form
        class="manual-row"
        onsubmit={(e) => {
          e.preventDefault();
          discover(manualHost);
        }}
      >
        <input
          class="input input-sm"
          bind:value={manualHost}
          placeholder="Manual device address (e.g. 192.168.1.42:8080)"
          aria-label="Manual mobile IP and port"
        />
        <button class="btn btn-sm" type="submit" disabled={discovering || !manualHost.trim()}>
          Connect
        </button>
        {#if mobile?.reachable}
          <button
            type="button"
            class="btn btn-sm btn-glass"
            disabled={dictSyncing || transferring || stateSyncing}
            onclick={sendDictionaries}
            title="Upload your imported desktop Yomitan .zip dictionaries to Kyomi Mobile"
          >
            <Icon name="book-open" size={14} />
            {dictSyncing ? "Sending Dicts…" : "Send Yomitan Dicts"}
          </button>
          {#if mobile.protocolVersion >= 2}
            <button
              type="button"
              class="btn btn-sm btn-glass"
              disabled={stateSyncing || transferring || dictSyncing}
              onclick={syncProgressAndWords}
              title="Two-way sync episode watch progress and saved Yomitan vocabulary"
            >
              <Icon name="refresh" size={14} />
              {stateSyncing ? "Syncing…" : "Sync Progress & Words"}
            </button>
          {/if}
        {/if}
      </form>
    </section>

    {#if progress && (transferring || dictSyncing)}
      <div class="transfer-box">
        <div class="tf-head">
          <strong>
            Uploading {progress.fileIndex}/{progress.totalFiles}: {progress.fileName}
          </strong>
          <span>{progress.pct.toFixed(1)}% · {progress.mbps.toFixed(1)} MB/s</span>
        </div>
        <div class="neon-progress"><span style:width={`${progress.pct}%`}></span></div>
      </div>
    {/if}

    {#if statusNote}
      <div class="ok-box">
        <Icon name="check" size={16} />
        <span>{statusNote}</span>
      </div>
    {/if}

    {#if error}
      <div class="err-box">
        <Icon name="alert" size={16} />
        <span>{error}</span>
      </div>
    {/if}

    {#if localEpisodes.length === 0}
      <div class="empty-box">
        <p class="muted">No local episodes on disk for this series yet. Download episodes first, then send them to your mobile device in 1 click.</p>
      </div>
    {:else}
      <div class="ep-head">
        <strong>Select Episodes ({selectedKeys.size}/{localEpisodes.length})</strong>
        <div class="ep-head-right">
          <label class="skip-toggle">
            <input type="checkbox" bind:checked={skipExisting} disabled={transferring} />
            <span>Skip videos already on device</span>
          </label>
          <button type="button" class="link-btn" onclick={selectAllLocal}>
            {selectedKeys.size === localEpisodes.length ? "Deselect all" : "Select all"}
          </button>
        </div>
      </div>

      <div class="ep-list">
        {#each localEpisodes as ep (ep.epKey)}
          {@const checked = selectedKeys.has(ep.epKey)}
          {@const sub = jaSubtitleFor(ep)}
          {@const file = ep.files[0]}
          {@const onDevice = remoteEpisodeNames.has(file.fileName.toLowerCase())}
          <label class="ep-row" class:checked>
            <input type="checkbox" {checked} onchange={() => toggleEp(ep.epKey)} disabled={transferring} />
            <span class="ep-num">EP {String(ep.number).padStart(2, "0")}</span>
            <div class="ep-info">
              <strong>{epTitle(ep)}</strong>
              <small class="faint">{file.fileName} · {formatBytes(file.size)}</small>
            </div>
            {#if onDevice}
              <span class="sub-pill ok" title="Video is already on this mobile device">On Device ✓</span>
            {/if}
            {#if sub}
              <span class="sub-pill ok" title={`Auto-pairs ${sub.fileName}`}>
                日本語 .{sub.fileName.split(".").pop()}
              </span>
            {:else}
              <span class="sub-pill faint">Video only</span>
            {/if}
          </label>
        {/each}
      </div>
    {/if}
  </div>

  <footer>
    <button class="btn btn-ghost" onclick={onclose} disabled={transferring}>Close</button>
    <div class="spacer"></div>
    <button
      class="btn btn-cta"
      disabled={!mobile?.reachable || selectedKeys.size === 0 || transferring || dictSyncing}
      onclick={sendEpisodes}
    >
      {#if transferring}
        <span class="spinner spinner-xs"></span> Sending to Mobile…
      {:else}
        <Icon name="send" size={14} /> Send {selectedKeys.size} Episode{selectedKeys.size === 1 ? "" : "s"} to Mobile
      {/if}
    </button>
  </footer>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 940; background: rgba(5, 6, 12, 0.72); backdrop-filter: blur(5px); }
  .dialog {
    position: fixed;
    z-index: 941;
    top: 7vh;
    left: 50%;
    transform: translateX(-50%);
    width: min(720px, calc(100vw - 36px));
    max-height: 86vh;
    display: flex;
    flex-direction: column;
    background: var(--glass-tn-strong);
    backdrop-filter: var(--blur-tn);
    border: 1px solid var(--glass-hairline);
    border-radius: var(--r-xl);
    box-shadow: var(--sticker-lg), var(--neon-glow);
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    padding: 20px 24px 14px;
    border-bottom: 1px solid var(--line);
  }
  .eyebrow { margin-bottom: 6px; }
  header h2 { font-size: 20px; }
  .body { padding: 16px 24px; overflow-y: auto; display: flex; flex-direction: column; gap: 14px; }
  .device-card {
    padding: 14px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .dev-top { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .dev-status { display: flex; align-items: center; gap: 10px; }
  .dev-status strong { display: block; font-size: 13.5px; }
  .dev-status small { display: block; font-size: 12px; }
  .dot { width: 10px; height: 10px; border-radius: 50%; flex-shrink: 0; }
  .dot.ok { background: var(--ok); box-shadow: 0 0 10px var(--ok); }
  .dot.offline { background: var(--amber); }
  .device-pills { display: flex; gap: 6px; flex-wrap: wrap; }
  .dev-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: var(--r-pill);
    border: 1px solid var(--line);
    background: var(--surface-2);
    color: var(--text-2);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .dev-pill.active {
    border-color: var(--neon-violet);
    background: rgba(167, 139, 250, 0.16);
    color: var(--text);
  }
  .manual-row { display: flex; gap: 8px; flex-wrap: wrap; }
  .input-sm { flex: 1; min-width: 190px; height: 32px; font-size: 12.5px; }
  .transfer-box {
    padding: 12px 14px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--neon-violet);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .tf-head { display: flex; justify-content: space-between; gap: 10px; font-size: 12.5px; font-variant-numeric: tabular-nums; }
  .ok-box {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: rgba(52, 211, 153, 0.14);
    border: 1px solid var(--ok);
    font-size: 13px;
  }
  .err-box {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: rgba(248, 113, 113, 0.14);
    border: 1px solid var(--danger);
    color: var(--danger);
    font-size: 13px;
  }
  .empty-box { padding: 24px; text-align: center; }
  .ep-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; font-size: 13px; }
  .ep-head-right { display: flex; align-items: center; gap: 14px; }
  .skip-toggle { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-2); cursor: pointer; }
  .link-btn { background: none; border: 0; color: var(--coral); font-weight: 700; cursor: pointer; font-size: 12.5px; }
  .ep-list { display: flex; flex-direction: column; gap: 6px; }
  .ep-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 9px 12px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid transparent;
    cursor: pointer;
  }
  .ep-row.checked {
    border-color: rgba(167, 139, 250, 0.5);
    background: rgba(167, 139, 250, 0.08);
  }
  .ep-num {
    font-family: var(--font-label);
    font-size: 11.5px;
    font-weight: 700;
    color: var(--coral);
    width: 46px;
  }
  .ep-info { flex: 1; min-width: 0; }
  .ep-info strong { display: block; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .ep-info small { display: block; font-size: 11px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub-pill {
    font-size: 11px;
    font-weight: 700;
    padding: 2px 8px;
    border-radius: var(--r-pill);
    background: var(--surface-2);
  }
  .sub-pill.ok {
    background: rgba(52, 211, 153, 0.16);
    color: var(--ok);
  }
  footer { display: flex; align-items: center; gap: 10px; padding: 14px 24px; border-top: 1px solid var(--line); }
  .spacer { flex: 1; }
</style>
