<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, events, type DictionaryInfo } from "$lib/api";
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
  let dictionaries = $state<DictionaryInfo[]>([]);
  let dictBusy = $state(false);
  let dictStatusMsg = $state<string | null>(null);
  let dictPct = $state(0);

  $effect(() => {
    jimakuKeyInput = app.jimakuApiKey;
  });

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
          : "All library episodes with available Jimaku subtitles are already synced.",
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
</style>
