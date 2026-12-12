<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import {
    api,
    events,
    type AnkiStatus,
    type FfmpegProgressPayload,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { CARD_STYLE_DESCRIPTIONS, type StudyCardStyle } from "$lib/srs";

  const LOGICAL_FIELDS: { key: string; label: string; required?: boolean }[] = [
    { key: "expression", label: "Expression (Word)", required: true },
    { key: "reading", label: "Reading (Kana)" },
    { key: "furigana", label: "Furigana (Ruby HTML)" },
    { key: "meaning", label: "Meaning / Glossary" },
    { key: "sentence", label: "Anime Sentence" },
    { key: "sentenceAudio", label: "Dialogue Audio Clip" },
    { key: "wordAudio", label: "Word Pronunciation Audio" },
    { key: "screenshot", label: "Scene Screenshot" },
    { key: "pitchAccent", label: "Pitch Accent" },
    { key: "pitchType", label: "Pitch Type (Class)" },
    { key: "frequency", label: "Frequency" },
    { key: "source", label: "Source (Anime · Ep)" },
    { key: "sentenceCard", label: "Sentence Card Flag" },
  ];

  let status = $state<AnkiStatus | null>(null);
  let checking = $state(false);
  let creatingTemplate = $state(false);
  let installingFfmpeg = $state(false);
  let ffmpegProg = $state<FfmpegProgressPayload | null>(null);
  let sendingTest = $state(false);
  let showInstallHint = $state(false);
  let tooltipOpen = $state<StudyCardStyle | null>(null);

  let urlDraft = $state(app.anki.url);
  let apiKeyDraft = $state(app.anki.apiKey);
  let tagsDraft = $state(app.anki.tags);
  let audioPadDraft = $state(app.anki.audioPadMs);
  let modelFields = $state<string[]>([]);
  let unsubFfmpeg: (() => void) | null = null;

  $effect(() => {
    urlDraft = app.anki.url;
    apiKeyDraft = app.anki.apiKey;
    tagsDraft = app.anki.tags;
    audioPadDraft = app.anki.audioPadMs;
  });

  onMount(() => {
    void refreshStatus();
    events
      .onAnkiFfmpegProgress((p) => {
        ffmpegProg = p;
      })
      .then((u) => {
        unsubFfmpeg = u;
      })
      .catch(() => {});
  });

  onDestroy(() => {
    unsubFfmpeg?.();
  });

  async function refreshStatus() {
    checking = true;
    try {
      const s = await api.ankiStatus();
      status = s;
      modelFields = s.modelFields;
    } catch (e) {
      app.toast(`Could not check Anki status: ${e}`, "error");
    } finally {
      checking = false;
    }
  }

  async function saveConnectionAndTest() {
    await app.setAnki("url", urlDraft.trim() || "http://127.0.0.1:8765");
    await app.setAnki("apiKey", apiKeyDraft.trim());
    await refreshStatus();
    if (status?.connected) {
      app.toast(`Connected to AnkiConnect v${status.version ?? 6}!`, "info", 3500);
    }
  }

  async function handleInstallFfmpeg() {
    if (installingFfmpeg) return;
    installingFfmpeg = true;
    ffmpegProg = { percent: 2, downloadedMb: 0, totalMb: 0, stage: "Starting download…" };
    try {
      const info = await api.ankiInstallFfmpeg();
      app.toast(
        info.version
          ? `Installed ffmpeg (${info.version.split(" ").slice(0, 3).join(" ")})!`
          : "Installed ffmpeg for Anki screenshots & dialogue audio!",
        "info",
        5000
      );
      await refreshStatus();
    } catch (e) {
      app.toast(`ffmpeg install failed: ${e}`, "error", 7000);
    } finally {
      installingFfmpeg = false;
      ffmpegProg = null;
    }
  }

  async function locateFfmpegExe() {
    const isWin = navigator.userAgent.includes("Windows");
    const picked = await open({
      multiple: false,
      directory: false,
      title: "Locate ffmpeg binary",
      filters: isWin ? [{ name: "ffmpeg", extensions: ["exe"] }] : undefined,
    });
    if (typeof picked === "string" && picked) {
      await app.setAnki("ffmpegPath", picked);
      await refreshStatus();
      app.toast("Updated custom ffmpeg path.", "info", 3500);
    }
  }

  async function clearCustomFfmpeg() {
    await app.setAnki("ffmpegPath", "");
    await refreshStatus();
  }

  async function handleCreateTemplate() {
    if (creatingTemplate) return;
    creatingTemplate = true;
    try {
      const res = await api.ankiCreateKyomiTemplate(app.anki.cardStyle);
      await app.loadPrefs();
      await refreshStatus();
      app.toast(
        res.createdModel
          ? `Created deck "${res.deck}" and Animecards note type "${res.model}"!`
          : `Synced "${res.model}" template & deck "${res.deck}"!`,
        "info",
        5000
      );
    } catch (e) {
      app.toast(String(e), "error", 7000);
    } finally {
      creatingTemplate = false;
    }
  }

  async function handleModelChange(nextModel: string) {
    await app.setAnki("model", nextModel);
    if (!nextModel) return;
    try {
      const [fields, guessed] = await api.ankiGetModelFields(nextModel);
      modelFields = fields;
      await app.setAnki("fieldMap", guessed);
      app.toast(`Loaded ${fields.length} fields and auto-matched defaults for "${nextModel}".`, "info", 3500);
    } catch (e) {
      app.toast(`Could not load fields for ${nextModel}: ${e}`, "error");
    }
  }

  async function autoGuessMapping() {
    if (!app.anki.model) return;
    try {
      const [fields, guessed] = await api.ankiGetModelFields(app.anki.model);
      modelFields = fields;
      await app.setAnki("fieldMap", guessed);
      app.toast("Auto-matched Anki fields!", "info", 3000);
    } catch (e) {
      app.toast(String(e), "error");
    }
  }

  async function updateFieldMapEntry(logicalKey: string, ankiField: string) {
    const next = { ...app.anki.fieldMap };
    if (!ankiField) {
      delete next[logicalKey];
    } else {
      next[logicalKey] = ankiField;
    }
    await app.setAnki("fieldMap", next);
  }

  async function handleSendTestCard() {
    if (sendingTest) return;
    sendingTest = true;
    try {
      const res = await api.ankiMineWord({
        expression: "昼寝",
        reading: "ひるね",
        matchedSurface: "昼寝",
        furigana: [{ text: "昼寝", reading: "ひるね" }],
        glossaries: ["afternoon nap; siesta; daytime sleep"],
        pitches: [{ reading: "ひるね", downstep: 0 }],
        frequencies: ["JPDB: 4820"],
        sentence: "休みの日はよく昼寝をする。",
        showTitle: "Kyomi Test Card",
        isTestCard: true,
      });
      app.toast(
        `Sent ${res.cardStyle === "sentence" ? "Sentence" : "Vocab"} test card (#${res.noteId}) to "${res.deckName}"${res.hasWordAudio ? " with word audio" : ""}!`,
        "info",
        5500
      );
    } catch (e) {
      app.toast(`Test card failed: ${e}`, "error", 7000);
    } finally {
      sendingTest = false;
    }
  }
</script>

<!-- Section 1: Connection & Enable -->
<section class="block" id="set-anki-connect">
  <div class="block-head">
    <h2 class="section-title">AnkiConnect Mining <Ja text="暗記" class="ja-sub" /></h2>
    <button class="btn btn-ghost btn-sm" onclick={refreshStatus} disabled={checking}>
      <Icon name="refresh" size={13} /> {checking ? "Checking…" : "Refresh Status"}
    </button>
  </div>

  <div class="card settings-card">
    <div class="opt-head">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
        <h3>AnkiConnect Bridge</h3>
        {#if status?.connected}
          <span class="badge badge-ok">Connected · AnkiConnect v{status.version ?? 6}</span>
        {:else}
          <span class="badge badge-warn">Anki Not Running</span>
        {/if}
      </div>
      <p class="faint">
        Mine Japanese words directly from Kyomi Player, Vocabulary Bank, and Quick Dictionary with automatic scene screenshots, dialogue audio, and pronunciation.
      </p>
    </div>

    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Enable Anki Mining</strong>
          <small>Shows the <code>+ Anki</code> button and <code>E</code> shortcut inside Kyomi Player, Study Hub, and Quick Dictionary.</small>
        </div>
        <button
          type="button"
          class="switch"
          class:on={app.anki.enabled}
          role="switch"
          aria-checked={app.anki.enabled}
          aria-label="Enable Anki Mining"
          onclick={() => app.setAnki("enabled", !app.anki.enabled)}
          id="pref-anki-enabled"
        ><span></span></button>
      </div>

      <div class="row col-row">
        <div class="row-text">
          <strong>AnkiConnect URL &amp; Optional API Key</strong>
          <small>Runs locally inside Anki Desktop. Keep default unless you changed AnkiConnect's port.</small>
        </div>
        <div class="inline-inputs">
          <input
            class="input"
            bind:value={urlDraft}
            placeholder="http://127.0.0.1:8765"
            aria-label="AnkiConnect URL"
          />
          <input
            class="input key-in"
            type="password"
            bind:value={apiKeyDraft}
            placeholder="API Key (optional)"
            aria-label="AnkiConnect API Key"
          />
          <button type="button" class="btn btn-primary btn-sm" onclick={saveConnectionAndTest} disabled={checking}>
            Test &amp; Save
          </button>
        </div>
      </div>

      {#if !status?.connected}
        <div class="hint-strip">
          <div class="hint-head">
            <span class="faint">
              {status?.error ?? "Open Anki Desktop with the AnkiConnect add-on installed."}
            </span>
            <button type="button" class="link-btn" onclick={() => (showInstallHint = !showInstallHint)}>
              {showInstallHint ? "Hide instructions" : "How to install AnkiConnect"}
            </button>
          </div>
          {#if showInstallHint}
            <ol class="hint-steps">
              <li>Open <strong>Anki</strong> → <strong>Tools → Add-ons → Get Add-ons…</strong></li>
              <li>Paste code <code>2055492159</code> and click <strong>OK</strong>.</li>
              <li>Restart Anki, keep it open in the background, and click <strong>Refresh Status</strong>.</li>
            </ol>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</section>

<!-- Section 2: ffmpeg Media Extractor -->
<section class="block" id="set-anki-ffmpeg">
  <div class="block-head">
    <h2 class="section-title">Scene Media Extractor (ffmpeg) <Ja text="音声・画像" class="ja-sub" /></h2>
  </div>

  <div class="card settings-card">
    <div class="ffmpeg-row">
      <div class="ffmpeg-info">
        <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
          <strong>
            {#if status?.ffmpeg.path}
              ffmpeg Ready
            {:else}
              ffmpeg Not Installed
            {/if}
          </strong>
          {#if status?.ffmpeg.source === "managed"}
            <span class="badge badge-ok">Kyomi Managed</span>
          {:else if status?.ffmpeg.source === "system"}
            <span class="badge badge-ok">System PATH</span>
          {:else if status?.ffmpeg.source === "custom"}
            <span class="badge badge-ok">Custom Path</span>
          {:else}
            <span class="badge badge-warn">Needed for Screenshots &amp; Audio Clips</span>
          {/if}
        </div>
        <small class="faint" style="word-break: break-all;">
          {#if status?.ffmpeg.path}
            {status.ffmpeg.path}
            {#if status.ffmpeg.version} · {status.ffmpeg.version.split(" ").slice(0, 3).join(" ")}{/if}
          {:else}
            Download a tiny managed copy of ffmpeg in 1 click so Kyomi can clip anime dialogue audio and capture HD scene screenshots (zero leftover temp files).
          {/if}
        </small>
      </div>

      <div class="ffmpeg-actions">
        {#if !status?.ffmpeg.path}
          <button
            type="button"
            class="btn btn-primary btn-sm"
            onclick={handleInstallFfmpeg}
            disabled={installingFfmpeg}
          >
            {#if installingFfmpeg}<span class="spinner"></span> Installing…{:else}<Icon name="download" size={14} /> 1-Click Install ffmpeg{/if}
          </button>
        {/if}
        <button type="button" class="btn btn-ghost btn-sm" onclick={locateFfmpegExe} disabled={installingFfmpeg}>
          <Icon name="folder" size={14} /> Locate…
        </button>
        {#if status?.ffmpeg.source === "custom"}
          <button type="button" class="btn btn-ghost btn-sm" onclick={clearCustomFfmpeg}>Reset</button>
        {/if}
      </div>
    </div>

    {#if installingFfmpeg && ffmpegProg}
      <div class="ff-prog-box">
        <div class="ff-prog-meta">
          <span>{ffmpegProg.stage}</span>
          {#if ffmpegProg.totalMb > 0}
            <span>{ffmpegProg.downloadedMb.toFixed(1)} / {ffmpegProg.totalMb.toFixed(1)} MB ({Math.round(ffmpegProg.percent)}%)</span>
          {:else}
            <span>{Math.round(ffmpegProg.percent)}%</span>
          {/if}
        </div>
        <div class="ff-track">
          <div class="ff-fill" style={`width: ${Math.max(4, Math.min(100, ffmpegProg.percent))}%`}></div>
        </div>
      </div>
    {/if}
  </div>
</section>

<!-- Section 3: Gold-Standard Animecards Template & Card Style -->
<section class="block" id="set-anki-template">
  <div class="block-head">
    <h2 class="section-title">Animecards Template &amp; Card Style <Ja text="カード形式" class="ja-sub" /></h2>
  </div>

  <div class="card settings-card">
    <div class="style-section">
      <div class="row-text">
        <strong>Default Card Style</strong>
        <small>Both Vocab Cards and Sentence Cards live inside one single Animecards note type — switch anytime or flip individual cards in the Post-Session Recap.</small>
      </div>

      <div class="style-picker">
        {#each (["vocab", "sentence"] as StudyCardStyle[]) as st}
          {@const info = CARD_STYLE_DESCRIPTIONS[st]}
          <div class="style-opt" class:active={app.anki.cardStyle === st}>
            <button
              type="button"
              class="style-main-btn"
              onclick={() => app.setAnki("cardStyle", st)}
            >
              <span class="so-head">
                <strong>{info.label}</strong>
                {#if info.badge}
                  <span class="rec-pill">{info.badge}</span>
                {/if}
              </span>
              <span class="so-short">{info.summary}</span>
            </button>
            <button
              type="button"
              class="info-q"
              class:open={tooltipOpen === st}
              onclick={() => (tooltipOpen = tooltipOpen === st ? null : st)}
              aria-label={`Explain ${info.label}`}
              title="Learn how this card style works"
            >
              <Icon name="help" size={14} />
            </button>
          </div>
        {/each}
      </div>

      {#if tooltipOpen}
        {@const tip = CARD_STYLE_DESCRIPTIONS[tooltipOpen]}
        <div class="style-tooltip">
          <div class="st-top">
            <strong>{tip.label} — How it works</strong>
            <button type="button" class="tip-close" onclick={() => (tooltipOpen = null)} aria-label="Close explanation">
              <Icon name="x" size={13} />
            </button>
          </div>
          <p class="st-detail">{tip.tooltip}</p>
        </div>
      {/if}
    </div>

    <div class="template-cta-row">
      <div>
        <strong>1-Click Animecards Note Type (<code>Kyomi Anime Card</code>)</strong>
        <small class="faint" style="display: block; margin-top: 2px;">
          Creates deck <code>Kyomi Mining</code> and the Tokyo Night Animecards template with furigana, pitch accent colors, audio players, click-to-zoom screenshots, and Vocab/Sentence support.
        </small>
      </div>
      <div style="display: flex; gap: 8px; flex-wrap: wrap;">
        <button
          type="button"
          class="btn btn-primary btn-sm"
          onclick={handleCreateTemplate}
          disabled={!status?.connected || creatingTemplate}
        >
          {#if creatingTemplate}<span class="spinner"></span> Setting up…{:else}<Icon name="sparkles" size={14} /> {status?.hasKyomiModel ? "Sync Animecards Template" : "Create Ready-to-Use Template"}{/if}
        </button>
        <button
          type="button"
          class="btn btn-ghost btn-sm"
          onclick={handleSendTestCard}
          disabled={!status?.connected || sendingTest}
        >
          {#if sendingTest}<span class="spinner"></span> Sending…{:else}<Icon name="play" size={13} /> Send Test Card{/if}
        </button>
      </div>
    </div>
  </div>
</section>

<!-- Section 4: Custom Deck, Note Type & Field Mapping -->
<section class="block" id="set-anki-mapping">
  <div class="block-head">
    <h2 class="section-title">Deck &amp; Field Mapping <Ja text="デッキ設定" class="ja-sub" /></h2>
    <button
      type="button"
      class="btn btn-ghost btn-sm"
      onclick={autoGuessMapping}
      disabled={!status?.connected || !app.anki.model}
    >
      <Icon name="sparkles" size={13} /> Auto-Guess Fields
    </button>
  </div>

  <div class="card settings-card">
    <div class="two-col-grid">
      <label class="field-lbl">
        <span>Target Deck</span>
        {#if status?.connected && status.decks.length > 0}
          <select
            class="input select"
            value={app.anki.deck}
            onchange={(e) => app.setAnki("deck", (e.currentTarget as HTMLSelectElement).value)}
          >
            {#if !status.decks.includes(app.anki.deck)}
              <option value={app.anki.deck}>{app.anki.deck} (will create)</option>
            {/if}
            {#each status.decks as d}
              <option value={d}>{d}</option>
            {/each}
          </select>
        {:else}
          <input
            class="input"
            value={app.anki.deck}
            onchange={(e) => app.setAnki("deck", (e.currentTarget as HTMLInputElement).value.trim() || "Kyomi Mining")}
            placeholder="Kyomi Mining"
          />
        {/if}
      </label>

      <label class="field-lbl">
        <span>Note Type (Model)</span>
        {#if status?.connected && status.models.length > 0}
          <select
            class="input select"
            value={app.anki.model}
            onchange={(e) => handleModelChange((e.currentTarget as HTMLSelectElement).value)}
          >
            {#if !status.models.includes(app.anki.model)}
              <option value={app.anki.model}>{app.anki.model}</option>
            {/if}
            {#each status.models as m}
              <option value={m}>{m}</option>
            {/each}
          </select>
        {:else}
          <input
            class="input"
            value={app.anki.model}
            onchange={(e) => app.setAnki("model", (e.currentTarget as HTMLInputElement).value.trim() || "Kyomi Anime Card")}
            placeholder="Kyomi Anime Card"
          />
        {/if}
      </label>
    </div>

    {#if modelFields.length > 0}
      <div class="field-map-grid">
        {#each LOGICAL_FIELDS as lf (lf.key)}
          <div class="fm-row">
            <span class="fm-label">
              {lf.label}
              {#if lf.required}<span class="req">*</span>{/if}
            </span>
            <select
              class="input select fm-select"
              value={app.anki.fieldMap[lf.key] ?? ""}
              onchange={(e) => updateFieldMapEntry(lf.key, (e.currentTarget as HTMLSelectElement).value)}
            >
              <option value="">— Unused —</option>
              {#each modelFields as mf}
                <option value={mf}>{mf}</option>
              {/each}
            </select>
          </div>
        {/each}
      </div>
    {:else}
      <p class="faint" style="margin: 12px 0 0; font-size: 12.5px;">
        Connect Anki (or click <strong>Create Ready-to-Use Template</strong>) to customize individual field mappings for Lapis, Kaishi, JP Mining Note, or custom note types.
      </p>
    {/if}

    <div class="rows" style="margin-top: 16px;">
      <div class="row col-row">
        <div class="row-text">
          <strong>Card Tags</strong>
          <small>Space-separated tags added to every card mined by Kyomi.</small>
        </div>
        <div class="inline-inputs">
          <input
            class="input"
            bind:value={tagsDraft}
            onblur={() => app.setAnki("tags", tagsDraft.trim())}
            placeholder="kyomi anime"
          />
        </div>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Allow duplicate cards</strong>
          <small>Off by default — prevents mining the same target word twice into the same deck.</small>
        </div>
        <button
          type="button"
          class="switch"
          class:on={app.anki.allowDuplicates}
          role="switch"
          aria-checked={app.anki.allowDuplicates}
          aria-label="Allow duplicate cards"
          onclick={() => app.setAnki("allowDuplicates", !app.anki.allowDuplicates)}
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<!-- Section 5: Media & Post-Session Recap -->
<section class="block" id="set-anki-media">
  <div class="block-head">
    <h2 class="section-title">Media &amp; Session Recap <Ja text="メディア" class="ja-sub" /></h2>
  </div>

  <div class="card settings-card">
    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Attach Scene Screenshot</strong>
          <small>Captures the exact anime frame when mining during playback or from your Vocabulary Bank.</small>
        </div>
        <button
          type="button"
          class="switch"
          class:on={app.anki.includeScreenshot}
          role="switch"
          aria-checked={app.anki.includeScreenshot}
          aria-label="Attach Scene Screenshot"
          onclick={() => app.setAnki("includeScreenshot", !app.anki.includeScreenshot)}
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Attach Anime Dialogue Audio Clip</strong>
          <small>Clips the exact spoken line from the active Japanese audio track using subtitle timing.</small>
        </div>
        <button
          type="button"
          class="switch"
          class:on={app.anki.includeSentenceAudio}
          role="switch"
          aria-checked={app.anki.includeSentenceAudio}
          aria-label="Attach Anime Dialogue Audio Clip"
          onclick={() => app.setAnki("includeSentenceAudio", !app.anki.includeSentenceAudio)}
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Attach Native Word Pronunciation Audio</strong>
          <small>Reuses Kyomi's cached Japanese word pronunciation for clean single-word recall.</small>
        </div>
        <button
          type="button"
          class="switch"
          class:on={app.anki.includeWordAudio}
          role="switch"
          aria-checked={app.anki.includeWordAudio}
          aria-label="Attach Native Word Pronunciation Audio"
          onclick={() => app.setAnki("includeWordAudio", !app.anki.includeWordAudio)}
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Dialogue Audio Padding <span class="pct">±{audioPadDraft} ms</span></strong>
          <small>Extra breathing room added before and after subtitle boundaries so speech never clips.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="0"
          max="500"
          step="50"
          bind:value={audioPadDraft}
          onchange={() => app.setAnki("audioPadMs", audioPadDraft)}
          style:--fill={`${(audioPadDraft / 500) * 100}%`}
          aria-label="Dialogue audio padding"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Show Post-Session Mined Cards Recap</strong>
          <small>When Kyomi Player closes after you mined cards, opens a quick review sheet to preview screenshots/audio, tweak text, or flip Vocab/Sentence style.</small>
        </div>
        <button
          type="button"
          class="switch"
          class:on={app.anki.recapAfterSession}
          role="switch"
          aria-checked={app.anki.recapAfterSession}
          aria-label="Show Post-Session Mined Cards Recap"
          onclick={() => app.setAnki("recapAfterSession", !app.anki.recapAfterSession)}
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<style>
  /* Shared Settings Layout & Controls (mirrors PlayerSettings / StorageSettings) */
  .block {
    margin-bottom: 34px;
  }
  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 14px;
  }
  .block-head .section-title {
    margin-bottom: 0;
  }
  .settings-card {
    padding: 22px 26px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .opt-head {
    padding-bottom: 8px;
  }
  .opt-head h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
  }
  .opt-head p {
    margin: 6px 0 0;
    font-size: 13px;
    line-height: 1.55;
  }
  .rows {
    display: flex;
    flex-direction: column;
    margin-top: 4px;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    padding: 16px 0;
    border-top: 1px solid var(--line, var(--border));
  }
  .rows .row:first-child {
    border-top: none;
    padding-top: 8px;
  }
  .rows .row:last-child {
    padding-bottom: 4px;
  }
  .row-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .row-text strong {
    font-size: 14.5px;
    font-weight: 600;
  }
  .row-text small {
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.5;
  }
  .pct {
    color: var(--neon-violet);
    font-variant-numeric: tabular-nums;
    margin-left: 4px;
  }
  .select {
    min-width: 180px;
    padding: 9px 12px;
    border-radius: var(--r-sm, 9px);
    background: var(--surface-2);
    border: 1px solid var(--line, var(--border));
    color: var(--text);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .slider {
    -webkit-appearance: none;
    appearance: none;
    width: 190px;
    height: 6px;
    border-radius: 99px;
    background: linear-gradient(
      90deg,
      var(--neon-violet) 0%,
      var(--neon-violet) var(--fill, 50%),
      var(--surface-3) var(--fill, 50%)
    );
    outline: none;
    cursor: pointer;
  }
  .slider::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    border: 2px solid var(--neon-violet);
    box-shadow: 0 0 10px rgba(167, 139, 250, 0.55);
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
  .col-row {
    flex-direction: column;
    align-items: stretch;
    gap: 12px;
  }
  .inline-inputs {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    align-items: center;
  }
  .inline-inputs .input {
    flex: 1;
    min-width: 200px;
  }
  .inline-inputs .key-in {
    max-width: 220px;
  }
  .hint-strip {
    margin-top: 6px;
    padding: 14px 16px;
    border-radius: 12px;
    background: var(--bg-2);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 10px;
    font-size: 12.5px;
    line-height: 1.5;
  }
  .hint-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .link-btn {
    border: none;
    background: none;
    color: #c084fc;
    font-family: inherit;
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    padding: 0;
  }
  .link-btn:hover { text-decoration: underline; }
  .hint-steps {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--text-2);
  }
  .hint-steps code {
    padding: 2px 7px;
    border-radius: 5px;
    background: var(--surface-3);
    color: #fde68a;
    font-weight: 700;
  }

  /* ffmpeg */
  .ffmpeg-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
    flex-wrap: wrap;
    padding: 4px 0;
  }
  .ffmpeg-info {
    flex: 1;
    min-width: 240px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    line-height: 1.5;
  }
  .ffmpeg-actions {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }
  .ff-prog-box {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ff-prog-meta {
    display: flex;
    justify-content: space-between;
    font-size: 12.5px;
    color: var(--text-2);
  }
  .ff-track {
    height: 7px;
    border-radius: 99px;
    background: var(--bg-2);
    overflow: hidden;
  }
  .ff-fill {
    height: 100%;
    border-radius: 99px;
    background: var(--cta);
    transition: width 120ms linear;
  }

  /* Style picker */
  .style-section {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding-bottom: 18px;
    border-bottom: 1px solid var(--line, var(--border));
  }
  .style-picker {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 12px;
  }
  .style-opt {
    display: flex;
    align-items: stretch;
    border-radius: 13px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    overflow: hidden;
    transition: border-color 140ms var(--ease), background 140ms var(--ease);
  }
  .style-opt.active {
    border-color: rgba(168, 85, 247, 0.72);
    background: linear-gradient(155deg, rgba(168, 85, 247, 0.16), rgba(236, 72, 153, 0.08));
  }
  .style-main-btn {
    flex: 1;
    border: none;
    background: transparent;
    color: var(--text);
    text-align: left;
    padding: 15px 16px;
    cursor: pointer;
    font-family: inherit;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .so-head {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
  }
  .rec-pill {
    font-size: 10px;
    font-weight: 800;
    padding: 2px 8px;
    border-radius: 99px;
    background: rgba(52, 211, 153, 0.2);
    color: #6ee7b7;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .so-short {
    font-size: 12.5px;
    color: var(--text-2);
    line-height: 1.45;
  }
  .info-q {
    width: 42px;
    padding: 0;
    line-height: 0;
    border: none;
    border-left: 1px solid var(--border);
    background: transparent;
    color: var(--text-3);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }
  .info-q:hover,
  .info-q.open {
    color: #e9d5ff;
    background: rgba(168, 85, 247, 0.18);
  }
  .style-tooltip {
    padding: 14px 16px;
    border-radius: 12px;
    background: rgba(168, 85, 247, 0.1);
    border: 1px solid rgba(168, 85, 247, 0.35);
    font-size: 12.5px;
    line-height: 1.55;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .style-tooltip p { margin: 0; color: var(--text-2); }
  .style-tooltip .st-detail { color: var(--text); }
  .st-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .tip-close {
    border: none;
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
    padding: 4px;
    line-height: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .template-cta-row {
    padding-top: 6px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
    flex-wrap: wrap;
    line-height: 1.5;
  }

  /* Field map */
  .two-col-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 16px;
  }
  .field-lbl {
    display: flex;
    flex-direction: column;
    gap: 7px;
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text-2);
  }
  .field-map-grid {
    margin-top: 8px;
    padding-top: 16px;
    border-top: 1px solid var(--line, var(--border));
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
    gap: 12px 18px;
  }
  .fm-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .fm-label {
    font-size: 12.5px;
    color: var(--text-2);
    white-space: nowrap;
  }
  .req { color: #f472b6; font-weight: 800; }
  .fm-select {
    max-width: 180px;
    padding: 7px 10px;
    font-size: 12.5px;
  }
</style>
