<script lang="ts">
  import { onMount } from "svelte";
  import {
    api,
    type EpisodeRow,
    type MediaDetail,
    type MobileStatus,
  } from "$lib/api";
  import { syncFeedback } from "$lib/mobileTransfer";
  import { app } from "$lib/app.svelte";
  import { epTitle, formatBytes } from "$lib/format";
  import Icon from "./Icon.svelte";
  import KyomiLogo from "./KyomiLogo.svelte";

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
  let stateSyncing = $state(false);
  let localError = $state<string | null>(null);
  let localNote = $state<string | null>(null);

  const transfer = $derived(app.mobileTransfer);
  const transferActive = $derived(transfer.active);
  const transferringEpisodes = $derived(transfer.active && transfer.kind === "episodes");
  const dictSyncing = $derived(transfer.active && transfer.kind === "dictionaries");
  const isThisShowTransfer = $derived(
    transfer.kind === "episodes" &&
      (transfer.anilistId === detail.anilistId || transfer.seriesTitle === title),
  );
  const liveProgress = $derived(transfer.progress);

  const statusNote = $derived(localNote ?? (isThisShowTransfer || transfer.kind === "dictionaries" ? transfer.lastNote : null));
  const error = $derived(localError ?? (isThisShowTransfer || transfer.kind === "dictionaries" ? transfer.lastError : null));

  const localEpisodes = $derived(
    detail.episodeList.filter((e) => (!e.isSpecial || e.epKey.includes(".")) && e.files.length > 0),
  );

  const selectedBytes = $derived.by(() => {
    let sum = 0;
    for (const ep of localEpisodes) {
      if (selectedKeys.has(ep.epKey)) {
        sum += ep.files[0]?.size ?? 0;
      }
    }
    return sum;
  });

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

  function formatEta(secs: number | null | undefined): string {
    if (secs === null || secs === undefined || !Number.isFinite(secs)) return "";
    if (secs <= 0) return "Almost done";
    if (secs < 60) return `~${Math.ceil(secs)}s left`;
    const mins = Math.floor(secs / 60);
    const rem = Math.round(secs % 60);
    if (mins < 60) return rem > 0 ? `~${mins}m ${rem}s left` : `~${mins}m left`;
    const hrs = Math.floor(mins / 60);
    return `~${hrs}h ${mins % 60}m left`;
  }

  function normalizeHostInput(raw: string): string {
    const trimmed = raw.trim().replace(/\/+$/, "");
    if (!trimmed) return "";
    const withScheme = /^https?:\/\//i.test(trimmed)
      ? trimmed
      : trimmed.includes(":")
        ? `http://${trimmed}`
        : `http://${trimmed}:8080`;
    return withScheme.toLowerCase();
  }

  async function discover(hint?: string, persistHintMatch = false) {
    discovering = true;
    localError = null;
    devices = [];
    mobile = null;
    let finished = false;
    const targetHost = persistHintMatch && hint?.trim() ? normalizeHostInput(hint) : null;
    const showDevices = (found: MobileStatus[]) => {
      if (finished) return;
      // Keep the selection and any newer status from transfers started during discovery.
      const selected = mobile;
      devices = found.map(dev => selected?.baseUrl === dev.baseUrl ? selected : dev);
      if (!selected && devices[0]) {
        const shouldPersist =
          targetHost !== null && normalizeHostInput(devices[0].baseUrl) === targetHost;
        selectDevice(devices[0], shouldPersist);
      }
    };
    try {
      showDevices(await api.mobileDiscoverAll(hint?.trim() || null, showDevices));
    } catch (e) {
      localError = String(e);
    } finally {
      finished = true;
      discovering = false;
    }
  }

  function selectDevice(dev: MobileStatus, persist = false) {
    mobile = dev;
    manualHost = dev.baseUrl.replace(/^https?:\/\//, "");
    if (persist) {
      void api.setPref("mobile_last_url", dev.baseUrl).catch(() => {});
    }
  }

  onMount(async () => {
    const activeKeys =
      transfer.active && isThisShowTransfer ? Object.keys(transfer.epStates) : [];
    if (activeKeys.length > 0) {
      selectedKeys = new Set(activeKeys);
    } else {
      const unwatched = localEpisodes.filter((e) => !e.watchedAt).slice(0, 3);
      const initial = unwatched.length > 0 ? unwatched : localEpisodes.slice(0, 1);
      selectedKeys = new Set(initial.map((e) => e.epKey));
    }
    await discover(transfer.active && transfer.baseUrl ? transfer.baseUrl : undefined);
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

  async function refreshDevice(baseUrl: string) {
    const status = await api.mobileStatus(baseUrl).catch(() => null);
    if (!status) return;
    devices = devices.map(dev => dev.baseUrl === baseUrl ? status : dev);
    if (mobile?.baseUrl === baseUrl) mobile = status;
  }

  async function sendEpisodes() {
    if (!mobile?.baseUrl || selectedKeys.size === 0 || transferActive) return;
    localError = null;
    localNote = null;
    const baseUrl = mobile.baseUrl;
    const items = localEpisodes
      .filter((e) => selectedKeys.has(e.epKey))
      .map((e) => ({
        epKey: e.epKey,
        videoPath: e.files[0].path,
        subtitlePath: jaSubtitleFor(e)?.path ?? null,
      }));
    const rep = await app.startMobileEpisodeTransfer({
      detail,
      title,
      baseUrl,
      deviceLabel: formatDeviceLabel(mobile),
      items,
      skipExisting,
    });
    if (rep) await refreshDevice(baseUrl);
  }

  async function sendDictionaries() {
    if (!mobile?.baseUrl || transferActive) return;
    localError = null;
    localNote = null;
    const baseUrl = mobile.baseUrl;
    await app.startMobileDictTransfer(baseUrl, formatDeviceLabel(mobile));
    await refreshDevice(baseUrl);
  }

  async function syncProgressAndWords() {
    if (!mobile?.baseUrl || stateSyncing) return;
    stateSyncing = true;
    localError = null;
    localNote = null;
    try {
      const base = mobile.baseUrl;
      const feedback = syncFeedback(await api.mobileSyncState(base));
      if (feedback.level === "error") localError = feedback.message;
      else localNote = feedback.message;
      app.toast(feedback.message, feedback.level, feedback.duration);
      await refreshDevice(base);
    } catch (e) {
      localError = String(e);
    } finally {
      stateSyncing = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !stateSyncing) {
      e.preventDefault();
      e.stopImmediatePropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="backdrop" role="presentation" onclick={() => onclose()}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="mobile-modal-title">
  <header>
    <div>
      <div class="eyebrow">
        <span class="badge badge-accent"><Icon name="smartphone" size={11} /> Kyomi Mobile Companion (iOS &amp; Android)</span>
      </div>
      <h2 id="mobile-modal-title">Send to Kyomi Mobile</h2>
      <p class="faint">{title}</p>
    </div>
    <button
      class="btn btn-ghost btn-icon"
      onclick={onclose}
      aria-label={transferActive ? "Minimize to background" : "Close"}
      title={transferActive ? "Minimize (transfer continues in top bar)" : "Close"}
    >
      <Icon name="x" />
    </button>
  </header>

  <div class="body">
    <section class="device-card">
      <div class="dev-top">
        <div class="dev-status">
          {#if discovering && !mobile?.reachable}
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
        <button class="btn btn-sm" onclick={() => discover(manualHost)} disabled={discovering || transferActive || stateSyncing}>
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
              disabled={transferActive || stateSyncing}
              onclick={() => selectDevice(dev, true)}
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
          if (!discovering && !transferActive && !stateSyncing) discover(manualHost, true);
        }}
      >
        <input
          class="input input-sm"
          bind:value={manualHost}
          placeholder="Manual device address (e.g. 192.168.1.42:8080)"
          aria-label="Manual mobile IP and port"
          disabled={transferActive || stateSyncing}
        />
        <button class="btn btn-sm" type="submit" disabled={discovering || transferActive || stateSyncing || !manualHost.trim()}>
          Connect
        </button>
        {#if mobile?.reachable}
          <button
            type="button"
            class="btn btn-sm btn-glass"
            disabled={transferActive || stateSyncing}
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
              disabled={stateSyncing || transferActive}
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

    {#if statusNote && !transferActive}
      <div class="ok-box">
        <Icon name="check" size={16} />
        <span>{statusNote}</span>
      </div>
    {/if}

    {#if error && !transferActive}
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
        <strong>
          Select Episodes ({selectedKeys.size}/{localEpisodes.length})
          {#if selectedBytes > 0}
            <span class="faint" style="font-weight: 500;">· {formatBytes(selectedBytes)}</span>
          {/if}
        </strong>
        <div class="ep-head-right">
          <label class="skip-toggle">
            <input type="checkbox" bind:checked={skipExisting} disabled={transferActive} />
            <span>Skip videos already on device</span>
          </label>
          <button type="button" class="link-btn" onclick={selectAllLocal} disabled={transferActive}>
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
          {@const epState = isThisShowTransfer ? transfer.epStates[ep.epKey] : undefined}
          <label
            class="ep-row"
            class:checked
            class:is-uploading={epState?.status === "uploading"}
            class:is-sent={epState?.status === "done"}
          >
            <input type="checkbox" {checked} onchange={() => toggleEp(ep.epKey)} disabled={transferActive} />
            <span class="ep-num">EP {ep.epKey.padStart(2, "0")}</span>
            <div class="ep-info">
              <strong>{epTitle(ep)}</strong>
              <small class="faint">{file.fileName} · {formatBytes(file.size)}</small>
            </div>
            {#if epState?.status === "uploading"}
              <span class="sub-pill sending">Sending {Math.round(epState.pct)}%</span>
            {:else if epState?.status === "done"}
              <span class="sub-pill ok">Sent ✓</span>
            {:else if epState?.status === "skipped"}
              <span class="sub-pill ok">Skipped ✓</span>
            {:else if epState?.status === "queued" && transferActive}
              <span class="sub-pill faint">Queued</span>
            {:else if onDevice}
              <span class="sub-pill ok" title="Video is already on this mobile device">On Device ✓</span>
            {/if}
            {#if sub}
              <span class="sub-pill ok" title={`Auto-pairs ${sub.fileName}`}>
                日本語 .{sub.fileName.split(".").pop()}
              </span>
            {:else}
              <span class="sub-pill faint">Video only</span>
            {/if}
            {#if epState?.status === "uploading"}
              <span class="ep-row-bar" style:width={`${Math.max(2, epState.pct)}%`}></span>
            {/if}
          </label>
        {/each}
      </div>
    {/if}
  </div>

  <!-- Sticky live transfer progress dock — always visible above footer regardless of episode scroll -->
  {#if transferActive && liveProgress}
    {@const isIndeterminate =
      liveProgress.stage === "preparing" ||
      liveProgress.stage === "syncing" ||
      (liveProgress.stage === "skipped" && liveProgress.batchTotalBytes === 0)}
    {@const overallPct = Math.min(100, Math.max(0, liveProgress.batchPct || liveProgress.pct || 0))}
    {@const etaText = formatEta(liveProgress.etaSecs)}
    <div class="transfer-dock" role="status" aria-live="polite">
      <div class="tf-top">
        <div class="tf-title-group">
          <KyomiLogo size={22} mode="loading" />
          <div class="tf-titles">
            <strong class="tf-primary">
              {#if transfer.cancelling}
                Cancelling transfer…
              {:else if liveProgress.stage === "preparing"}
                {liveProgress.message || "Preparing transfer…"}
              {:else if liveProgress.stage === "syncing"}
                {liveProgress.message || "Syncing watch progress & vocabulary…"}
              {:else if liveProgress.totalFiles > 0}
                Sending file {liveProgress.fileIndex} of {liveProgress.totalFiles} to {transfer.deviceLabel || "Kyomi Mobile"}
              {:else}
                Sending to {transfer.deviceLabel || "Kyomi Mobile"}…
              {/if}
            </strong>
            <span class="tf-sub faint">
              {#if !isIndeterminate && liveProgress.fileName}
                {liveProgress.fileName}
                {#if liveProgress.totalFiles > 1 && liveProgress.totalBytes > 0}
                  · {Math.round(liveProgress.pct)}% of file
                {/if}
              {:else}
                {transfer.seriesTitle}
              {/if}
            </span>
          </div>
        </div>
        <div class="tf-metrics">
          {#if !isIndeterminate}
            <strong class="tf-pct">{Math.round(overallPct)}%</strong>
            <span class="tf-rate faint">
              {#if liveProgress.batchTotalBytes > 0}
                {formatBytes(liveProgress.batchBytesSent)} / {formatBytes(liveProgress.batchTotalBytes)}
              {:else if liveProgress.totalBytes > 0}
                {formatBytes(liveProgress.bytesSent)} / {formatBytes(liveProgress.totalBytes)}
              {/if}
              {#if liveProgress.mbps > 0.05}
                · {liveProgress.mbps.toFixed(1)} MB/s
              {/if}
              {#if etaText}
                · {etaText}
              {/if}
            </span>
          {:else}
            <span class="tf-rate faint">Working…</span>
          {/if}
        </div>
      </div>

      <div class="tf-bar-track" class:indeterminate={isIndeterminate}>
        <span
          class="tf-bar-fill"
          style:width={isIndeterminate ? "35%" : `${Math.max(2, overallPct)}%`}
        ></span>
      </div>

      {#if !isIndeterminate && liveProgress.totalFiles > 1 && liveProgress.totalBytes > 0}
        <div class="tf-subbar-row">
          <span class="tf-subbar-label">Current file</span>
          <div class="tf-subbar-track">
            <span class="tf-subbar-fill" style:width={`${Math.max(1, liveProgress.pct)}%`}></span>
          </div>
          <span class="tf-subbar-pct">{Math.round(liveProgress.pct)}%</span>
        </div>
      {/if}
    </div>
  {/if}

  <footer>
    {#if transferActive}
      <button class="btn btn-ghost" onclick={onclose}>
        Run in Background
      </button>
      <button
        class="btn btn-danger-ghost"
        onclick={() => app.cancelMobileTransfer()}
        disabled={transfer.cancelling}
      >
        {transfer.cancelling ? "Cancelling…" : "Cancel Transfer"}
      </button>
    {:else}
      <button class="btn btn-ghost" onclick={onclose}>Close</button>
    {/if}
    <div class="spacer"></div>
    <button
      class="btn btn-cta"
      disabled={!mobile?.reachable || selectedKeys.size === 0 || transferActive || stateSyncing}
      onclick={sendEpisodes}
    >
      {#if transferringEpisodes}
        <span class="spinner spinner-xs"></span>
        {#if liveProgress && liveProgress.batchPct > 0}
          Sending · {Math.round(liveProgress.batchPct)}%
        {:else}
          Sending to Mobile…
        {/if}
      {:else if dictSyncing}
        <span class="spinner spinner-xs"></span> Sending Dictionaries…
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
    overflow: hidden;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    padding: 20px 24px 14px;
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
  }
  .eyebrow { margin-bottom: 6px; }
  header h2 { font-size: 20px; }
  .body { padding: 16px 24px; overflow-y: auto; display: flex; flex-direction: column; gap: 14px; min-height: 0; flex: 1; }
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

  /* Sticky always-visible transfer progress dock */
  .transfer-dock {
    flex-shrink: 0;
    padding: 13px 24px 14px;
    background: linear-gradient(180deg, rgba(167, 139, 250, 0.08), rgba(17, 20, 34, 0.96));
    border-top: 1px solid rgba(167, 139, 250, 0.42);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  .tf-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
  }
  .tf-title-group {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    flex: 1;
  }
  .tf-titles {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 1px;
  }
  .tf-primary {
    font-size: 13px;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tf-sub {
    font-size: 11.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tf-metrics {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
    gap: 1px;
  }
  .tf-pct {
    font-size: 15px;
    font-weight: 800;
    color: var(--neon-violet);
    line-height: 1.1;
  }
  .tf-rate {
    font-size: 11.5px;
    white-space: nowrap;
  }
  .tf-bar-track {
    position: relative;
    height: 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
  }
  .tf-bar-fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--neon);
    box-shadow: 0 0 12px rgba(167, 139, 250, 0.65);
    transition: width 160ms linear;
  }
  .tf-bar-track.indeterminate .tf-bar-fill {
    position: absolute;
    left: 0;
    top: 0;
    animation: tf-slide 1.25s ease-in-out infinite;
  }
  @keyframes tf-slide {
    0% { transform: translateX(-110%); }
    100% { transform: translateX(320%); }
  }
  .tf-subbar-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    color: var(--text-3);
    font-variant-numeric: tabular-nums;
  }
  .tf-subbar-label { flex-shrink: 0; }
  .tf-subbar-track {
    flex: 1;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    overflow: hidden;
  }
  .tf-subbar-fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--neon-cyan, #2dd4bf);
    transition: width 140ms linear;
  }
  .tf-subbar-pct { width: 32px; text-align: right; flex-shrink: 0; }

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
  .link-btn:disabled { opacity: 0.45; cursor: not-allowed; }
  .ep-list { display: flex; flex-direction: column; gap: 6px; }
  .ep-row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 9px 12px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid transparent;
    cursor: pointer;
    overflow: hidden;
  }
  .ep-row.checked {
    border-color: rgba(167, 139, 250, 0.5);
    background: rgba(167, 139, 250, 0.08);
  }
  .ep-row.is-uploading {
    border-color: var(--neon-violet);
    background: rgba(167, 139, 250, 0.14);
  }
  .ep-row.is-sent {
    border-color: rgba(52, 211, 153, 0.42);
    background: rgba(52, 211, 153, 0.06);
  }
  .ep-row-bar {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 3px;
    background: var(--neon);
    transition: width 140ms linear;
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
    white-space: nowrap;
  }
  .sub-pill.ok {
    background: rgba(52, 211, 153, 0.16);
    color: var(--ok);
  }
  .sub-pill.sending {
    background: rgba(167, 139, 250, 0.24);
    color: #e9d5ff;
    font-variant-numeric: tabular-nums;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 24px;
    border-top: 1px solid var(--line);
    flex-shrink: 0;
  }
  .btn-danger-ghost {
    background: transparent;
    color: var(--danger);
    border: 1px solid rgba(248, 113, 113, 0.35);
  }
  .btn-danger-ghost:hover:not(:disabled) {
    background: rgba(248, 113, 113, 0.14);
  }
  .spacer { flex: 1; }
</style>
