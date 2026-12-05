<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { getVersion } from "@tauri-apps/api/app";
  import { api, type DetectedPlayer, type Library } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { updater } from "$lib/updater.svelte";
  import { changelogModal } from "$lib/changelogModal.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import NewLibraryForm from "$lib/components/NewLibraryForm.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA } from "$lib/ja";

  let showNew = $state(false);
  let renaming = $state<number | null>(null);
  let renameValue = $state("");
  let confirmDelete = $state<number | null>(null);
  let rebuilding = $state(false);
  let rebuildMsg = $state<string | null>(null);
  let detected = $state<DetectedPlayer[]>([]);
  let version = $state("1.0");
  let threshold = $state(app.playback.threshold);

  $effect(() => {
    threshold = app.playback.threshold;
  });

  onMount(() => {
    void (async () => {
      try {
        detected = await api.detectPlayers();
      } catch {
        detected = [];
      }
      try {
        version = (await getVersion()).replace(/\.0$/, "");
      } catch {
        version = "1.0";
      }
    })();
  });

  const kyomiPlayerFound = $derived(detected.find((d) => d.kind === "kyomi") ?? null);

  async function addFolder(lib: Library) {
    const picked = await open({ directory: true, multiple: true, title: `Add folders to ${lib.name}` });
    if (!picked) return;
    for (const p of Array.isArray(picked) ? picked : [picked]) await api.addFolder(lib.id, p);
    await app.refresh();
    await app.scan(lib.id);
  }

  async function removeFolder(folderId: number) {
    await api.removeFolder(folderId);
    await app.refresh();
  }

  function startRename(lib: Library) {
    renaming = lib.id;
    renameValue = lib.name;
  }

  async function saveRename(lib: Library) {
    if (renameValue.trim() && renameValue.trim() !== lib.name) {
      await api.renameLibrary(lib.id, renameValue.trim());
    }
    renaming = null;
    await app.refresh();
  }

  async function del(lib: Library) {
    await api.deleteLibrary(lib.id);
    confirmDelete = null;
    await app.refresh();
  }

  async function triggerRebuild() {
    if (rebuilding || app.scanning) return;
    rebuilding = true;
    rebuildMsg = "Refreshing cached metadata and starting library scan…";
    try {
      await api.rebuildMetadata();
      app.toast("Library metadata rebuild initiated.", "info", 5000);
      rebuildMsg = "Scan running in background. Watch history and resume points are preserved.";
      setTimeout(() => (rebuildMsg = null), 8000);
    } catch (e) {
      app.toast(String(e), "error", 8000);
      rebuildMsg = `Error: ${e}`;
    } finally {
      rebuilding = false;
    }
  }
</script>

