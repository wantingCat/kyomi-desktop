<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, events, type DictionaryInfo, type LocalSubtitleFolderStats } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import {
    AUDIO_LANG_OPTIONS,
    SUB_FALLBACK_OPTIONS,
    SUB_LANG_OPTIONS,
    TRACK_PRESETS,
    describeTrackSummary,
    matchingPresetId,
    type TrackPreset,
  } from "$lib/languages";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA } from "$lib/ja";

  let jimakuKeyInput = $state(app.jimakuApiKey);
  let jimakuSaved = $state(false);
  let syncingLibrarySubs = $state(false);
  let folderStats = $state<Record<string, LocalSubtitleFolderStats>>({});
  let addingSubFolder = $state(false);
  let dictionaries = $state<DictionaryInfo[]>([]);
  let dictBusy = $state(false);
  let dictStatusMsg = $state<string | null>(null);
  let dictPct = $state(0);
  let recordingShortcut = $state(false);
  let shortcutError = $state<string | null>(null);
  let shortcutSaving = $state(false);

  const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta"]);

  function keyEventToShortcut(e: KeyboardEvent): string | null {
    if (MODIFIER_KEYS.has(e.key)) return null;
    const mods: string[] = [];
    if (e.ctrlKey) mods.push("Ctrl");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");

    let key: string | null = null;
    const code = e.code;
    if (/^Key[A-Z]$/.test(code)) {
      key = code.slice(3);
    } else if (/^Digit[0-9]$/.test(code)) {
      key = code.slice(5);
    } else if (/^F([1-9]|1[0-2])$/.test(code)) {
      key = code;
    } else if (code === "Space") {
      key = "Space";
    } else if (
      [
        "Backquote",
        "Minus",
        "Equal",
        "BracketLeft",
        "BracketRight",
        "Semicolon",
        "Quote",
        "Comma",
        "Period",
        "Slash",
        "Insert",
        "Delete",
        "Home",
        "End",
        "PageUp",
        "PageDown",
      ].includes(code)
    ) {
      key = code;
    }
    if (!key) return null;
    const isFunctionKey = /^F([1-9]|1[0-2])$/.test(key);
    if (mods.length === 0 && !isFunctionKey) return null;
    return [...mods, key].join("+");
  }

  async function toggleQuickDictEnabled() {
    if (shortcutSaving) return;
    shortcutSaving = true;
    shortcutError = null;
    const next = !app.quickDict.enabled;
    try {
      await app.setQuickDictShortcut(next, app.quickDict.shortcut);
      app.toast(
        next
          ? `Global Quick Dictionary enabled (${app.quickDict.shortcut}).`
          : "Global Quick Dictionary shortcut disabled.",
        "info",
        3500,
      );
    } catch (err) {
      shortcutError = String(err);
    } finally {
      shortcutSaving = false;
    }
  }

  async function onRecordKeydown(e: KeyboardEvent) {
    if (!recordingShortcut) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      recordingShortcut = false;
      shortcutError = null;
      return;
    }
    if (MODIFIER_KEYS.has(e.key)) return;
    const combo = keyEventToShortcut(e);
    if (!combo) {
      shortcutError = "Include at least one modifier (Ctrl, Alt, or Shift) with a letter, number, Space, or F1–F12.";
      return;
    }
    recordingShortcut = false;
    shortcutSaving = true;
    shortcutError = null;
    try {
      await app.setQuickDictShortcut(true, combo);
      app.toast(`Global dictionary shortcut set to ${combo}.`, "info", 3500);
    } catch (err) {
      shortcutError = String(err);
    } finally {
      shortcutSaving = false;
    }
  }

  async function testQuickDictPopup() {
    try {
      await api.toggleQuickDict();
    } catch (err) {
      app.toast(String(err), "error", 5000);
    }
  }

  $effect(() => {
    jimakuKeyInput = app.jimakuApiKey;
  });

  $effect(() => {
    const folders = app.localSubtitleFolders;
    for (const f of folders) {
      if (!folderStats[f]) {
        api
          .inspectLocalSubtitleFolder(f)
          .then((st) => {
            folderStats = { ...folderStats, [f]: st };
          })
          .catch(() => {});
      }
    }
  });

  async function addLocalSubFolder() {
    if (addingSubFolder) return;
    addingSubFolder = true;
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "Choose a local Japanese subtitle folder",
      });
      if (typeof picked !== "string" || !picked) return;
      const added = await app.addLocalSubtitleFolder(picked);
      if (added) {
        const st = await api.inspectLocalSubtitleFolder(picked).catch(() => null);
        if (st) folderStats = { ...folderStats, [picked]: st };
        app.toast(
          st && st.titleCount > 0
            ? `Added local subtitle folder (${st.titleCount} shows · ${st.fileCount.toLocaleString()} files) — syncing missing episodes in background…`
            : "Added local subtitle folder — checking library episodes in background…",
          "info",
          5500,
        );
      } else {
        app.toast("That subtitle folder is already added.", "info", 3000);
      }
    } finally {
      addingSubFolder = false;
    }
  }

  async function removeLocalSubFolder(path: string) {
    await app.removeLocalSubtitleFolder(path);
    const next = { ...folderStats };
    delete next[path];
    folderStats = next;
    app.toast("Removed local subtitle folder.", "info", 3000);
  }

  const currentTrackPreset = $derived(
    matchingPresetId(app.playback.audioLang, app.playback.subLang, app.playback.subFallback),
  );
  const trackSummary = $derived(
    describeTrackSummary(app.playback.audioLang, app.playback.subLang, app.playback.subFallback),
  );

  onMount(() => {
    let disposed = false;
    let unsub: (() => void) | undefined;

    api
      .listDictionaries()
      .then((list) => {
        if (!disposed) dictionaries = list;
      })
      .catch(() => {});

    events
      .onDictionaryProgress((p) => {
        if (!disposed) {
          dictStatusMsg = p.message;
          dictPct = p.percent;
        }
      })
      .then((u) => {
        if (disposed) u();
        else unsub = u;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unsub?.();
    };
  });

  async function applyTrackPreset(p: TrackPreset) {
    await app.setPlayback("audioLang", p.audio);
    await app.setPlayback("subLang", p.sub);
    await app.setPlayback("subFallback", p.fallback);
  }

  async function saveJimakuKey() {
    const hadKey = Boolean(app.jimakuApiKey);
    await app.setJimakuApiKey(jimakuKeyInput);
    jimakuSaved = true;
    setTimeout(() => (jimakuSaved = false), 2000);
    if (jimakuKeyInput.trim() && !hadKey) {
      app.toast("Jimaku key saved — syncing Japanese sidecar subtitles for your library in the background…", "info", 5000);
    }
  }

  async function syncAllLibrarySubs() {
    if (syncingLibrarySubs) return;
    if (jimakuKeyInput.trim() && jimakuKeyInput.trim() !== app.jimakuApiKey) {
      await app.setJimakuApiKey(jimakuKeyInput);
    }
    syncingLibrarySubs = true;
    try {
      const count = await api.syncLibrarySubtitles();
      app.toast(
        count > 0
          ? `Synced & retimed ${count} Japanese .ja sidecar(s) across your library!`
          : "All library episodes with available Japanese subtitles are already synced.",
        "info",
        5500,
      );
    } catch (e) {
      app.toast(String(e), "error", 6500);
    } finally {
      syncingLibrarySubs = false;
    }
  }

  async function clearJimakuKey() {
    jimakuKeyInput = "";
    await app.setJimakuApiKey("");
    jimakuSaved = true;
    setTimeout(() => (jimakuSaved = false), 2000);
  }

  async function downloadRecommendedDicts() {
    if (dictBusy) return;
    dictBusy = true;
    dictPct = 5;
    dictStatusMsg = "Downloading recommended JMdict + KANJIDIC archives…";
    try {
      const list = await api.downloadRecommendedDictionaries();
      dictionaries = await api.listDictionaries();
      app.toast(`Installed ${list.length} Yomitan dictionaries!`);
      dictStatusMsg = "JMdict + KANJIDIC ready across Kyomi Desktop, Kyomi Player, and Mobile sync!";
      dictPct = 100;
    } catch (e) {
      app.toast(String(e), "error", 8000);
      dictStatusMsg = `Error: ${e}`;
    } finally {
      dictBusy = false;
    }
  }

  async function importYomitanZip() {
    const picked = await open({
      multiple: false,
      directory: false,
      title: "Select a Yomitan .zip dictionary",
      filters: [{ name: "Yomitan Dictionary", extensions: ["zip"] }],
    });
    if (typeof picked !== "string" || !picked) return;
    dictBusy = true;
    dictStatusMsg = "Importing Yomitan dictionary archive…";
    try {
      const info = await api.importYomitanDictionary(picked);
      dictionaries = await api.listDictionaries();
      app.toast(
        `Imported ${info.title} (${info.termCount.toLocaleString()} terms, ${info.kanjiCount.toLocaleString()} kanji)`,
      );
      dictStatusMsg = null;
    } catch (e) {
      app.toast(String(e), "error", 8000);
      dictStatusMsg = `Import error: ${e}`;
    } finally {
      dictBusy = false;
    }
  }

  async function deleteDictionary(id: number, title: string) {
    try {
      await api.removeDictionary(id);
      dictionaries = await api.listDictionaries();
      app.toast(`Removed ${title}`);
    } catch (e) {
      app.toast(String(e), "error");
    }
  }
</script>

<section class="block" id="set-local-subs">
  <h2 class="section-title">Local Subtitle Folders <Ja text="ローカル字幕" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
        <h3>Offline Japanese Subtitle Archive (Read-Only)</h3>
        <button class="btn btn-primary btn-sm" onclick={addLocalSubFolder} disabled={addingSubFolder} id="btn-add-local-sub-folder">
          <Icon name="folder-plus" size={14} /> Add Subtitle Folder
        </button>
      </div>
      <p class="faint">
        Point Kyomi at your own Japanese subtitle pack (one folder per anime). Kyomi never edits your archive — it copies matching episodes as portable <code>.ja</code> sidecars next to your videos and auto-retimes them to fit your release.
      </p>
    </div>

    <div class="cascade-strip" aria-label="Japanese subtitle priority order">
      <span class="cascade-step"><strong>1</strong> Inbuilt MKV JP</span>
      <span class="cascade-arrow">→</span>
      <span class="cascade-step"><strong>2</strong> Sidecar next to file</span>
      <span class="cascade-arrow">→</span>
      <span class="cascade-step active"><strong>3</strong> Local Folder</span>
      <span class="cascade-arrow">→</span>
      <span class="cascade-step"><strong>4</strong> Jimaku</span>
    </div>

    {#if app.localSubtitleFolders.length > 0}
      <div class="local-folders">
        {#each app.localSubtitleFolders as folder (folder)}
          {@const st = folderStats[folder]}
          <div class="local-folder-row" class:offline={st && !st.exists}>
            <Icon name="folder" size={16} />
            <div class="local-folder-meta">
              <span class="local-folder-path" title={folder}>{folder}</span>
              <small class="faint">
                {#if !st}
                  Inspecting folder…
                {:else if !st.exists}
                  Folder not found on disk
                {:else}
                  {st.titleCount.toLocaleString()} shows · {st.fileCount.toLocaleString()} subtitle files
                {/if}
              </small>
            </div>
            <button
              class="btn btn-ghost btn-sm btn-icon"
              onclick={() => removeLocalSubFolder(folder)}
              title="Remove local subtitle folder"
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        {/each}
      </div>
      <div class="local-folder-actions">
        <button class="btn btn-sm" onclick={syncAllLibrarySubs} disabled={syncingLibrarySubs} id="sync-local-subs-now">
          {#if syncingLibrarySubs}<span class="spinner"></span> Syncing…{:else}<Icon name="refresh" size={13} /> Sync Library Now{/if}
        </button>
      </div>
    {:else}
      <p class="faint" style="margin: 12px 0 0; font-size: 12.5px;">
        No local subtitle folders added yet. Optional — if skipped, Kyomi checks embedded MKV tracks, sidecars next to videos, and Jimaku.
      </p>
    {/if}
  </div>
</section>

<section class="block" id="set-jimaku">
  <h2 class="section-title">Jimaku Portable Sidecar Pipeline <Ja text={JA.settings.subtitles} class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head">
      <h3>Jimaku.cc API Key &amp; Portable <code>.ja</code> Sidecars</h3>
      <p class="faint">
        Kyomi downloads Japanese subtitles from Jimaku, runs pure-Rust MKV EBML Alass retiming against embedded reference tracks, saves portable <code>Episode.ja.srt</code> / <code>.ja.ass</code> sidecars right next to your <code>.mkv</code> files, and archives untouched originals in <code>sub_originals/</code>.
      </p>
    </div>

    <div class="field">
      <div class="key-row">
        <input
          id="pref-jimaku-key"
          type="password"
          class="input key-input"
          placeholder="Enter Jimaku.cc API key…"
          bind:value={jimakuKeyInput}
          onblur={saveJimakuKey}
        />
        <button class="btn btn-sm" onclick={saveJimakuKey} id="save-jimaku-key">
          {jimakuSaved ? "Saved" : "Save key"}
        </button>
        {#if app.jimakuApiKey}
          <button class="btn btn-primary btn-sm" onclick={syncAllLibrarySubs} disabled={syncingLibrarySubs} id="sync-jimaku-library">
            {#if syncingLibrarySubs}<span class="spinner"></span> Syncing…{:else}<Icon name="refresh" size={13} /> Sync Library Now{/if}
          </button>
          <button class="btn btn-ghost btn-sm" onclick={clearJimakuKey} id="clear-jimaku-key">Clear</button>
        {/if}
      </div>
      <small class="faint">
        Generate a free personal API key on your
        <a
          href="https://jimaku.cc/account"
          target="_blank"
          rel="noreferrer"
          onclick={(e) => { e.preventDefault(); openUrl("https://jimaku.cc/account"); }}
        >jimaku.cc account page</a>.
      </small>
    </div>

    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Hands-free folder watcher Jimaku auto-sync &amp; airing retries</strong>
          <small>Automatically fetch matching <code>.ja</code> sidecars whenever new episodes land in your library, and retry delayed airing episodes every 30m (first 24h) then every 6h (up to 3 days).</small>
        </div>
        <button
          class="switch"
          class:on={app.jimakuAutoSync}
          role="switch"
          aria-checked={app.jimakuAutoSync}
          aria-label="Hands-free Jimaku auto-sync"
          onclick={() => app.setJimakuAutoSync(!app.jimakuAutoSync)}
          id="pref-jimaku-autosync"
        ><span></span></button>
      </div>
      <div class="row">
        <div class="row-text">
          <strong>Automatic Alass-style DP subtitle retiming</strong>
          <small>Align Japanese subtitle cues to your video's embedded dialogue track (handling OP/ED &amp; commercial-break shifts) while preserving <code>.ass</code> styling.</small>
        </div>
        <button
          class="switch"
          class:on={app.jimakuAutoRetime}
          role="switch"
          aria-checked={app.jimakuAutoRetime}
          aria-label="Automatic Subtitle Retiming"
          onclick={() => app.setJimakuAutoRetime(!app.jimakuAutoRetime)}
          id="pref-jimaku-retime"
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-yomitan">
  <h2 class="section-title">Shared Yomitan Dictionaries <Ja text="辞書" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head">
      <h3>Unified Dictionary Store (Desktop + Kyomi Player + Mobile Sync)</h3>
      <p class="faint">
        Dictionaries imported here power instant Yomitan hover lookups in <strong>Kyomi Player</strong> (including pitch accent &amp; kanji breakdowns) and can be sent in 1 click to Kyomi Mobile.
      </p>
    </div>

    <div class="dict-actions">
      <button class="btn btn-primary" onclick={downloadRecommendedDicts} disabled={dictBusy} id="btn-download-yomitan">
        {#if dictBusy}
          <span class="spinner"></span> Working…
        {:else}
          <Icon name="download" size={15} /> 1-Click Download JMdict + KANJIDIC
        {/if}
      </button>
      <button class="btn" onclick={importYomitanZip} disabled={dictBusy} id="btn-import-yomitan">
        <Icon name="folder-open" size={15} /> Import Yomitan .zip…
      </button>
    </div>

    {#if dictStatusMsg}
      <div class="dict-status">
        <span>{dictStatusMsg}</span>
        {#if dictBusy && dictPct > 0}
          <div class="progress neon-progress" style="height: 4px; margin-top: 6px;">
            <span style:width={`${dictPct}%`}></span>
          </div>
        {/if}
      </div>
    {/if}

    {#if dictionaries.length > 0}
      <div class="rows" style="margin-top: 14px;">
        {#each dictionaries as d (d.id)}
          <div class="row">
            <div class="row-text">
              <strong>{d.title} <span class="badge badge-ok" style="margin-left: 6px;">v{d.revision}</span></strong>
              <small>
                {d.termCount.toLocaleString()} terms · {d.kanjiCount.toLocaleString()} kanji · {d.metaCount.toLocaleString()} pitch/freq entries
              </small>
            </div>
            <button class="btn btn-ghost btn-sm btn-danger" onclick={() => deleteDictionary(d.id, d.title)}>
              Remove
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</section>

<section class="block" id="set-quick-dict">
  <h2 class="section-title">Global Quick Dictionary Popup <Ja text="クイック辞書" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="opt-head">
      <h3>System-Wide Japanese Lookup Hotkey</h3>
      <p class="faint">
        Press your global shortcut from any app — even while Kyomi is minimized to the system tray — to open a compact Japanese dictionary popup in the corner of your screen with the search box ready for typing.
      </p>
    </div>

    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Enable global dictionary shortcut</strong>
          <small>Uses your shared Yomitan dictionaries above (supports both Windows Japanese IME and Romaji typing).</small>
        </div>
        <button
          class="switch"
          class:on={app.quickDict.enabled}
          role="switch"
          aria-checked={app.quickDict.enabled}
          aria-label="Enable global dictionary shortcut"
          disabled={shortcutSaving}
          onclick={toggleQuickDictEnabled}
          id="pref-quick-dict-enabled"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Global hotkey</strong>
          <small>Click the shortcut box and press your preferred key combination (e.g. Alt+Shift+D or Ctrl+Shift+Space).</small>
        </div>
        <div class="hotkey-controls">
          <button
            type="button"
            class="hotkey-recorder"
            class:recording={recordingShortcut}
            disabled={shortcutSaving}
            onclick={() => {
              recordingShortcut = !recordingShortcut;
              shortcutError = null;
            }}
            onkeydown={onRecordKeydown}
            onblur={() => (recordingShortcut = false)}
            id="pref-quick-dict-shortcut"
          >
            {#if recordingShortcut}
              Press shortcut… (Esc)
            {:else}
              <kbd>{app.quickDict.shortcut}</kbd>
            {/if}
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-sm"
            onclick={testQuickDictPopup}
            id="btn-test-quick-dict"
          >
            <Icon name="search" size={13} /> Test Popup
          </button>
        </div>
      </div>

      {#if shortcutError}
        <div class="hotkey-err" role="alert">
          <Icon name="alert" size={14} />
          <span>{shortcutError}</span>
        </div>
      {/if}

      <div class="row">
        <div class="row-text">
          <strong>Popup screen corner</strong>
          <small>Which right-hand corner of your active monitor the popup appears in.</small>
        </div>
        <div class="seg-group" role="radiogroup" aria-label="Popup screen corner">
          <button
            type="button"
            class="seg-btn"
            class:active={app.quickDict.corner === "bottom-right"}
            role="radio"
            aria-checked={app.quickDict.corner === "bottom-right"}
            onclick={() => app.setQuickDictCorner("bottom-right")}
          >
            Bottom-right
          </button>
          <button
            type="button"
            class="seg-btn"
            class:active={app.quickDict.corner === "top-right"}
            role="radio"
            aria-checked={app.quickDict.corner === "top-right"}
            onclick={() => app.setQuickDictCorner("top-right")}
          >
            Top-right
          </button>
        </div>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Hide when clicking outside</strong>
          <small>Automatically dismiss the popup when you focus another window (protected while typing with Japanese IME).</small>
        </div>
        <button
          class="switch"
          class:on={app.quickDict.hideOnBlur}
          role="switch"
          aria-checked={app.quickDict.hideOnBlur}
          aria-label="Hide when clicking outside"
          onclick={() => app.setQuickDictHideOnBlur(!app.quickDict.hideOnBlur)}
          id="pref-quick-dict-blur"
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-tracks">
  <h2 class="section-title">Default Audio &amp; Subtitle Languages <Ja text="音声・字幕" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="presets-grid" role="radiogroup" aria-label="Audio and subtitle presets">
      {#each TRACK_PRESETS as p (p.id)}
        <button
          class="preset-card"
          class:on={currentTrackPreset === p.id}
          role="radio"
          aria-checked={currentTrackPreset === p.id}
          onclick={() => applyTrackPreset(p)}
          id={`track-preset-${p.id}`}
        >
          <strong>
            {p.name}
            {#if p.id === "jp-jp-en"}<span class="rec">Immersion</span>{/if}
          </strong>
          <small>{p.blurb}</small>
        </button>
      {/each}
    </div>

    <div class="track-fields">
      <div class="field">
        <label for="pref-audio-lang">Preferred audio</label>
        <select
          id="pref-audio-lang"
          class="input select"
          value={app.playback.audioLang}
          onchange={(e) => app.setPlayback("audioLang", e.currentTarget.value)}
        >
          {#each AUDIO_LANG_OPTIONS as opt}
            <option value={opt.value}>{opt.label}</option>
          {/each}
        </select>
      </div>
      <div class="field">
        <label for="pref-sub-lang">Primary subtitles</label>
        <select
          id="pref-sub-lang"
          class="input select"
          value={app.playback.subLang}
          onchange={(e) => app.setPlayback("subLang", e.currentTarget.value)}
        >
          {#each SUB_LANG_OPTIONS as opt}
            <option value={opt.value}>{opt.label}</option>
          {/each}
        </select>
      </div>
      <div class="field" class:disabled={app.playback.subLang === "off"}>
        <label for="pref-sub-fallback">Fallback subtitles</label>
        <select
          id="pref-sub-fallback"
          class="input select"
          disabled={app.playback.subLang === "off"}
          value={app.playback.subFallback}
          onchange={(e) => app.setPlayback("subFallback", e.currentTarget.value)}
        >
          {#each SUB_FALLBACK_OPTIONS as opt}
            <option value={opt.value}>{opt.label}</option>
          {/each}
        </select>
      </div>
    </div>

    <div class="summary-pill">
      <Icon name="languages" size={14} />
      <span>Active priority: <strong>{trackSummary}</strong></span>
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
  .cascade-strip {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: 14px;
    padding: 9px 12px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
    font-size: 12px;
    color: var(--text-2);
  }
  .cascade-step {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.04);
  }
  .cascade-step strong { color: var(--neon-violet); }
  .cascade-step.active {
    background: color-mix(in srgb, var(--neon-violet) 18%, transparent);
    color: var(--text);
    border: 1px solid color-mix(in srgb, var(--neon-violet) 45%, transparent);
  }
  .cascade-arrow { color: var(--text-3, #7e84a3); font-weight: 700; }
  .local-folders { display: flex; flex-direction: column; gap: 8px; margin-top: 14px; }
  .local-folder-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
  }
  .local-folder-row.offline { border-color: color-mix(in srgb, var(--warn, #fbbf24) 45%, transparent); }
  .local-folder-meta { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .local-folder-path {
    font-family: var(--font-mono);
    font-size: 12.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .local-folder-actions { display: flex; justify-content: flex-end; margin-top: 12px; }
  .field { display: flex; flex-direction: column; gap: 6px; margin-top: 14px; }
  .field label { font-size: 12.5px; font-weight: 600; color: var(--text-2); }
  .field.disabled { opacity: 0.45; pointer-events: none; }
  .key-row { display: flex; gap: 8px; align-items: center; max-width: 540px; }
  .key-input { flex: 1; min-width: 0; font-family: var(--font-mono); }
  .field a { color: var(--neon-violet); text-decoration: underline; }
  .dict-actions { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; margin-top: 16px; }
  .dict-status {
    margin-top: 12px;
    padding: 10px 12px;
    border-radius: var(--r-sm);
    background: var(--surface-2);
    font-size: 12.5px;
    color: var(--ok);
    font-weight: 600;
  }
  .presets-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
    gap: 10px;
  }
  .preset-card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 13px 14px;
    border-radius: var(--r-md);
    border: 1px solid transparent;
    background: var(--surface-2);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease);
  }
  .preset-card:hover { background: var(--surface-3); }
  .preset-card.on {
    background: color-mix(in srgb, var(--neon-violet) 14%, var(--surface-2));
    box-shadow: 0 0 0 1.5px var(--neon-violet), var(--neon-glow);
  }
  .preset-card strong { display: flex; align-items: center; gap: 8px; font-size: 14px; }
  .preset-card small { color: var(--text-2); font-size: 12px; line-height: 1.4; }
  .rec {
    padding: 1px 7px;
    border-radius: 99px;
    background: var(--surface-3);
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
  }
  .track-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
    gap: 14px;
    margin-top: 16px;
    padding-top: 16px;
    border-top: 1px solid var(--line);
  }
  .track-fields .field { margin-top: 0; }
  .summary-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin-top: 16px;
    padding: 7px 13px;
    border-radius: 99px;
    background: var(--surface-2);
    font-size: 12.5px;
    color: var(--text-2);
  }
  .summary-pill strong { color: var(--neon-violet); }
  .rows { display: flex; flex-direction: column; margin-top: 14px; }
  .row {
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }
  .rows .row:first-child { border-top: none; }
  .row-text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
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
  .hotkey-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
  .hotkey-recorder {
    min-width: 148px;
    height: 34px;
    padding: 0 12px;
    border-radius: var(--r-sm);
    border: 1px solid var(--line);
    background: var(--surface-2);
    color: var(--text);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: border-color var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
  }
  .hotkey-recorder:hover {
    border-color: color-mix(in srgb, var(--neon-violet) 60%, var(--line));
    background: var(--surface-3);
  }
  .hotkey-recorder.recording {
    border-color: var(--neon-violet);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--neon-violet) 26%, transparent);
    color: var(--neon-violet);
  }
  .hotkey-recorder kbd {
    font-family: var(--font-mono);
    font-size: 12px;
    letter-spacing: 0.02em;
  }
  .hotkey-err {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    margin-bottom: 6px;
    border-radius: var(--r-sm);
    background: rgba(251, 113, 133, 0.12);
    border: 1px solid rgba(251, 113, 133, 0.35);
    color: #fda4af;
    font-size: 12px;
  }
  .seg-group {
    display: inline-flex;
    padding: 3px;
    border-radius: var(--r-sm);
    background: var(--surface-2);
    border: 1px solid var(--line);
    gap: 2px;
    flex: none;
  }
  .seg-btn {
    border: 0;
    padding: 5px 11px;
    border-radius: 6px;
    background: transparent;
    color: var(--text-2);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease), color var(--t-fast) var(--ease);
  }
  .seg-btn:hover {
    color: var(--text);
  }
  .seg-btn.active {
    background: color-mix(in srgb, var(--neon-violet) 24%, var(--surface-3));
    color: #ffffff;
  }
</style>
