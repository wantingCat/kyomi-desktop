<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { api, type MediaDetail, type ReleaseCandidate } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { formatBytes } from "$lib/format";
  import Icon from "./Icon.svelte";

  let {
    anilistId,
    title,
    episodeNumber = null,
    epKey = null,
    detail = null,
    onclose,
  }: {
    anilistId: number;
    title: string;
    episodeNumber?: number | null;
    epKey?: string | null;
    detail?: MediaDetail | null;
    onclose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let tab = $state<"episodes" | "batches">(episodeNumber === null ? "batches" : "episodes");
  // svelte-ignore state_referenced_locally
  let customQuery = $state("");
  let loading = $state(true);
  let error = $state<string | null>(null);
  let results = $state<ReleaseCandidate[]>([]);
  let selectedLibraryId = $state<number | null>(app.libraries[0]?.id ?? null);
  let queuingUrl = $state<string | null>(null);
  let expandingBatch = $state(false);
  // svelte-ignore state_referenced_locally
  let autoSubscribeAiring = $state(detail?.status === "RELEASING" || !!detail?.rssSubscription?.enabled);

  // Smart Batch Episode Selection Preset ("all" | "3" | "10" | "custom")
  const totalKnownEps = $derived.by(() => {
    const regLen = detail?.episodeList?.filter((e) => !e.isSpecial).length ?? 0;
    return Math.max(detail?.episodes ?? 0, regLen);
  });

  const anchorEpisode = $derived.by(() => {
    const localWatched = detail?.episodeList?.filter((e) => !e.isSpecial && !!e.watchedAt).length ?? 0;
    const watchedMax = Math.max(localWatched, detail?.anilistProgress ?? 0);
    if (watchedMax <= 0) return 1;
    if (totalKnownEps > 0 && watchedMax >= totalKnownEps) return 1;
    return watchedMax + 1;
  });

  let batchPreset = $state<"all" | "3" | "10" | "custom">("all");
  // svelte-ignore state_referenced_locally
  let customStart = $state<number>(1);
  // svelte-ignore state_referenced_locally
  let customEnd = $state<number>(12);
  let customInitialized = false;

  $effect(() => {
    const anc = anchorEpisode;
    const tot = totalKnownEps;
    if (!customInitialized) {
      customInitialized = true;
      customStart = anc;
      customEnd = tot > 0 ? Math.min(tot, anc + 11) : anc + 11;
    }
  });

  const clampEnd = (end: number) => (totalKnownEps > 0 ? Math.min(totalKnownEps, end) : end);
  const preset3End = $derived(clampEnd(anchorEpisode + 2));
  const preset10End = $derived(clampEnd(anchorEpisode + 9));
  const existingBatch = $derived(app.batchDownloadFor(anilistId));

  async function expandExistingBatch(mode: "next_n" | "all_remaining", count?: number) {
    if (!existingBatch || expandingBatch) return;
    expandingBatch = true;
    error = null;
    try {
      const rep = await api.qbitExpandBatch({
        anilistId,
        infoHash: existingBatch.infoHash,
        mode,
        count: count ?? null,
      });
      app.qbitDownloads = await api.qbitListDownloads().catch(() => app.qbitDownloads);
      const countAdded = rep.unpausedEpisodes.length;
      app.toast(
        mode === "all_remaining"
          ? `Unpaused all ${countAdded} remaining episode(s) in qBittorrent!`
          : `Queued next ${countAdded} episode(s) in qBittorrent (Ep ${rep.prioritizedEpisode ?? ""} first)!`,
        "info",
        5000,
        anilistId,
      );
      onclose();
    } catch (e) {
      error = String(e);
    } finally {
      expandingBatch = false;
    }
  }

  async function runSearch() {
    loading = true;
    error = null;
    try {
      await app.refreshIndexers();
      if (!app.hasEnabledIndexer) {
        results = [];
        loading = false;
        return;
      }
      const epArg = tab === "episodes" && !customQuery.trim() ? episodeNumber : null;
      results = await api.searchReleases(anilistId, epArg, customQuery.trim() || null);
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    if (selectedLibraryId === null && app.libraries.length > 0) {
      selectedLibraryId = app.libraries[0].id;
    }
    runSearch();
  });

  const visibleReleases = $derived.by(() => {
    const batches = results.filter((r) => r.isBatch);
    const singles = results.filter((r) => !r.isBatch);
    if (tab === "batches") {
      return batches.length > 0 ? batches : results;
    }
    return singles.length > 0 ? singles : results;
  });

  async function queueRelease(cand: ReleaseCandidate) {
    if (queuingUrl) return;
    if (!selectedLibraryId && app.libraries.length === 0) {
      error = "Add at least one local anime library folder in Settings → Library before downloading.";
      return;
    }
    const url = cand.downloadUrl || cand.magnetUri || "";
    queuingUrl = url;
    error = null;
    try {
      const isBatchSelect = cand.isBatch || tab === "batches";
      let batchMode: "all" | "range" = "all";
      let epStart: number | null = anchorEpisode;
      let epEnd: number | null = null;

      if (isBatchSelect) {
        if (batchPreset === "3") {
          batchMode = "range";
          epStart = anchorEpisode;
          epEnd = Math.max(anchorEpisode, preset3End);
        } else if (batchPreset === "10") {
          batchMode = "range";
          epStart = anchorEpisode;
          epEnd = Math.max(anchorEpisode, preset10End);
        } else if (batchPreset === "custom") {
          const s = Math.max(1, Math.floor(Number(customStart) || 1));
          const e = Math.max(s, Math.floor(Number(customEnd) || s));
          batchMode = "range";
          epStart = s;
          epEnd = totalKnownEps > 0 ? Math.min(totalKnownEps, e) : e;
        }
      }

      const savePath = await api.qbitAddDownload({
        anilistId,
        epKey: cand.isBatch ? null : (epKey ?? (cand.episode ? String(cand.episode) : null)),
        title,
        magnetOrUrl: url,
        fallbackMagnet: cand.magnetUri,
        infoHash: cand.infoHash,
        libraryId: selectedLibraryId,
        batchMode,
        epStart,
        epEnd,
      });

      if (autoSubscribeAiring && selectedLibraryId) {
        const qTerm = detail?.titleRomaji || detail?.titleEnglish || title;
        await api
          .upsertRssSubscription({
            anilistId,
            libraryId: selectedLibraryId,
            queryTerm: qTerm,
            releaseGroup: cand.group,
            resolution: cand.resolution ?? app.preferredResolution,
            excludeDub: app.excludeDubOnly,
            lastEpisodeQueued: cand.episode ?? episodeNumber ?? 0,
            enabled: true,
          })
          .catch(() => {});
      }

      const rangeSummary =
        isBatchSelect && batchMode === "range"
          ? ` [Ep ${epStart}–${epEnd} selected · Ep ${epStart} prioritized first]`
          : isBatchSelect && app.smartDownloadPriority
            ? ` [Ep ${epStart} prioritized first]`
            : "";

      app.toast(
        `Sent to qBittorrent → ${savePath}${rangeSummary}` +
          (autoSubscribeAiring && cand.group ? ` (Auto-subscribed to [${cand.group}])` : ""),
        "info",
        6000,
        anilistId,
      );
      onclose();
    } catch (e) {
      error = String(e);
    } finally {
      queuingUrl = null;
    }
  }

  function openDownloaderSettings() {
    try {
      localStorage.setItem("kyomi.settings.category", "downloader");
    } catch {}
    onclose();
    goto("/settings");
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="dl-modal-title">
  <header>
    <div>
      <div class="eyebrow">
        <span class="badge badge-accent"><Icon name="download" size={10} /> qBittorrent Downloader</span>
        {#if app.seadexBadges}<span class="badge seadex-hint">★ SeaDex Enabled</span>{/if}
      </div>
      <h2 id="dl-modal-title">
        {title}
        {#if episodeNumber !== null && tab === "episodes"}
          <span class="ep-pill">Ep {episodeNumber}</span>
        {/if}
      </h2>
    </div>
    <button class="btn btn-ghost btn-icon" onclick={onclose} aria-label="Close">
      <Icon name="x" />
    </button>
  </header>

  <div class="body">
    {#if !loading && !app.hasEnabledIndexer}
      <div class="state-box">
        <Icon name="rss" size={30} />
        <h3>No RSS or Torznab Indexers Configured</h3>
        <p class="muted">
          Kyomi ships with zero built-in tracker URLs. Add any standard XML RSS feed or Prowlarr/Jackett Torznab endpoint in <strong>Settings → Downloader</strong> to search releases and send them straight to qBittorrent.
        </p>
        <button class="btn btn-cta" onclick={openDownloaderSettings}>
          <Icon name="settings" size={15} /> Configure Indexers &amp; qBittorrent
        </button>
      </div>
    {:else}
      <div class="toolbar">
        <div class="tabs" role="tablist">
          <button
            type="button"
            class="tab-btn"
            class:active={tab === "episodes"}
            onclick={() => {
              tab = "episodes";
              runSearch();
            }}
          >
            Episodes {episodeNumber ? `(Ep ${episodeNumber})` : ""}
          </button>
          <button
            type="button"
            class="tab-btn"
            class:active={tab === "batches"}
            onclick={() => {
              tab = "batches";
              runSearch();
            }}
          >
            Season Batches
          </button>
        </div>

        {#if app.libraries.length > 0}
          <label class="lib-picker">
            <span class="tn-label">Save to</span>
            <select class="input select select-sm" bind:value={selectedLibraryId}>
              {#each app.libraries as lib (lib.id)}
                <option value={lib.id}>{lib.name}</option>
              {/each}
            </select>
          </label>
        {/if}
      </div>

      {#if existingBatch && existingBatch.pausedEpisodes.length > 0}
        <div class="existing-batch-banner">
          <div class="eb-text">
            <strong>Partial batch already in qBittorrent</strong>
            <small class="muted">
              {existingBatch.selectedEpisodesCount}/{existingBatch.totalEpisodesInTorrent} episodes selected · {existingBatch.pausedEpisodes.length} paused (starting at Ep {existingBatch.pausedEpisodes[0]})
            </small>
          </div>
          <div class="eb-actions">
            <button
              type="button"
              class="btn btn-sm"
              disabled={expandingBatch}
              onclick={() => expandExistingBatch("next_n", 3)}
            >
              + Next {Math.min(3, existingBatch.pausedEpisodes.length)}
            </button>
            {#if existingBatch.pausedEpisodes.length > 3}
              <button
                type="button"
                class="btn btn-sm"
                disabled={expandingBatch}
                onclick={() => expandExistingBatch("next_n", 10)}
              >
                + Next {Math.min(10, existingBatch.pausedEpisodes.length)}
              </button>
            {/if}
            <button
              type="button"
              class="btn btn-primary btn-sm"
              disabled={expandingBatch}
              onclick={() => expandExistingBatch("all_remaining")}
            >
              Download All ({existingBatch.pausedEpisodes.length})
            </button>
          </div>
        </div>
      {/if}

      {#if tab === "batches"}
        <div class="batch-preset-bar" role="group" aria-label="Batch episode selection">
          <div class="bp-top">
            <span class="bp-label">
              <Icon name="sparkles" size={13} />
              Episodes to grab:
            </span>
            <div class="bp-pills">
              <button
                type="button"
                class="bp-pill"
                class:active={batchPreset === "all"}
                onclick={() => (batchPreset = "all")}
              >
                All Episodes
                {#if app.smartDownloadPriority}
                  <span class="bp-sub">Ep {anchorEpisode} first</span>
                {/if}
              </button>
              <button
                type="button"
                class="bp-pill"
                class:active={batchPreset === "3"}
                onclick={() => (batchPreset = "3")}
              >
                {anchorEpisode > 1 ? "Next 3" : "First 3"}
                <span class="bp-sub">Ep {anchorEpisode}–{preset3End}</span>
              </button>
              <button
                type="button"
                class="bp-pill"
                class:active={batchPreset === "10"}
                onclick={() => (batchPreset = "10")}
              >
                {anchorEpisode > 1 ? "Next 10" : "First 10"}
                <span class="bp-sub">Ep {anchorEpisode}–{preset10End}</span>
              </button>
              <button
                type="button"
                class="bp-pill"
                class:active={batchPreset === "custom"}
                onclick={() => (batchPreset = "custom")}
              >
                Custom Range
              </button>
            </div>
          </div>

          {#if batchPreset === "custom"}
            <div class="bp-custom-row">
              <span>Episodes</span>
              <input
                type="number"
                min="1"
                max={totalKnownEps || 9999}
                class="input bp-num"
                bind:value={customStart}
                aria-label="Start episode"
              />
              <span>to</span>
              <input
                type="number"
                min={customStart || 1}
                max={totalKnownEps || 9999}
                class="input bp-num"
                bind:value={customEnd}
                aria-label="End episode"
              />
              {#if totalKnownEps > 0}
                <span class="faint">of {totalKnownEps} · Extras skipped automatically to save space</span>
              {:else}
                <span class="faint">Extras &amp; unselected episodes skipped in qBittorrent</span>
              {/if}
            </div>
          {:else if batchPreset !== "all"}
            <small class="bp-hint faint">
              Downloads Ep {anchorEpisode} first so you can start watching right away, skips remaining episodes &amp; bonus extras in qBittorrent, and lets you unpause more episodes anytime from Show Details.
            </small>
          {:else if app.smartDownloadPriority}
            <small class="bp-hint faint">
              Prioritizes Ep {anchorEpisode} first, then downloads in rolling chunks of 10 episodes (extras last) so Episode {anchorEpisode} is playable + subtitle-synced right away.
            </small>
          {/if}
        </div>
      {/if}

      <form
        class="search-row"
        onsubmit={(e) => {
          e.preventDefault();
          runSearch();
        }}
      >
        <div class="search-box">
          <Icon name="search" size={15} />
          <input
            class="input"
            type="search"
            bind:value={customQuery}
            placeholder={`Custom release query (default: ${title}${tab === "episodes" && episodeNumber ? ` ${String(episodeNumber).padStart(2, "0")}` : ""})`}
          />
        </div>
        <button class="btn btn-primary btn-sm" type="submit" disabled={loading}>
          {loading ? "Searching…" : "Search"}
        </button>
      </form>

      {#if detail?.status === "RELEASING" || detail?.rssSubscription}
        <label class="rss-auto-row">
          <input type="checkbox" bind:checked={autoSubscribeAiring} />
          <div>
            <strong>Auto-download future airing episodes from selected release group</strong>
            <small class="muted">
              Polls your RSS feed every 20 minutes, downloads new episodes into your library folder, and auto-syncs + retimes Japanese subtitles from Jimaku.
            </small>
          </div>
        </label>
      {/if}

      {#if error}
        <div class="error-box">
          <Icon name="alert" size={16} />
          <span>{error}</span>
          <button class="btn btn-ghost btn-sm" onclick={openDownloaderSettings}>Settings</button>
        </div>
      {/if}

      {#if loading}
        <div class="state-box">
          <div class="spinner"></div>
          <p>Querying {app.indexers.filter((i) => i.enabled).length} indexer(s) &amp; SeaDex recommendations…</p>
        </div>
      {:else if visibleReleases.length === 0}
        <div class="state-box">
          <Icon name="search" size={26} />
          <h3>No Releases Matched</h3>
          <p class="muted">Try switching between Season Batches and Episodes, or enter a custom title query above.</p>
        </div>
      {:else}
        <div class="release-list">
          {#each visibleReleases as r (r.infoHash ?? r.downloadUrl + r.title)}
            {@const targetUrl = r.downloadUrl || r.magnetUri || ""}
            {@const busy = queuingUrl === targetUrl}
            <div class="rel-row" class:seadex={r.isSeadexBest}>
              <div class="rel-main">
                <div class="rel-badges">
                  {#if r.isSeadexBest}
                    <span class="pill-seadex best" title="SeaDex Best Release (releases.moe)">★ SeaDex Best</span>
                  {:else if r.isSeadexAlt}
                    <span class="pill-seadex alt" title="SeaDex Alternative Release">★ SeaDex Alt</span>
                  {/if}
                  {#if r.isBatch}<span class="pill batch">BATCH</span>{/if}
                  {#if r.group}<span class="pill group">[{r.group}]</span>{/if}
                  {#if r.resolution}<span class="pill res">{r.resolution}</span>{/if}
                  {#if r.codec}<span class="pill">{r.codec}</span>{/if}
                  {#if r.isDualAudio}<span class="pill dual">Dual Audio</span>{/if}
                  {#if r.isDubOnly}<span class="pill warn">Dub Only</span>{/if}
                </div>
                <div class="rel-title" title={r.title}>{r.title}</div>
                <div class="rel-meta">
                  <span>{r.indexerName}</span>
                  {#if r.size > 0}<span>· {formatBytes(r.size)}</span>{/if}
                  <span class="seeds" class:healthy={r.seeders >= 5}>· ▲ {r.seeders} seeds</span>
                  {#if r.leechers > 0}<span>· ▼ {r.leechers}</span>{/if}
                </div>
              </div>
              <button
                class="btn btn-sm"
                class:btn-cta={r.isSeadexBest}
                class:btn-primary={!r.isSeadexBest}
                disabled={queuingUrl !== null}
                onclick={() => queueRelease(r)}
              >
                {#if busy}
                  <span class="spinner spinner-xs"></span> Sending…
                {:else}
                  <Icon name="download" size={14} /> Download
                {/if}
              </button>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>

  <footer>
    <span class="faint" style="font-size: 12px;">
      Files save directly into your anime folder; Kyomi auto-detects arrival &amp; fetches Jimaku `.ja` sidecars.
    </span>
    <div class="spacer"></div>
    <button class="btn" onclick={onclose}>Close</button>
  </footer>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 940;
    background: rgba(5, 6, 12, 0.72);
    backdrop-filter: blur(5px);
  }
  .dialog {
    position: fixed;
    z-index: 941;
    top: 6vh;
    left: 50%;
    transform: translateX(-50%);
    width: min(820px, calc(100vw - 36px));
    max-height: 88vh;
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
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    padding: 20px 24px 16px;
    border-bottom: 1px solid var(--line);
  }
  .eyebrow { display: flex; gap: 6px; margin-bottom: 6px; }
  .seadex-hint { background: rgba(251, 191, 36, 0.16); color: var(--amber); border: 1px solid rgba(251, 191, 36, 0.35); }
  header h2 { font-size: 20px; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .ep-pill {
    font-size: 12px;
    padding: 2px 9px;
    border-radius: var(--r-pill);
    background: var(--coral);
    color: var(--on-coral);
    font-weight: 800;
  }
  .body {
    padding: 16px 24px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .tabs {
    display: inline-flex;
    gap: 4px;
    padding: 3px;
    background: var(--surface);
    border-radius: var(--r-pill);
  }
  .tab-btn {
    border: 0;
    background: transparent;
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 700;
    padding: 6px 14px;
    border-radius: var(--r-pill);
    cursor: pointer;
  }
  .tab-btn.active {
    background: var(--primary);
    color: var(--on-primary);
  }
  .lib-picker { display: inline-flex; align-items: center; gap: 8px; }
  .select-sm { height: 32px; padding: 0 10px; font-size: 12.5px; }
  .existing-batch-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: rgba(52, 211, 153, 0.1);
    border: 1px solid rgba(52, 211, 153, 0.32);
  }
  .eb-text strong { display: block; font-size: 13px; }
  .eb-text small { display: block; font-size: 11.5px; margin-top: 2px; }
  .eb-actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .batch-preset-bar {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .bp-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .bp-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text-2);
  }
  .bp-pills {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .bp-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 11px;
    border-radius: var(--r-pill);
    border: 1px solid var(--line);
    background: var(--surface-2);
    color: var(--text-2);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
    transition: border-color 0.15s, background 0.15s, color 0.15s;
  }
  .bp-pill:hover {
    border-color: rgba(167, 139, 250, 0.45);
    color: var(--text);
  }
  .bp-pill.active {
    background: rgba(167, 139, 250, 0.18);
    border-color: var(--neon-violet);
    color: var(--text);
  }
  .bp-sub {
    font-size: 10.5px;
    font-weight: 600;
    opacity: 0.78;
    padding: 1px 6px;
    border-radius: var(--r-pill);
    background: rgba(255, 255, 255, 0.07);
  }
  .bp-custom-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 12.5px;
    padding-top: 4px;
    border-top: 1px solid var(--line);
  }
  .bp-num {
    width: 74px;
    height: 30px;
    padding: 0 8px;
    font-size: 12.5px;
    text-align: center;
  }
  .bp-hint {
    font-size: 11.5px;
    line-height: 1.4;
  }
  .search-row { display: flex; gap: 8px; }
  .search-box {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px;
    background: var(--surface);
    border-radius: var(--r-sm);
    border: 1px solid var(--border-strong);
  }
  .search-box .input { border: 0; background: transparent; width: 100%; padding: 0; height: 36px; box-shadow: none; }
  .rss-auto-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: rgba(167, 139, 250, 0.08);
    border: 1px solid rgba(167, 139, 250, 0.28);
    cursor: pointer;
  }
  .rss-auto-row input { margin-top: 3px; }
  .rss-auto-row strong { display: block; font-size: 13px; }
  .rss-auto-row small { display: block; font-size: 11.5px; margin-top: 2px; }
  .error-box {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: rgba(248, 113, 113, 0.14);
    border: 1px solid var(--danger);
    color: var(--danger);
    font-size: 13px;
  }
  .error-box span { flex: 1; }
  .state-box {
    padding: 34px 20px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }
  .release-list { display: flex; flex-direction: column; gap: 8px; }
  .rel-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 11px 14px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .rel-row.seadex {
    border-color: rgba(251, 191, 36, 0.5);
    background: linear-gradient(90deg, rgba(251, 191, 36, 0.07) 0%, var(--surface) 60%);
  }
  .rel-main { min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 5px; }
  .rel-badges { display: flex; flex-wrap: wrap; gap: 5px; }
  .pill, .pill-seadex {
    font-size: 10.5px;
    font-weight: 800;
    padding: 2px 7px;
    border-radius: 5px;
    background: var(--surface-3);
    color: var(--text-2);
  }
  .pill-seadex.best { background: var(--amber); color: #141210; }
  .pill-seadex.alt { background: rgba(251, 191, 36, 0.2); color: var(--amber); }
  .pill.batch { background: rgba(167, 139, 250, 0.22); color: #c4b5fd; }
  .pill.group { color: var(--text); }
  .pill.res { background: rgba(56, 189, 248, 0.16); color: #38bdf8; }
  .pill.dual { background: rgba(52, 211, 153, 0.16); color: var(--ok); }
  .pill.warn { background: rgba(248, 113, 113, 0.16); color: var(--danger); }
  .rel-title {
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
    line-height: 1.35;
  }
  .rel-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .seeds.healthy { color: var(--ok); font-weight: 700; }
  footer {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 13px 24px;
    border-top: 1px solid var(--line);
  }
  .spacer { flex: 1; }
</style>
