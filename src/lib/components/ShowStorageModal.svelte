<script lang="ts">
  import { onMount } from "svelte";
  import {
    api,
    type DeletePreview,
    type DeleteReport,
    type DeleteScope,
    type ShowStorageDetail,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { formatBytes, untilTime } from "$lib/format";
  import { clearCachedMediaDetails } from "$lib/mediaDetail.svelte";
  import Icon from "./Icon.svelte";

  let {
    anilistId = null,
    title,
    initialScope = null,
    initialLabel = null,
    onclose,
    ondeleted,
    onprotectedchange,
  }: {
    anilistId?: number | null;
    title: string;
    initialScope?: DeleteScope | null;
    initialLabel?: string | null;
    onclose: () => void;
    ondeleted?: (report: DeleteReport) => void;
    onprotectedchange?: (protectedFlag: boolean) => void;
  } = $props();

  let detail = $state<ShowStorageDetail | null>(null);
  let loadingDetail = $state(false);
  let savingProtected = $state(false);
  let cancellingFileId = $state<number | null>(null);

  // Step 2 (Confirmation) state
  let activeScope = $state<DeleteScope | null>(null);
  let activeLabel = $state<string>("");
  let preview = $state<DeletePreview | null>(null);
  let loadingPreview = $state(false);
  let handleQbit = $state(true);
  let deleting = $state(false);
  let error = $state<string | null>(null);

  const isDirectConfirm = $derived(initialScope !== null);

  onMount(() => {
    if (initialScope) {
      void openConfirm(initialScope, initialLabel ?? "Selected files");
    } else if (anilistId !== null) {
      void loadDetail();
    }
  });

  async function loadDetail() {
    if (anilistId === null) return;
    loadingDetail = true;
    error = null;
    try {
      detail = await api.getShowStorage(anilistId);
    } catch (e) {
      error = String(e);
    } finally {
      loadingDetail = false;
    }
  }

  async function toggleProtected() {
    if (anilistId === null || !detail || savingProtected) return;
    savingProtected = true;
    error = null;
    const next = !detail.protected;
    try {
      await api.setMediaProtected(anilistId, next);
      detail = {
        ...detail,
        protected: next,
        pendingAutoDelete: next ? [] : detail.pendingAutoDelete,
      };
      onprotectedchange?.(next);
      app.toast(
        next
          ? `Protected “${title}” from auto-delete & bulk cleanup.`
          : `Removed auto-delete protection from “${title}”.`,
        "info",
        3500,
      );
    } catch (e) {
      error = String(e);
    } finally {
      savingProtected = false;
    }
  }

  async function cancelQueued(fileId: number) {
    cancellingFileId = fileId;
    try {
      await api.cancelPendingAutoDelete(fileId);
      await loadDetail();
      app.toast("Cancelled scheduled auto-delete.", "info", 3000);
    } catch (e) {
      error = String(e);
    } finally {
      cancellingFileId = null;
    }
  }

  async function openConfirm(scope: DeleteScope, label: string) {
    activeScope = scope;
    activeLabel = label;
    preview = null;
    loadingPreview = true;
    handleQbit = true;
    error = null;
    try {
      preview = await api.previewStorageDelete(scope);
    } catch (e) {
      error = String(e);
    } finally {
      loadingPreview = false;
    }
  }

  function backToManage() {
    if (isDirectConfirm) {
      onclose();
      return;
    }
    activeScope = null;
    preview = null;
    error = null;
  }

  async function confirmDelete() {
    if (!activeScope || deleting) return;
    deleting = true;
    error = null;
    try {
      const rep = await api.executeStorageDelete(
        activeScope,
        (preview?.affectedTorrents.length ?? 0) > 0 && handleQbit,
      );
      clearCachedMediaDetails();
      app.scheduleRefresh();

      const dest = rep.deleteMode === "permanent" ? "permanently deleted" : "moved to Recycle Bin";
      const fileWord = rep.deletedVideos === 1 ? "file" : "files";
      if (rep.deletedVideos > 0) {
        const extra =
          rep.failedPaths.length > 0 ? ` (${rep.failedPaths.length} could not be removed)` : "";
        app.toast(
          `Freed ${formatBytes(rep.freedBytes)} · ${rep.deletedVideos} ${fileWord} ${dest}${extra}`,
          rep.failedPaths.length > 0 ? "warn" : "info",
          5500,
        );
      } else if (rep.failedPaths.length > 0) {
        app.toast("Files could not be removed (they may be open in another app).", "warn", 6000);
      } else {
        app.toast("No matching files were removed.", "info", 4000);
      }

      ondeleted?.(rep);
      onclose();
    } catch (e) {
      error = String(e);
    } finally {
      deleting = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !deleting) {
      e.preventDefault();
      e.stopImmediatePropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="backdrop" role="presentation" onclick={() => !deleting && onclose()}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="storage-dialog-title">
  <header>
    <div>
      <h2 id="storage-dialog-title">
        {#if activeScope}
          Confirm Delete
        {:else}
          Manage Storage
        {/if}
      </h2>
      <p class="faint">
        {title}{#if activeScope && activeLabel} · {activeLabel}{/if}
      </p>
    </div>
    <button
      class="btn btn-ghost btn-sm btn-icon"
      onclick={onclose}
      disabled={deleting}
      aria-label="Close"
    >
      <Icon name="x" size={16} />
    </button>
  </header>

  <div class="body">
    {#if activeScope}
      {#if loadingPreview}
        <div class="loading-box">
          <span class="spinner spinner-sm"></span>
          <span>Calculating space &amp; checking active downloads…</span>
        </div>
      {:else if preview}
        {#if preview.videoCount === 0}
          <div class="info-callout">
            <Icon name="info" size={16} />
            <div>
              <strong>Nothing eligible to delete.</strong>
              <p class="faint">
                {#if preview.activePlaybackSkipped > 0}
                  That episode is currently playing in Kyomi Player. Close the player or switch episodes first.
                {:else if preview.skippedProtectedShows > 0}
                  All matching episodes belong to protected shows.
                {:else}
                  No local video files matched this cleanup action.
                {/if}
              </p>
            </div>
          </div>
        {:else}
          <div class="preview-hero" class:danger-mode={preview.deleteMode === "permanent"}>
            <div class="preview-stat">
              <span class="preview-size">{formatBytes(preview.totalBytes)}</span>
              <span class="preview-counts">
                {preview.videoCount} {preview.videoCount === 1 ? "video" : "videos"}
                {#if preview.sidecarCount > 0}
                  + {preview.sidecarCount} companion {preview.sidecarCount === 1 ? "subtitle" : "subtitles"}
                {/if}
              </span>
            </div>
            <span class="mode-pill" class:permanent={preview.deleteMode === "permanent"}>
              {#if preview.deleteMode === "permanent"}
                <Icon name="alert" size={13} /> Permanent delete
              {:else}
                <Icon name="trash" size={13} /> Moves to Recycle Bin
              {/if}
            </span>
          </div>

          {#if preview.sampleFiles.length > 0}
            <div class="sample-list">
              {#each preview.sampleFiles as name (name)}
                <div class="sample-item" title={name}>
                  <Icon name="file" size={13} />
                  <span>{name}</span>
                </div>
              {/each}
              {#if preview.videoCount > preview.sampleFiles.length}
                <div class="sample-more faint">
                  + {preview.videoCount - preview.sampleFiles.length} more {preview.videoCount - preview.sampleFiles.length === 1 ? "file" : "files"}
                </div>
              {/if}
            </div>
          {/if}

          {#if preview.affectedTorrents.length > 0}
            <div class="qbit-warning">
              <div class="qbit-warn-head">
                <Icon name="alert" size={16} />
                <strong>
                  Tracked in qBittorrent ({preview.affectedTorrents.length})
                </strong>
              </div>
              <ul class="torrent-list">
                {#each preview.affectedTorrents as t (t.infoHash)}
                  <li>
                    <span class="t-name" title={t.name}>{t.name}</span>
                    <span class="t-meta">
                      {t.partialBatch
                        ? `${t.matchedFileCount} of ${t.totalFileCount} files`
                        : "Entire torrent"}
                    </span>
                  </li>
                {/each}
              </ul>
              <label class="qbit-check">
                <input type="checkbox" bind:checked={handleQbit} />
                <span>
                  Update in qBittorrent so deleted episodes won't re-download or show missing files
                  (sets batch files to Do Not Download, or removes finished entries).
                </span>
              </label>
            </div>
          {/if}

          {#if preview.skippedProtectedShows > 0 || preview.activePlaybackSkipped > 0}
            <div class="subtle-notes faint">
              {#if preview.skippedProtectedShows > 0}
                <span>
                  Skipped {preview.skippedProtectedShows} protected {preview.skippedProtectedShows === 1 ? "show" : "shows"}.
                </span>
              {/if}
              {#if preview.activePlaybackSkipped > 0}
                <span>
                  Skipped {preview.activePlaybackSkipped} currently playing {preview.activePlaybackSkipped === 1 ? "file" : "files"}.
                </span>
              {/if}
            </div>
          {/if}

          <div class="reassure">
            <Icon name="check" size={15} />
            <span>
              Watch history, immersion time, saved words, and AniList progress are always kept.
              Empty subfolders are cleaned up automatically.
            </span>
          </div>
        {/if}
      {/if}
    {:else if loadingDetail}
      <div class="loading-box">
        <span class="spinner spinner-sm"></span>
        <span>Scanning local files…</span>
      </div>
    {:else if detail}
      <div class="summary-bar">
        <div>
          <span class="summary-label">Total on disk</span>
          <strong class="summary-total">{formatBytes(detail.totalBytes)}</strong>
          <span class="faint summary-sub">
            {detail.totalCount} {detail.totalCount === 1 ? "file" : "files"}
            {#if detail.unwatchedCount > 0} · {detail.unwatchedCount} unwatched{/if}
            {#if detail.watchedCount > 0} · {detail.watchedCount} watched{/if}
            {#if detail.extrasCount > 0} · {detail.extrasCount} extras{/if}
          </span>
        </div>
        <button
          class="protect-pill"
          class:on={detail.protected}
          onclick={toggleProtected}
          disabled={savingProtected}
          id="storage-modal-protect"
          title="Keep this show safe from auto-delete and bulk watched/extras cleanups"
        >
          <Icon name="shield" size={14} />
          {detail.protected ? "Protected" : "Protect Show"}
        </button>
      </div>

      <div class="action-cards">
        <div class="action-row">
          <div class="action-info">
            <strong>Delete watched episodes</strong>
            <small>
              {#if detail.watchedCount > 0}
                {detail.watchedCount} {detail.watchedCount === 1 ? "episode" : "episodes"} · {formatBytes(detail.watchedBytes)} reclaimable
              {:else}
                No watched episode files on disk
              {/if}
            </small>
          </div>
          <button
            class="btn btn-sm"
            disabled={detail.watchedCount === 0}
            onclick={() => openConfirm({ kind: "showWatched", anilistId: detail!.anilistId }, "Watched episodes")}
            id="storage-delete-watched"
          >
            <Icon name="trash" size={13} /> Clean Watched
          </button>
        </div>

        <div class="action-row">
          <div class="action-info">
            <strong>Delete Extras &amp; Bonus</strong>
            <small>
              {#if detail.extrasCount > 0}
                {detail.extrasCount} {detail.extrasCount === 1 ? "file" : "files"} (OPs, EDs, PVs, trailers) · {formatBytes(detail.extrasBytes)}
              {:else}
                No extra or bonus files on disk
              {/if}
            </small>
          </div>
          <button
            class="btn btn-sm"
            disabled={detail.extrasCount === 0}
            onclick={() => openConfirm({ kind: "showExtras", anilistId: detail!.anilistId }, "Extras & Bonus")}
            id="storage-delete-extras"
          >
            <Icon name="trash" size={13} /> Clean Extras
          </button>
        </div>

        <div class="action-row danger">
          <div class="action-info">
            <strong>Delete all local files for this show</strong>
            <small>
              Removes all {detail.totalCount} {detail.totalCount === 1 ? "file" : "files"} ({formatBytes(detail.totalBytes)}) + companion sidecars. Keeps watch history &amp; stats.
            </small>
          </div>
          <button
            class="btn btn-sm btn-danger"
            disabled={detail.totalCount === 0}
            onclick={() => openConfirm({ kind: "showAll", anilistId: detail!.anilistId }, "All local files")}
            id="storage-delete-all"
          >
            <Icon name="trash" size={13} /> Delete All
          </button>
        </div>
      </div>

      {#if detail.pendingAutoDelete.length > 0}
        <div class="pending-box">
          <div class="pending-head">
            <Icon name="clock" size={14} />
            <strong>Scheduled for auto-delete ({detail.pendingAutoDelete.length})</strong>
          </div>
          {#each detail.pendingAutoDelete as item (item.fileId)}
            <div class="pending-row">
              <span>Ep {item.epKey} · {formatBytes(item.size)} · in {untilTime(item.deleteAfter)}</span>
              <button
                class="btn btn-ghost btn-sm"
                onclick={() => cancelQueued(item.fileId)}
                disabled={cancellingFileId === item.fileId}
              >
                Cancel
              </button>
            </div>
          {/each}
        </div>
      {/if}

      <div class="mode-foot faint">
        <Icon name="info" size={13} />
        <span>
          Deletion mode: <strong>{app.storage.deleteMode === "permanent" ? "Permanent delete" : "Windows Recycle Bin"}</strong> (changeable in Settings → Storage).
        </span>
      </div>
    {/if}

    {#if error}
      <div class="error">{error}</div>
    {/if}
  </div>

  <footer>
    {#if activeScope && !isDirectConfirm}
      <button class="btn btn-ghost" onclick={backToManage} disabled={deleting}>
        <Icon name="arrow-left" size={14} /> Back
      </button>
    {/if}
    <div class="footer-spacer"></div>
    <button class="btn btn-ghost" onclick={onclose} disabled={deleting}>
      {activeScope ? "Cancel" : "Close"}
    </button>
    {#if activeScope && preview && preview.videoCount > 0}
      <button
        class="btn btn-danger"
        onclick={confirmDelete}
        disabled={deleting}
        id="storage-confirm-delete"
      >
        {#if deleting}
          <span class="spinner spinner-xs"></span> Deleting…
        {:else if preview.deleteMode === "permanent"}
          <Icon name="trash" size={14} /> Permanently Delete ({formatBytes(preview.totalBytes)})
        {:else}
          <Icon name="trash" size={14} /> Move to Recycle Bin ({formatBytes(preview.totalBytes)})
        {/if}
      </button>
    {/if}
  </footer>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 950;
    background: rgba(0, 0, 0, 0.68);
    backdrop-filter: blur(4px);
  }
  .dialog {
    position: fixed;
    z-index: 951;
    top: 10vh;
    left: 50%;
    transform: translateX(-50%);
    width: min(580px, calc(100vw - 40px));
    max-height: 82vh;
    display: flex;
    flex-direction: column;
    background: var(--glass-tn-strong);
    backdrop-filter: var(--blur-tn);
    -webkit-backdrop-filter: var(--blur-tn);
    border: 1px solid var(--glass-hairline);
    border-radius: var(--r-xl);
    box-shadow: var(--sticker-lg), var(--neon-glow);
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
    padding: 20px 24px 14px;
    border-bottom: 1px solid var(--line);
  }
  h2 { font-size: 19px; font-weight: 700; }
  header p { margin-top: 3px; font-size: 13px; color: var(--text-2); }
  .body {
    padding: 20px 24px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .loading-box {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 28px 12px;
    color: var(--text-2);
    font-size: 13.5px;
  }
  .summary-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 16px;
    border-radius: var(--r-lg);
    background: var(--surface-2);
    border: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .summary-label {
    display: block;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-3);
    font-weight: 700;
  }
  .summary-total {
    display: block;
    font-size: 24px;
    font-weight: 800;
    letter-spacing: -0.02em;
    color: var(--text);
    margin-top: 2px;
  }
  .summary-sub {
    display: block;
    font-size: 12.5px;
    margin-top: 2px;
  }
  .protect-pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 8px 13px;
    border-radius: 99px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background 140ms, border-color 140ms, color 140ms;
  }
  .protect-pill:hover {
    border-color: var(--neon-violet);
    color: var(--text);
  }
  .protect-pill.on {
    background: rgba(16, 185, 129, 0.16);
    border-color: rgba(16, 185, 129, 0.55);
    color: #34d399;
  }
  .action-cards {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .action-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 13px 15px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .action-row.danger {
    border-color: rgba(244, 63, 94, 0.28);
    background: rgba(244, 63, 94, 0.05);
  }
  .action-info {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .action-info strong {
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  .action-info small {
    font-size: 12px;
    color: var(--text-3);
    line-height: 1.35;
  }
  .preview-hero {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 18px;
    border-radius: var(--r-lg);
    background: var(--surface-2);
    border: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .preview-hero.danger-mode {
    border-color: rgba(244, 63, 94, 0.45);
    background: rgba(244, 63, 94, 0.08);
  }
  .preview-stat {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .preview-size {
    font-size: 26px;
    font-weight: 800;
    letter-spacing: -0.02em;
    color: var(--text);
  }
  .preview-counts {
    font-size: 13px;
    color: var(--text-2);
  }
  .mode-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-radius: 99px;
    font-size: 12px;
    font-weight: 600;
    background: rgba(139, 92, 246, 0.16);
    border: 1px solid rgba(139, 92, 246, 0.35);
    color: var(--text);
  }
  .mode-pill.permanent {
    background: rgba(244, 63, 94, 0.18);
    border-color: rgba(244, 63, 94, 0.5);
    color: #fda4af;
  }
  .sample-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 10px 12px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--text-2);
  }
  .sample-item {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .sample-item span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sample-more {
    font-size: 12px;
    padding-left: 21px;
  }
  .qbit-warning {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 13px 15px;
    border-radius: var(--r-md);
    background: rgba(245, 158, 11, 0.1);
    border: 1px solid rgba(245, 158, 11, 0.42);
    color: var(--text);
  }
  .qbit-warn-head {
    display: flex;
    align-items: center;
    gap: 8px;
    color: #fbbf24;
    font-size: 13.5px;
  }
  .torrent-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }
  .torrent-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .t-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-2);
  }
  .t-meta {
    flex-shrink: 0;
    color: #fbbf24;
    font-weight: 600;
  }
  .qbit-check {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--text);
    cursor: pointer;
  }
  .qbit-check input {
    margin-top: 2px;
    accent-color: var(--coral);
    flex-shrink: 0;
  }
  .subtle-notes {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    font-size: 12px;
  }
  .reassure {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 10px 13px;
    border-radius: var(--r-md);
    background: rgba(16, 185, 129, 0.08);
    border: 1px solid rgba(16, 185, 129, 0.24);
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--text-2);
  }
  .reassure :global(svg) {
    color: #34d399;
    flex-shrink: 0;
    margin-top: 1px;
  }
  .info-callout {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 14px 16px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
  }
  .info-callout p { margin-top: 3px; font-size: 12.5px; }
  .pending-box {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
    font-size: 12.5px;
  }
  .pending-head {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text);
  }
  .pending-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    color: var(--text-2);
  }
  .mode-foot {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
  }
  .error {
    color: var(--danger);
    font-size: 13px;
    padding: 9px 12px;
    border-radius: var(--r-md);
    border: 1px solid var(--danger);
  }
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 15px 24px;
    border-top: 1px solid var(--line);
    background: var(--bg);
    border-bottom-left-radius: var(--r-xl);
    border-bottom-right-radius: var(--r-xl);
  }
  .footer-spacer { flex: 1; }
</style>
