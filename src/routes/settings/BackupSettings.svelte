<script lang="ts">
  import { onMount } from "svelte";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { getVersion } from "@tauri-apps/api/app";
  import {
    api,
    type BackupSummary,
    type Diagnostics,
    type ImportOptions,
    type ImportReport,
    type SafetyCopy,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { relativeTime } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA } from "$lib/ja";

  let safety = $state<SafetyCopy[]>([]);
  let exporting = $state(false);
  let exported = $state<BackupSummary | null>(null);
  let preview = $state<BackupSummary | null>(null);
  let importOpts = $state<ImportOptions>({
    settings: true,
    libraries: true,
    history: true,
    trackPrefs: true,
    matches: true,
    indexers: true,
  });
  let importing = $state(false);
  let importReport = $state<ImportReport | null>(null);

  let diag = $state<Diagnostics | null>(null);
  let diagLoading = $state(false);
  let copied = $state(false);
  let showLog = $state(false);
  let version = $state("1.0");

  const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const plural = (n: number, one: string, many = `${one}s`) =>
    `${n.toLocaleString()} ${n === 1 ? one : many}`;

  onMount(() => {
    void loadSafety();
    void loadDiag();
    getVersion()
      .then((v) => (version = v.replace(/\.0$/, "")))
      .catch(() => {});
  });

  async function loadSafety() {
    try {
      safety = await api.backupStatus();
    } catch {
      safety = [];
    }
  }

  async function loadDiag() {
    diagLoading = true;
    try {
      diag = await api.getDiagnostics();
    } catch (e) {
      app.toast(String(e), "error", 6000);
    } finally {
      diagLoading = false;
    }
  }

  async function doExport() {
    const d = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    const path = await save({
      title: "Export Kyomi backup",
      defaultPath: `kyomi-backup-${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}.json`,
      filters: [{ name: "Kyomi JSON Backup", extensions: ["json"] }],
    });
    if (!path) return;
    exporting = true;
    try {
      exported = await api.exportBackup(path);
      app.toast("Secret-redacted backup saved.", "info", 4000);
    } catch (e) {
      app.toast(String(e), "error", 8000);
    } finally {
      exporting = false;
    }
  }

  async function pickImport() {
    const picked = await open({
      multiple: false,
      directory: false,
      title: "Choose a Kyomi or Kura backup",
      filters: [{ name: "JSON Backup", extensions: ["json"] }],
    });
    if (typeof picked !== "string") return;
    importReport = null;
    try {
      const p = await api.previewBackup(picked);
      importOpts = {
        settings: p.settings > 0,
        libraries: p.libraries.length > 0,
        history: p.watched + p.progress > 0,
        trackPrefs: p.trackPrefs > 0,
        matches: p.manualMatches > 0,
        indexers: p.indexers > 0,
      };
      preview = p;
    } catch (e) {
      preview = null;
      app.toast(String(e), "error", 8000);
    }
  }

  const importRows = $derived.by(() => {
    const p = preview;
    if (!p) return [];
    const folders = p.libraries.reduce((n, l) => n + l.folders, 0);
    return [
      {
        key: "settings" as const,
        label: "Preferences",
        count: p.settings,
        detail: `${plural(p.settings, "preference")} — player, languages, watcher…`,
      },
      {
        key: "libraries" as const,
        label: "Libraries & folders",
        count: p.libraries.length,
        detail: p.libraries.length
          ? `${p.libraries.map((l) => l.name).join(", ")} · ${plural(folders, "folder")}`
          : "None in this backup",
      },
      {
        key: "history" as const,
        label: "Watch history & resume points",
        count: p.watched + p.progress,
        detail: `${plural(p.watched, "watched episode")} across ${plural(p.showsWatched, "show")} · ${plural(p.progress, "resume point")}`,
      },
      {
        key: "trackPrefs" as const,
        label: "Per-show audio & subtitles",
        count: p.trackPrefs,
        detail: plural(p.trackPrefs, "show override"),
      },
      {
        key: "matches" as const,
        label: "Fixed matches",
        count: p.manualMatches,
        detail: plural(p.manualMatches, "manual match", "manual matches"),
      },
      {
        key: "indexers" as const,
        label: "RSS & Torznab indexers (API keys redacted)",
        count: p.indexers,
        detail: p.indexers > 0 ? plural(p.indexers, "indexer") : "None in this backup",
      },
    ];
  });

  const anySelected = $derived(importRows.some((r) => r.count > 0 && importOpts[r.key]));

  async function doImport() {
    if (!preview) return;
    importing = true;
    try {
      const optsSnapshot = $state.snapshot(importOpts);
      importReport = await api.importBackup(preview.path, optsSnapshot);
      if (optsSnapshot.settings) await app.loadPrefs();
      if (optsSnapshot.indexers) await app.refreshIndexers();
      await app.refresh();
      preview = null;
      app.toast("Backup imported.", "info", 5000);
      void loadSafety();
    } catch (e) {
      app.toast(String(e), "error", 8000);
    } finally {
      importing = false;
    }
  }

  function reportText(r: ImportReport): string {
    const parts = [
      r.settings && plural(r.settings, "setting"),
      r.librariesAdded && plural(r.librariesAdded, "new library", "new libraries"),
      r.foldersAdded && plural(r.foldersAdded, "folder"),
      r.watchedAdded && plural(r.watchedAdded, "watched episode"),
      r.progressAdded && plural(r.progressAdded, "resume point"),
      r.trackPrefs && plural(r.trackPrefs, "show override"),
      r.matches && plural(r.matches, "fixed match", "fixed matches"),
      r.indexersAdded && plural(r.indexersAdded, "indexer"),
    ].filter(Boolean);
    return parts.length ? parts.join(", ") : "nothing new — this library already had everything";
  }

  async function reveal(path: string) {
    try {
      await revealItemInDir(path);
    } catch (e) {
      app.toast(String(e), "error", 6000);
    }
  }

  async function copyDiag() {
    await loadDiag();
    if (!diag) return;
    try {
      await navigator.clipboard.writeText(diag.report);
    } catch {
      const ta = document.createElement("textarea");
      ta.value = diag.report;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      ta.remove();
    }
    copied = true;
    setTimeout(() => (copied = false), 2200);
  }
