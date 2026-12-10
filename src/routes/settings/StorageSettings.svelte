<script lang="ts">
  import { onMount } from "svelte";
  import {
    api,
    img,
    type DeleteScope,
    type ShowStorageSummary,
    type StorageOverview,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { displayTitle, formatBytes, untilTime } from "$lib/format";
  import { clearCachedMediaDetails } from "$lib/mediaDetail.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import ShowStorageModal from "$lib/components/ShowStorageModal.svelte";

  let overview = $state<StorageOverview | null>(null);
  let loading = $state(true);
  let clearingCache = $state(false);
  let search = $state("");
  let sortBy = $state<"total" | "watched" | "name">("total");

  type ModalTarget = {
    anilistId?: number | null;
    title: string;
    initialScope?: DeleteScope | null;
    initialLabel?: string | null;
  };
  let modalTarget = $state<ModalTarget | null>(null);

  async function refresh() {
    loading = true;
    try {
      overview = await api.getStorageOverview();
    } catch (e) {
      app.toast(`Failed to inspect storage: ${e}`, "error", 6000);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void refresh();
  });

  const filteredShows = $derived.by(() => {
    const list = overview?.shows ?? [];
    const q = search.trim().toLowerCase();
    const matched = q
      ? list.filter((s) =>
          [s.titleEnglish, s.titleRomaji, s.titleNative]
            .filter(Boolean)
            .some((t) => t!.toLowerCase().includes(q)),
        )
      : [...list];

    matched.sort((a, b) => {
      if (sortBy === "watched") {
        return b.watchedBytes - a.watchedBytes || b.totalBytes - a.totalBytes;
      }
      if (sortBy === "name") {
        return displayTitle(a).localeCompare(displayTitle(b));
      }
      return b.totalBytes - a.totalBytes;
    });
    return matched;
  });

  const totalFootprint = $derived(
    (overview?.totalLibraryBytes ?? 0) + (overview?.artworkCacheBytes ?? 0),
  );

  function pct(part: number, whole: number): number {
    if (whole <= 0 || part <= 0) return 0;
    return Math.min(100, Math.max(0.5, (part / whole) * 100));
  }

  async function toggleProtectShow(s: ShowStorageSummary) {
    const next = !s.protected;
    try {
      await api.setMediaProtected(s.anilistId, next);
      await refresh();
      app.toast(
        next
          ? `Protected “${displayTitle(s)}” from auto-delete & bulk cleanup.`
          : `Removed protection from “${displayTitle(s)}”.`,
        "info",
        3500,
      );
    } catch (e) {
      app.toast(String(e), "error", 5000);
    }
  }

  async function handleClearArtworkCache() {
    if (clearingCache) return;
    clearingCache = true;
    try {
      const rep = await api.clearArtworkCache();
      clearCachedMediaDetails();
      app.scheduleRefresh();
      await refresh();
      app.toast(
        `Cleared ${formatBytes(rep.freedBytes)} of cached artwork (${rep.deletedFiles} files).`,
        "info",
        4500,
      );
    } catch (e) {
      app.toast(String(e), "error", 6000);
    } finally {
      clearingCache = false;
    }
  }

  async function cancelPending(fileId: number | null) {
    try {
      await api.cancelPendingAutoDelete(fileId);
      await refresh();
      app.toast(
        fileId === null ? "Cleared pending auto-delete queue." : "Cancelled scheduled auto-delete.",
        "info",
        3500,
      );
    } catch (e) {
      app.toast(String(e), "error", 5000);
    }
  }
</script>

<section class="block" id="set-storage-drives">
  <div class="block-head">
    <h2 class="section-title">Storage &amp; Disk Space <Ja text="容量" class="ja-sub" /></h2>
    <button class="btn btn-ghost btn-sm" onclick={refresh} disabled={loading} id="btn-storage-refresh">
      <Icon name="refresh" size={13} /> Refresh
    </button>
  </div>

  {#if loading && !overview}
    <div class="card settings-card loading-row">
      <span class="spinner spinner-sm"></span>
      <span>Inspecting drives and library footprint…</span>
    </div>
  {:else if overview}
    {#if overview.drives.length > 0}
      <div class="drives-grid">
        {#each overview.drives as d (d.label)}
          {@const usedTotal = Math.max(0, d.totalBytes - d.freeBytes)}
          {@const otherUsed = Math.max(0, usedTotal - d.libraryBytes)}
          {@const kyomiPct = d.totalBytes > 0 ? Math.min(100, (d.libraryBytes / d.totalBytes) * 100) : 0}
          {@const otherPct = d.totalBytes > 0 ? Math.min(100 - kyomiPct, (otherUsed / d.totalBytes) * 100) : 0}
          <div class="card settings-card drive-card">
            <div class="drive-head">
              <div class="drive-title">
                <Icon name="hard-drive" size={16} />
                <strong>{d.label}</strong>
                <span class="faint">
                  {d.folderCount} {d.folderCount === 1 ? "library folder" : "library folders"}
                </span>
              </div>
              {#if d.totalBytes > 0}
                <span class="drive-free">
                  <strong>{formatBytes(d.freeBytes)}</strong> free of {formatBytes(d.totalBytes)}
                </span>
              {/if}
            </div>
            {#if d.totalBytes > 0}
              <div class="bar-track" aria-label={`Disk usage on ${d.label}`}>
                <div class="bar-seg seg-kyomi" style:width={`${kyomiPct}%`} title={`Kyomi Library: ${formatBytes(d.libraryBytes)}`}></div>
                <div class="bar-seg seg-other" style:width={`${otherPct}%`} title={`Other files on drive: ${formatBytes(otherUsed)}`}></div>
              </div>
            {/if}
            <div class="drive-foot faint">
              <span><i class="dot dot-kyomi"></i> Kyomi library: <strong>{formatBytes(d.libraryBytes)}</strong></span>
              {#if d.totalBytes > 0}
                <span><i class="dot dot-other"></i> Other drive files: {formatBytes(otherUsed)}</span>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}

    <div class="card settings-card" id="set-storage-cleanup">
      <div class="footprint-head">
        <div>
          <h3>Library Breakdown</h3>
          <p class="faint">Total tracked footprint: <strong>{formatBytes(totalFootprint)}</strong> across {overview.shows.length} {overview.shows.length === 1 ? "show" : "shows"}.</p>
        </div>
      </div>

      {#if totalFootprint > 0}
        <div class="bar-track tall">
          {#if overview.unwatchedBytes > 0}
            <div
              class="bar-seg seg-unwatched"
              style:width={`${pct(overview.unwatchedBytes, totalFootprint)}%`}
              title={`Unwatched episodes: ${formatBytes(overview.unwatchedBytes)}`}
            ></div>
          {/if}
          {#if overview.watchedBytes > 0}
            <div
              class="bar-seg seg-watched"
              style:width={`${pct(overview.watchedBytes, totalFootprint)}%`}
              title={`Watched episodes: ${formatBytes(overview.watchedBytes)}`}
            ></div>
          {/if}
          {#if overview.extrasBytes > 0}
            <div
              class="bar-seg seg-extras"
              style:width={`${pct(overview.extrasBytes, totalFootprint)}%`}
              title={`Extras & Bonus: ${formatBytes(overview.extrasBytes)}`}
            ></div>
          {/if}
          {#if overview.otherBytes > 0}
            <div
              class="bar-seg seg-misc"
              style:width={`${pct(overview.otherBytes, totalFootprint)}%`}
              title={`Other local files: ${formatBytes(overview.otherBytes)}`}
            ></div>
          {/if}
          {#if overview.artworkCacheBytes > 0}
            <div
              class="bar-seg seg-cache"
              style:width={`${pct(overview.artworkCacheBytes, totalFootprint)}%`}
              title={`Artwork cache: ${formatBytes(overview.artworkCacheBytes)}`}
            ></div>
          {/if}
        </div>
      {/if}

      <div class="legend-grid">
        <div class="legend-item">
          <span class="legend-lbl"><i class="dot dot-unwatched"></i> Unwatched episodes</span>
          <strong>{formatBytes(overview.unwatchedBytes)}</strong>
        </div>
        <div class="legend-item">
          <span class="legend-lbl"><i class="dot dot-watched"></i> Watched episodes</span>
          <strong>{formatBytes(overview.watchedBytes)}</strong>
        </div>
        <div class="legend-item">
          <span class="legend-lbl"><i class="dot dot-extras"></i> Extras &amp; Bonus</span>
          <strong>{formatBytes(overview.extrasBytes)}</strong>
        </div>
        <div class="legend-item">
          <span class="legend-lbl"><i class="dot dot-cache"></i> Artwork cache</span>
          <strong>{formatBytes(overview.artworkCacheBytes)}</strong>
        </div>
      </div>

      <div class="quick-actions">
        <div class="qa-row">
          <div class="qa-text">
            <strong>Clean all watched episodes</strong>
            <small>
              {#if overview.reclaimableWatchedCount > 0}
                {overview.reclaimableWatchedCount} {overview.reclaimableWatchedCount === 1 ? "file" : "files"} · {formatBytes(overview.reclaimableWatchedBytes)} reclaimable (protected shows are skipped).
              {:else}
                No unprotected watched episodes on disk.
              {/if}
            </small>
          </div>
          <button
            class="btn btn-sm"
            disabled={overview.reclaimableWatchedCount === 0}
            onclick={() =>
              (modalTarget = {
                title: "All Watched Episodes",
                initialScope: { kind: "allWatched" },
                initialLabel: "Bulk cleanup (skips protected shows)",
              })}
            id="btn-clean-all-watched"
          >
            <Icon name="trash" size={13} /> Clean Watched
          </button>
        </div>

        <div class="qa-row">
          <div class="qa-text">
            <strong>Clean all Extras &amp; Bonus</strong>
            <small>
              {#if overview.reclaimableExtrasCount > 0}
                {overview.reclaimableExtrasCount} {overview.reclaimableExtrasCount === 1 ? "file" : "files"} · {formatBytes(overview.reclaimableExtrasBytes)} across unprotected shows.
              {:else}
                No unprotected extras or bonus files on disk.
              {/if}
            </small>
          </div>
          <button
            class="btn btn-sm"
            disabled={overview.reclaimableExtrasCount === 0}
            onclick={() =>
              (modalTarget = {
                title: "All Extras & Bonus",
                initialScope: { kind: "allExtras" },
                initialLabel: "Bulk cleanup (skips protected shows)",
              })}
            id="btn-clean-all-extras"
          >
            <Icon name="trash" size={13} /> Clean Extras
          </button>
        </div>

        <div class="qa-row">
          <div class="qa-text">
            <strong>Clear artwork cache</strong>
            <small>
              Frees {formatBytes(overview.artworkCacheBytes)} of locally cached posters, banners, and thumbnails. Re-downloads automatically as you browse.
            </small>
          </div>
          <button
            class="btn btn-sm btn-ghost"
            disabled={clearingCache || overview.artworkCacheBytes === 0}
            onclick={handleClearArtworkCache}
            id="btn-clear-artwork-cache"
          >
            {#if clearingCache}
              <span class="spinner spinner-xs"></span> Clearing…
            {:else}
              <Icon name="refresh" size={13} /> Clear Cache
            {/if}
          </button>
        </div>
      </div>
    </div>
  {/if}
</section>

<section class="block" id="set-storage-autodelete">
  <h2 class="section-title">Auto-Delete &amp; Safety <Ja text="自動整理" class="ja-sub" /></h2>

  <div class="card settings-card">
    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Auto-delete watched episodes</strong>
          <small>
            Off by default. Only removes episodes you finish watching in Kyomi Player — never manual checkmarks or AniList sync. Skips protected shows and active downloads.
          </small>
        </div>
        <button
          class="switch"
          class:on={app.storage.autoDeleteWatched}
          role="switch"
          aria-checked={app.storage.autoDeleteWatched}
          aria-label="Auto-delete watched episodes"
          onclick={() => app.setStorageAutoDeleteWatched(!app.storage.autoDeleteWatched)}
          id="pref-storage-autodelete"
        ><span></span></button>
      </div>

      <div class="row" class:dim={!app.storage.autoDeleteWatched}>
        <div class="row-text">
          <strong>Auto-delete timing</strong>
          <small>
            Wait before removing a finished episode (always waits until you switch episodes or close the player).
          </small>
        </div>
        <div class="seg" role="group" aria-label="Auto-delete delay">
          {#each [
            { id: "immediate", label: "Immediate" },
            { id: "24h", label: "24 hours" },
            { id: "7d", label: "7 days" },
          ] as opt (opt.id)}
            <button
              class:on={app.storage.autoDeleteDelay === opt.id}
              disabled={!app.storage.autoDeleteWatched}
              onclick={() => app.setStorageAutoDeleteDelay(opt.id as "immediate" | "24h" | "7d")}
              id={`pref-autodelete-delay-${opt.id}`}
            >
              {opt.label}
            </button>
          {/each}
        </div>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Deletion mode</strong>
          <small>
            {#if app.storage.deleteMode === "permanent"}
              Files are permanently erased right away and cannot be restored from the Recycle Bin.
            {:else}
              Deleted episodes and sidecars are sent to the Recycle Bin so you can restore them anytime.
            {/if}
          </small>
        </div>
        <div class="seg" role="group" aria-label="Deletion mode">
          <button
            class:on={app.storage.deleteMode === "trash"}
            onclick={() => app.setStorageDeleteMode("trash")}
            id="pref-delete-mode-trash"
          >
            Recycle Bin
          </button>
          <button
            class:on={app.storage.deleteMode === "permanent"}
            class:danger-seg={app.storage.deleteMode === "permanent"}
            onclick={() => app.setStorageDeleteMode("permanent")}
            id="pref-delete-mode-permanent"
          >
            Permanent
          </button>
        </div>
      </div>
    </div>

    {#if overview && overview.pendingAutoDelete.length > 0}
      <div class="pending-panel">
        <div class="pending-panel-head">
          <div class="pending-title">
            <Icon name="clock" size={14} />
            <strong>Pending auto-delete ({overview.pendingAutoDelete.length})</strong>
          </div>
          <button class="btn btn-ghost btn-sm" onclick={() => cancelPending(null)}>
            Cancel all
          </button>
        </div>
        <div class="pending-items">
          {#each overview.pendingAutoDelete as item (item.fileId)}
            <div class="pending-item">
              <div class="pending-meta">
                <strong>{item.showTitle} · Ep {item.epKey}</strong>
                <small class="faint">{formatBytes(item.size)} · scheduled in {untilTime(item.deleteAfter)}</small>
              </div>
              <button class="btn btn-ghost btn-sm" onclick={() => cancelPending(item.fileId)}>
                Cancel
              </button>
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</section>

{#if overview}
  <section class="block" id="set-storage-shows">
    <div class="block-head shows-head">
      <h2 class="section-title">Shows by Size <span class="count">{overview.shows.length}</span></h2>
      <div class="shows-controls">
        <div class="mini-search">
          <Icon name="search" size={14} />
          <input
            type="search"
            bind:value={search}
            placeholder="Filter shows…"
            aria-label="Filter shows by name"
          />
        </div>
        <div class="seg" role="group" aria-label="Sort shows">
          <button class:on={sortBy === "total"} onclick={() => (sortBy = "total")}>Size</button>
          <button class:on={sortBy === "watched"} onclick={() => (sortBy = "watched")}>Reclaimable</button>
          <button class:on={sortBy === "name"} onclick={() => (sortBy = "name")}>Name</button>
        </div>
      </div>
    </div>

    <div class="card settings-card shows-card">
      {#if filteredShows.length === 0}
        <p class="faint empty-shows">
          {overview.shows.length === 0
            ? "No local anime files found yet."
            : "No shows match your filter."}
        </p>
      {:else}
        <div class="show-list">
          {#each filteredShows as s (s.anilistId)}
            {@const cover = img(s.coverPath, s.coverUrl)}
            <div class="show-row">
              <a class="show-link" href={`/anime/${s.anilistId}`}>
                <div class="show-thumb">
                  {#if cover}
                    <img src={cover} alt="" loading="lazy" />
                  {:else}
                    <Icon name="film" size={16} />
                  {/if}
                </div>
                <div class="show-info">
                  <strong class="show-name" title={displayTitle(s)}>
                    {displayTitle(s)}
                    {#if s.protected}
                      <span class="prot-badge" title="Protected from auto-delete & bulk cleanup">
                        <Icon name="shield" size={11} /> Protected
                      </span>
                    {/if}
                  </strong>
                  <small class="faint">
                    {s.unwatchedCount} unwatched · {s.watchedCount} watched{#if s.extrasCount > 0} · {s.extrasCount} extras{/if}
                  </small>
                </div>
              </a>

              <div class="show-sizes">
                <strong>{formatBytes(s.totalBytes)}</strong>
                {#if s.watchedBytes > 0}
                  <small class="reclaim-tag">{formatBytes(s.watchedBytes)} watched</small>
                {/if}
              </div>

              <div class="show-actions">
                <button
                  class="btn btn-ghost btn-sm btn-icon protect-btn"
                  class:on={s.protected}
                  onclick={() => toggleProtectShow(s)}
                  title={s.protected ? "Protected — click to allow auto-delete" : "Protect from auto-delete & bulk cleanup"}
                  aria-label="Toggle auto-delete protection"
                >
                  <Icon name="shield" size={14} />
                </button>
                {#if s.watchedCount > 0}
                  <button
                    class="btn btn-ghost btn-sm"
                    onclick={() =>
                      (modalTarget = {
                        anilistId: s.anilistId,
                        title: displayTitle(s),
                        initialScope: { kind: "showWatched", anilistId: s.anilistId },
                        initialLabel: "Watched episodes",
                      })}
                    title="Delete watched episodes for this show"
                  >
                    Clean Watched
                  </button>
                {/if}
                <button
                  class="btn btn-sm"
                  onclick={() =>
                    (modalTarget = {
                      anilistId: s.anilistId,
                      title: displayTitle(s),
                    })}
                >
                  Manage
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </section>
{/if}

{#if modalTarget}
  <ShowStorageModal
    anilistId={modalTarget.anilistId ?? null}
    title={modalTarget.title}
    initialScope={modalTarget.initialScope ?? null}
    initialLabel={modalTarget.initialLabel ?? null}
    onclose={() => (modalTarget = null)}
    ondeleted={() => void refresh()}
    onprotectedchange={() => void refresh()}
  />
{/if}

<style>
  .block { margin-bottom: 34px; }
  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 14px;
    flex-wrap: wrap;
  }
  .settings-card { padding: 18px 20px; }
  .loading-row {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-2);
    font-size: 13.5px;
  }
  .drives-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: 14px;
    margin-bottom: 14px;
  }
  .drive-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .drive-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .drive-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
  }
  .drive-title .faint { font-size: 12px; }
  .drive-free { font-size: 12.5px; color: var(--text-2); }
  .drive-free strong { color: var(--text); }
  .bar-track {
    width: 100%;
    height: 8px;
    border-radius: 99px;
    background: var(--surface-3);
    overflow: hidden;
    display: flex;
    gap: 1px;
  }
  .bar-track.tall {
    height: 11px;
    margin: 12px 0 14px;
  }
  .bar-seg { height: 100%; transition: width 260ms var(--ease); }
  .seg-kyomi, .seg-unwatched { background: var(--coral); }
  .seg-other { background: rgba(148, 163, 184, 0.35); }
  .seg-watched { background: #34d399; }
  .seg-extras { background: #38bdf8; }
  .seg-misc { background: #f59e0b; }
  .seg-cache { background: #94a3b8; }
  .drive-foot {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    font-size: 12px;
  }
  .dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 99px;
    margin-right: 4px;
    vertical-align: middle;
  }
  .dot-kyomi, .dot-unwatched { background: var(--coral); }
  .dot-other { background: rgba(148, 163, 184, 0.55); }
  .dot-watched { background: #34d399; }
  .dot-extras { background: #38bdf8; }
  .dot-cache { background: #94a3b8; }

  .footprint-head h3 { font-size: 15.5px; font-weight: 700; }
  .footprint-head p { font-size: 13px; margin-top: 2px; }
  .legend-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
    margin-bottom: 16px;
  }
  .legend-item {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 10px 12px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .legend-lbl { font-size: 12px; color: var(--text-3); }
  .legend-item strong { font-size: 15px; font-weight: 700; }

  .quick-actions {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--line);
    padding-top: 6px;
  }
  .qa-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 12px 0;
    border-bottom: 1px solid var(--line);
  }
  .qa-row:last-child { border-bottom: none; padding-bottom: 2px; }
  .qa-text { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .qa-text strong { font-size: 14px; font-weight: 600; }
  .qa-text small { font-size: 12.5px; color: var(--text-3); line-height: 1.4; }

  .rows { display: flex; flex-direction: column; }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 0;
    border-bottom: 1px solid var(--line);
  }
  .row:first-child { padding-top: 2px; }
  .row:last-child { border-bottom: none; padding-bottom: 2px; }
  .row.dim { opacity: 0.48; }
  .row-text { display: flex; flex-direction: column; gap: 3px; max-width: 520px; }
  .row-text strong { font-size: 14px; font-weight: 600; }
  .row-text small { font-size: 12.5px; color: var(--text-3); line-height: 1.4; }

  .seg {
    display: inline-flex;
    padding: 3px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
    flex-shrink: 0;
  }
  .seg button {
    padding: 6px 12px;
    border: none;
    border-radius: calc(var(--r-md) - 2px);
    background: transparent;
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background 140ms, color 140ms;
  }
  .seg button:hover:not(:disabled) { color: var(--text); }
  .seg button.on {
    background: var(--coral);
    color: var(--on-coral);
  }
  .seg button.danger-seg.on {
    background: var(--danger);
    color: #fff;
  }

  .pending-panel {
    margin-top: 14px;
    padding: 12px 14px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .pending-panel-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .pending-title {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
  }
  .pending-items { display: flex; flex-direction: column; gap: 6px; }
  .pending-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-top: 6px;
    border-top: 1px solid var(--line);
  }
  .pending-meta { display: flex; flex-direction: column; gap: 2px; font-size: 12.5px; }

  .shows-head .count {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-3);
    margin-left: 6px;
  }
  .shows-controls {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .mini-search {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 11px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
    color: var(--text-3);
  }
  .mini-search input {
    border: none;
    background: transparent;
    color: var(--text);
    font-size: 13px;
    width: 150px;
    outline: none;
  }
  .shows-card { padding: 8px 14px; }
  .empty-shows { padding: 18px 8px; text-align: center; font-size: 13.5px; margin: 0; }
  .show-list { display: flex; flex-direction: column; }
  .show-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 4px;
    border-bottom: 1px solid var(--line);
  }
  .show-row:last-child { border-bottom: none; }
  .show-link {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    flex: 1;
    text-decoration: none;
    color: inherit;
  }
  .show-thumb {
    width: 34px;
    height: 48px;
    border-radius: 6px;
    overflow: hidden;
    background: var(--surface-3);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--text-3);
  }
  .show-thumb img { width: 100%; height: 100%; object-fit: cover; }
  .show-info { min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .show-name {
    font-size: 14px;
    font-weight: 600;
    display: flex;
    align-items: center;
    gap: 7px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .show-link:hover .show-name { color: var(--coral); }
  .prot-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 7px;
    border-radius: 99px;
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
    flex-shrink: 0;
  }
  .show-sizes {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 2px;
    flex-shrink: 0;
    min-width: 84px;
  }
  .show-sizes strong { font-size: 13.5px; font-weight: 700; }
  .reclaim-tag { font-size: 11.5px; color: #34d399; font-weight: 600; }
  .show-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .protect-btn.on { color: #34d399; }
</style>