<section class="block" id="set-libraries">
  <div class="block-head">
    <h2 class="section-title">Libraries &amp; Folders <Ja text={JA.settings.library} class="ja-sub" /></h2>
    {#if !showNew}
      <button class="btn btn-primary btn-sm" onclick={() => (showNew = true)} id="settings-new-library">
        <Icon name="plus" size={14} /> New library
      </button>
    {/if}
  </div>

  {#if showNew}
    <div class="card settings-card">
      <div class="new-head">
        <h3>New anime library</h3>
        <button class="btn btn-ghost btn-sm btn-icon" onclick={() => (showNew = false)} aria-label="Cancel">
          <Icon name="x" size={14} />
        </button>
      </div>
      <NewLibraryForm compact oncreated={() => (showNew = false)} />
    </div>
  {/if}

  {#each app.libraries as lib (lib.id)}
    <div class="card settings-card lib-card">
      <div class="lib-head">
        <div class="lib-icon"><Icon name="library" size={20} /></div>
        <div class="lib-title">
          {#if renaming === lib.id}
            <!-- svelte-ignore a11y_autofocus -->
            <input
              class="input rename"
              bind:value={renameValue}
              autofocus
              onkeydown={(e) => {
                if (e.key === "Enter") saveRename(lib);
                if (e.key === "Escape") renaming = null;
              }}
              onblur={() => saveRename(lib)}
            />
          {:else}
            <h3>{lib.name}</h3>
          {/if}
          <span class="faint">Anime · {lib.mediaCount} titles · {lib.fileCount} files</span>
        </div>
        <div class="lib-actions">
          <button class="btn btn-sm" onclick={() => app.scan(lib.id)} disabled={app.scanning} id={`lib-scan-${lib.id}`}>
            <Icon name="refresh" size={14} /> Rescan
          </button>
          <button class="btn btn-ghost btn-sm btn-icon" onclick={() => startRename(lib)} title="Rename">
            <Icon name="edit" size={14} />
          </button>
          {#if confirmDelete === lib.id}
            <button class="btn btn-sm btn-danger" onclick={() => del(lib)}>Remove library?</button>
            <button class="btn btn-ghost btn-sm" onclick={() => (confirmDelete = null)}>Cancel</button>
          {:else}
            <button class="btn btn-ghost btn-sm btn-icon btn-danger" onclick={() => (confirmDelete = lib.id)} title="Remove library">
              <Icon name="trash" size={14} />
            </button>
          {/if}
        </div>
      </div>

      <div class="folders">
        {#each lib.folders as f (f.id)}
          <div class="folder" class:offline={!f.exists}>
            <Icon name="folder" size={16} />
            <span class="path" title={f.path}>{f.path}</span>
            {#if !f.exists}<span class="badge badge-warn">Not found</span>{/if}
            <button class="btn btn-ghost btn-sm btn-icon" onclick={() => removeFolder(f.id)} title="Remove folder">
              <Icon name="x" size={14} />
            </button>
          </div>
        {/each}
        <button class="add-folder" onclick={() => addFolder(lib)} id={`lib-add-folder-${lib.id}`}>
          <Icon name="plus" size={14} /> Add folder
        </button>
      </div>
    </div>
  {:else}
    {#if !showNew}
      <div class="card settings-card">
        <p class="muted" style="margin: 0;">No libraries yet. Add a local anime folder above — qBittorrent downloads and portable <code>.ja</code> sidecars will land directly inside it.</p>
      </div>
    {/if}
  {/each}

  <div class="card settings-card">
    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Live folder watcher (Auto-import &amp; sidecar sync)</strong>
          <small>Automatically detect completed qBittorrent downloads and new video files (ignoring <code>.!qB</code> partials) and match them to AniList.</small>
        </div>
        <button
          class="switch"
          class:on={app.folderWatcher}
          role="switch"
          aria-checked={app.folderWatcher}
          aria-label="Live folder watcher"
          onclick={() => app.setFolderWatcher(!app.folderWatcher)}
          id="pref-folder-watcher"
        ><span></span></button>
      </div>
      <div class="row" id="set-rebuild">
        <div class="row-text">
          <strong>Rebuild metadata &amp; artwork</strong>
          <small>Re-fetches AniList metadata, ClearLogos, and episode guides while keeping all watch history and vocabulary intact.</small>
          {#if rebuildMsg}<span class="ok-inline">{rebuildMsg}</span>{/if}
        </div>
        <button class="btn btn-sm" onclick={triggerRebuild} disabled={rebuilding || app.scanning} id="btn-rebuild-metadata">
          {#if rebuilding || app.scanning}<span class="spinner"></span> Rebuilding…{:else}<Icon name="refresh" size={14} /> Rebuild{/if}
        </button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-player">
  <h2 class="section-title">Kyomi Player &amp; Playback <Ja text={JA.settings.playback} class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
        <h3>Kyomi Player (Bundled)</h3>
        <span class="badge" class:badge-ok={!!kyomiPlayerFound} class:badge-warn={!kyomiPlayerFound}>
          {kyomiPlayerFound ? "Bundled · Ready" : "Not Found"}
        </span>
      </div>
      <p class="faint">
        Tokyo Night Memento fork with dual-channel IPC: playback progress, AniSkip &amp; Next Episode HUD on Channel 1, and MeCab + Yomitan hover lookups + live Vocabulary Bank tracking on Channel 2.
      </p>
    </div>

    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Mark as watched at <span class="pct">{threshold}%</span></strong>
          <small>Counts an episode as watched once playback passes this point.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="50"
          max="100"
          step="5"
          bind:value={threshold}
          onchange={() => app.setPlayback("threshold", threshold)}
          style:--fill={`${((threshold - 50) / 50) * 100}%`}
          id="pref-threshold"
          aria-label="Mark as watched at"
        />
      </div>
      <div class="row">
        <div class="row-text">
          <strong>Resume where I left off</strong>
          <small>Continue episodes from your last saved timestamp.</small>
        </div>
        <button
          class="switch"
          class:on={app.playback.resume}
          role="switch"
          aria-checked={app.playback.resume}
          aria-label="Resume where I left off"
          onclick={() => app.setPlayback("resume", !app.playback.resume)}
          id="pref-resume"
        ><span></span></button>
      </div>
      <div class="row">
        <div class="row-text">
          <strong>Autoplay next episode</strong>
          <small>Advance to the next local episode automatically when an episode finishes (or via the Next Episode HUD button).</small>
        </div>
        <button
          class="switch"
          class:on={app.playback.autoplay}
          role="switch"
          aria-checked={app.playback.autoplay}
          aria-label="Autoplay next episode"
          onclick={() => app.setPlayback("autoplay", !app.playback.autoplay)}
          id="pref-autoplay"
        ><span></span></button>
      </div>
      <div class="row">
        <div class="row-text">
          <strong>Instant launch (Pre-warm Kyomi Player while browsing)</strong>
          <small>Keeps one hidden idle player process ready (~110 MB RAM) so clicking Play opens immediately; automatically released when minimized to the tray.</small>
        </div>
        <button
          class="switch"
          class:on={app.playback.prewarm}
          role="switch"
          aria-checked={app.playback.prewarm}
          aria-label="Instant launch pre-warm"
          onclick={() => app.setPlayback("prewarm", !app.playback.prewarm)}
          id="pref-prewarm"
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-appearance">
  <h2 class="section-title">Appearance &amp; Behavior <Ja text={JA.settings.appearance} class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="rows">
      <div class="row" id="set-japanese-accents">
        <div class="row-text">
          <strong>Japanese accents <span class="ja-sub" lang="ja">{JA.settings.japaneseAccents}</span></strong>
          <small>Show native Japanese titles, episode counters, and kanji accents throughout Kyomi.</small>
        </div>
        <button
          class="switch"
          class:on={app.japaneseAccents}
          role="switch"
          aria-checked={app.japaneseAccents}
          aria-label="Japanese accents"
          onclick={() => app.setJapaneseAccents(!app.japaneseAccents)}
          id="pref-japanese-accents"
        ><span></span></button>
      </div>
      <div class="row" id="set-seasons">
        <div class="row-text">
          <strong>Group multi-season franchises</strong>
          <small>Combine sequels, movies, and OVAs into one library card with season tabs on the anime page.</small>
        </div>
        <button
          class="switch"
          class:on={app.groupSeasons}
          role="switch"
          aria-checked={app.groupSeasons}
          aria-label="Group multi-season franchises"
          onclick={() => app.setGroupSeasons(!app.groupSeasons)}
          id="pref-group-seasons"
        ><span></span></button>
      </div>
      <div class="row">
        <div class="row-text">
          <strong>Keep Kyomi running in the System Tray</strong>
          <small>Minimize to the Windows tray on close so airing RSS subscriptions and delayed Jimaku subtitle retries keep running quietly.</small>
        </div>
        <button
          class="switch"
          class:on={app.minimizeToTray}
          role="switch"
          aria-checked={app.minimizeToTray}
          aria-label="Keep Kyomi running in the System Tray"
          onclick={() => app.setMinimizeToTray(!app.minimizeToTray)}
          id="pref-minimize-to-tray"
        ><span></span></button>
      </div>
      <div class="row">
        <div class="row-text">
          <strong>Airing, downloader &amp; Jimaku notifications</strong>
          <small>Desktop &amp; in-app alerts when RSS episodes queue or `.ja` sidecar subtitles arrive.</small>
        </div>
        <button
          class="switch"
          class:on={app.airingNotifications}
          role="switch"
          aria-checked={app.airingNotifications}
          aria-label="Airing and Jimaku notifications"
          onclick={() => app.setAiringNotifications(!app.airingNotifications)}
          id="pref-airing-notify"
        ><span></span></button>
      </div>
      <div class="row" id="set-updates">
        <div class="row-text">
          <strong>Automatic update checks · v{version}</strong>
          <small>
            {#if updater.status === "checking"}Checking GitHub releases…
            {:else if updater.status === "none"}You're on the latest version.
            {:else if updater.status === "available"}v{updater.version} is available.
            {:else}Check for new Kyomi releases automatically on startup.{/if}
          </small>
        </div>
        <div class="row-actions">
          <button class="btn btn-ghost btn-sm" onclick={() => app.openOnboardingGuide()} id="reopen-setup-guide">
            <Icon name="torii" size={14} /> Setup Guide
          </button>
          <button class="btn btn-ghost btn-sm" onclick={() => changelogModal.open()} id="view-changelog">
            <Icon name="sparkles" size={14} /> What's New
          </button>
          <button
            class="btn btn-sm"
            onclick={() => ((updater.dismissed = false), updater.check({ silent: false }))}
            disabled={updater.status === "checking" || updater.status === "downloading"}
            id="update-check"
          >
            <Icon name="refresh" size={14} /> Check
          </button>
          <button
            class="switch"
            class:on={app.autoUpdate}
            role="switch"
            aria-checked={app.autoUpdate}
            aria-label="Check for updates automatically"
            onclick={() => app.setAutoUpdate(!app.autoUpdate)}
            id="pref-auto-update"
          ><span></span></button>
        </div>
      </div>
    </div>
  </div>
</section>

<style>
  .block { margin-bottom: 34px; }
  .block-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 14px;
  }
  .block-head .section-title { margin: 0; }
  .settings-card {
    padding: 20px;
    margin-bottom: 14px;
    background: var(--surface);
    border-radius: var(--r-md);
    box-shadow: var(--shadow-sm);
  }
  .new-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 14px;
  }
  .new-head h3 { font-size: 16px; margin: 0; }
  .lib-head {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
  }
  .lib-icon {
    width: 42px;
    height: 42px;
    display: grid;
    place-items: center;
    border-radius: var(--r-md);
    background: var(--cta);
    color: var(--on-cta);
    flex: none;
  }
  .lib-title { flex: 1; min-width: 180px; }
  .lib-title h3 { font-size: 16.5px; margin: 0; }
  .lib-title .faint { font-size: 12.5px; }
  .rename { height: 32px; width: 240px; }
  .lib-actions { display: flex; gap: 6px; align-items: center; }
  .folders {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 14px;
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 8px 7px 12px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    color: var(--text-3);
  }
  .folder.offline { border-left: 4px solid var(--amber); }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
  }
  .add-folder {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 36px;
    padding: 0 12px;
    border-radius: var(--r-md);
    border: 1px dashed var(--border-strong);
    background: transparent;
    color: var(--text-2);
    font-size: 13.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .add-folder:hover { border-color: var(--neon-violet); color: var(--neon-violet); }
  .opt-head h3 { font-size: 16.5px; margin: 0; }
  .opt-head p { margin: 4px 0 0; font-size: 13px; }
  .rows { display: flex; flex-direction: column; margin-top: 8px; }
  .row {
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }
  .rows .row:first-child { border-top: none; padding-top: 6px; }
  .row-text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .row-text strong { font-size: 14.5px; font-weight: 600; }
  .row-text small { color: var(--text-2); font-size: 12.5px; line-height: 1.45; }
  .row-actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
  .ok-inline { color: var(--ok); font-size: 12px; font-weight: 600; margin-top: 4px; }
  .pct { color: var(--neon-violet); }
  .slider {
    -webkit-appearance: none;
    appearance: none;
    width: 200px;
    height: 6px;
    border-radius: 99px;
    background: linear-gradient(to right, var(--neon-violet) 0%, var(--neon-pink) var(--fill), var(--surface-3) var(--fill));
    cursor: pointer;
  }
  .slider::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #fff;
    box-shadow: var(--neon-glow);
  }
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
</style>