</script>

<section class="block" id="set-backup">
  <h2 class="section-title">Backup &amp; Restore <Ja text="バックアップ" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head" id="set-export">
      <h3>Export a secret-redacted backup</h3>
      <p class="faint">
        Saves preferences, library folders, watch history, resume points, fixed matches, and indexer URLs into a compact JSON file. API keys, tokens, and passwords are automatically stripped.
      </p>
    </div>
    <div class="backup-actions">
      <button class="btn btn-primary" onclick={doExport} disabled={exporting} id="backup-export">
        {#if exporting}<span class="spinner"></span>{:else}<Icon name="download" size={15} />{/if}
        Export backup…
      </button>
      {#if exported}
        <span class="backup-done">
          <Icon name="check" size={14} stroke={3} />
          Saved {plural(exported.watched, "watched episode")} to
          <button class="linkish" onclick={() => exported && reveal(exported.path)} title={exported.path}>
            {fileName(exported.path)}
          </button>
        </span>
      {/if}
    </div>

    <div class="opt-divider"></div>

    <div class="opt-head" id="set-import">
      <h3>Restore or migrate from a backup</h3>
      <p class="faint">
        Non-destructively merges a Kyomi (or Kura) JSON backup into this library — watched episodes stay watched and the newer resume point wins.
      </p>
    </div>

    {#if !preview}
      <div class="backup-actions">
        <button class="btn" onclick={pickImport} id="backup-import-pick">
          <Icon name="folder-open" size={15} /> Choose backup file…
        </button>
      </div>
    {:else}
      <div class="backup-preview">
        <div class="bp-head">
          <span class="bp-icon"><Icon name="archive" size={18} /></span>
          <div class="bp-title">
            <strong title={preview.path}>{fileName(preview.path)}</strong>
            <small>Created {relativeTime(preview.createdAt)}{preview.appVersion ? ` · v${preview.appVersion}` : ""}</small>
          </div>
          <button class="btn btn-ghost btn-sm btn-icon" onclick={() => (preview = null)} aria-label="Cancel import">
            <Icon name="x" size={14} />
          </button>
        </div>

        <div class="bp-options">
          {#each importRows as row (row.key)}
            <label class="bp-opt" class:off={row.count === 0}>
              <input
                type="checkbox"
                bind:checked={importOpts[row.key]}
                disabled={row.count === 0}
                id={`backup-opt-${row.key}`}
              />
              <span class="bp-check"><Icon name="check" size={12} stroke={3.5} /></span>
              <span class="bp-text">
                <strong>{row.label}</strong>
                <small>{row.count === 0 ? "Not in this backup" : row.detail}</small>
              </span>
            </label>
          {/each}
        </div>

        <div class="backup-actions">
          <button class="btn btn-primary" onclick={doImport} disabled={importing || !anySelected} id="backup-import-confirm">
            {#if importing}<span class="spinner"></span> Importing…{:else}<Icon name="check" size={15} /> Import selected{/if}
          </button>
          <button class="btn btn-ghost" onclick={() => (preview = null)} disabled={importing}>Cancel</button>
        </div>
      </div>
    {/if}

    {#if importReport}
      <div class="ok-note">
        <Icon name="check" size={15} />
        <span>Imported {reportText(importReport)}.</span>
      </div>
    {/if}
  </div>

  <div class="card settings-card" style="margin-top: 14px;" id="set-safety">
    <div class="opt-head">
      <h3>Automatic safety copies</h3>
      <p class="faint">
        Kyomi automatically maintains secret-redacted backup snapshots so your watch history and folders survive a clean reinstall.
      </p>
    </div>
    <div class="folders">
      {#each safety as s (s.path)}
        <div class="folder">
          <Icon name="file" size={16} />
          <span class="path" title={s.path}>{s.path}</span>
          <span class="badge" class:badge-ok={!!s.modified}>
            {s.modified ? `Updated ${relativeTime(s.modified)}` : "Pending"}
          </span>
          {#if s.modified}
            <button class="btn btn-ghost btn-sm btn-icon" onclick={() => reveal(s.path)} title="Show in folder">
              <Icon name="folder-open" size={14} />
            </button>
          {/if}
        </div>
      {:else}
        <p class="faint" style="margin: 8px 0 0; font-size: 13px;">Checking safety snapshots…</p>
      {/each}
    </div>
  </div>
</section>

<section class="block" id="set-about">
  <h2 class="section-title">About &amp; Diagnostics <Ja text={JA.settings.about} class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="about-hero">
      <div class="brand-badge">興味</div>
      <div>
        <h3 style="margin: 0; display: flex; align-items: center; gap: 8px;">
          Kyomi Desktop
          <span class="badge badge-accent">v{version}</span>
          <span class="badge">GPL-3.0-or-later</span>
        </h3>
        <p class="faint" style="margin: 4px 0 0; font-size: 13px;">
          Local-first Japanese anime immersion suite with qBittorrent integration, portable <code>.ja</code> sidecars, bundled <code>kyomi-player</code>, and 1-click Mobile Wi-Fi sync.
        </p>
      </div>
    </div>

    <div class="opt-divider"></div>

    <div class="opt-head" id="set-diagnostics">
      <h3>System Diagnostics (Secrets Redacted)</h3>
      <p class="faint">
        Copies a clean troubleshooting summary with detected players, library counts, and recent log lines (all API keys and tokens hidden).
      </p>
    </div>

    <div class="backup-actions">
      <button class="btn btn-primary btn-sm" onclick={copyDiag} disabled={diagLoading && !diag} id="diag-copy">
        {#if copied}<Icon name="check" size={14} stroke={3} /> Copied!{:else}<Icon name="copy" size={14} /> Copy diagnostics{/if}
      </button>
      <button class="btn btn-sm" onclick={loadDiag} disabled={diagLoading} id="diag-redetect">
        <Icon name="refresh" size={14} /> Refresh
      </button>
      {#if diag}
        <button class="btn btn-ghost btn-sm" onclick={() => diag && reveal(diag.logPath)} id="diag-open-log">
          <Icon name="folder-open" size={14} /> Open log folder
        </button>
      {/if}
    </div>

    {#if diag?.players}
      <div class="folders">
        {#each diag.players as p (p.kind)}
          <div class="folder">
            <Icon name="check" size={15} />
            <strong style="min-width: 120px; font-size: 13px; color: var(--text);">Kyomi Player</strong>
            <span class="path" title={p.path}>{p.path}</span>
          </div>
        {/each}
      </div>
    {/if}

    <button class="linkish log-toggle" onclick={() => (showLog = !showLog)} id="diag-toggle-log">
      <Icon name={showLog ? "chevron-down" : "chevron-right"} size={14} />
      {showLog ? "Hide" : "Show"} recent log{diag ? ` (${diag.logTail.length} lines)` : ""}
    </button>
    {#if showLog}
      <pre class="log-view">{diag?.logTail.length ? diag.logTail.join("\n") : "Nothing logged yet."}</pre>
    {/if}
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
  .opt-divider { height: 1px; background: var(--line); margin: 20px 0; }
  .backup-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px 14px;
    margin-top: 14px;
  }
  .backup-done {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 13px;
    color: var(--text-2);
  }
  .backup-done :global(svg) { color: var(--ok); }
  .linkish {
    border: 0;
    padding: 0;
    background: none;
    color: var(--neon-violet);
    font: inherit;
    font-weight: 700;
    cursor: pointer;
  }
  .linkish:hover { text-decoration: underline; }
  .backup-preview {
    margin-top: 14px;
    padding: 16px;
    border-radius: var(--r-md);
    background: var(--surface-2);
  }
  .bp-head { display: flex; align-items: center; gap: 12px; }
  .bp-icon {
    width: 36px;
    height: 36px;
    display: grid;
    place-items: center;
    border-radius: 10px;
    background: var(--cta);
    color: var(--on-cta);
    flex: none;
  }
  .bp-title { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .bp-title small { color: var(--text-2); font-size: 12px; }
  .bp-options {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 10px;
    margin-top: 14px;
  }
  .bp-opt {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--r-sm);
    border: 1px solid var(--border-strong);
    background: var(--surface);
    cursor: pointer;
  }
  .bp-opt.off { opacity: 0.45; cursor: not-allowed; }
  .bp-opt input { position: absolute; opacity: 0; pointer-events: none; }
  .bp-check {
    width: 18px;
    height: 18px;
    display: grid;
    place-items: center;
    border-radius: 5px;
    background: var(--surface-3);
    color: transparent;
    flex: none;
    margin-top: 2px;
  }
  .bp-opt:has(input:checked) { border-color: var(--neon-violet); }
  .bp-opt:has(input:checked) .bp-check {
    background: var(--cta);
    color: var(--on-cta);
  }
  .bp-text { display: flex; flex-direction: column; min-width: 0; }
  .bp-text strong { font-size: 13.5px; }
  .bp-text small { color: var(--text-2); font-size: 12px; }
  .ok-note {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 14px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: color-mix(in srgb, var(--ok) 10%, var(--surface-2));
    font-size: 13px;
  }
  .ok-note :global(svg) { color: var(--ok); }
  .folders { display: flex; flex-direction: column; gap: 6px; margin-top: 12px; }
  .folder {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    color: var(--text-2);
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-size: 12.5px;
    font-weight: 600;
  }
  .about-hero { display: flex; align-items: center; gap: 16px; }
  .brand-badge {
    width: 52px;
    height: 52px;
    border-radius: 14px;
    background: linear-gradient(135deg, var(--neon-violet), var(--neon-pink));
    color: #fff;
    font-family: var(--font-jp);
    font-weight: 900;
    font-size: 18px;
    display: grid;
    place-items: center;
    flex: none;
    box-shadow: var(--neon-glow);
  }
  .log-toggle { display: inline-flex; align-items: center; gap: 4px; margin-top: 14px; font-size: 13px; }
  .log-view {
    margin-top: 10px;
    max-height: 300px;
    overflow: auto;
    padding: 12px 14px;
    border-radius: var(--r-sm);
    background: var(--bg);
    color: var(--text-2);
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
