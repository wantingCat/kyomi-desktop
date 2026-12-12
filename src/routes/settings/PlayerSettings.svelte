<script lang="ts">
  import { onMount } from "svelte";
  import { api, type DetectedPlayer } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA } from "$lib/ja";

  let detected = $state<DetectedPlayer[]>([]);
  let threshold = $state(app.playback.threshold);

  $effect(() => {
    threshold = app.playback.threshold;
  });

  onMount(() => {
    api
      .detectPlayers()
      .then((list) => (detected = list))
      .catch(() => (detected = []));
  });

  const kyomiPlayerFound = $derived(detected.find((d) => d.kind === "kyomi") ?? null);
  const cfg = $derived(app.playerConfig);

  const FONT_PRESETS = [
    { label: "Default (System Japanese Sans)", value: "" },
    { label: "Noto Sans JP", value: "Noto Sans JP" },
    { label: "Yu Gothic UI", value: "Yu Gothic UI" },
    { label: "Meiryo", value: "Meiryo" },
    { label: "BIZ UDPGothic", value: "BIZ UDPGothic" },
    { label: "MS PGothic", value: "MS PGothic" },
  ];

  const SHORTCUTS: { keys: string; desc: string }[] = [
    { keys: "Space", desc: "Play / Pause" },
    { keys: "Tab", desc: "Skip Opening / Ending" },
    { keys: "← / →", desc: "Seek 5 seconds" },
    { keys: "Ctrl + ← / →", desc: "Previous / Next subtitle line" },
    { keys: "R", desc: "Toggle Furigana above kanji" },
    { keys: "S", desc: "Toggle subtitles visibility" },
    { keys: "A", desc: "Auto-pause at end of each subtitle" },
    { keys: "Z / X", desc: "Adjust subtitle timing (−/+ 0.1s)" },
    { keys: "[ / ]", desc: "Slower / Faster playback speed" },
    { keys: "F / Double-click", desc: "Toggle fullscreen" },
    { keys: "T", desc: "Toggle Transcript sidebar" },
    { keys: "Ctrl + F", desc: "Manual dictionary search" },
    { keys: "E", desc: "Mine hovered word to Anki (when popup is open)" },
  ];

  async function resetDefaults() {
    await app.resetPlayerConfig();
    app.toast("Reset Kyomi Player settings to defaults.", "info", 3500);
  }
</script>

<section class="block" id="set-player-playback">
  <div class="block-head">
    <h2 class="section-title">Kyomi Player &amp; Playback <Ja text={JA.settings.playback} class="ja-sub" /></h2>
    <button class="btn btn-ghost btn-sm" onclick={resetDefaults} id="btn-reset-player-settings">
      <Icon name="refresh" size={13} /> Reset Defaults
    </button>
  </div>

  <div class="card settings-card">
    <div class="opt-head">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap;">
        <h3>Bundled Kyomi Player</h3>
        <span class="badge" class:badge-ok={!!kyomiPlayerFound} class:badge-warn={!kyomiPlayerFound}>
          {kyomiPlayerFound ? "Bundled · Live Sync Active" : "Not Found"}
        </span>
      </div>
      <p class="faint">
        All player settings live here and update Kyomi Player live while you watch — no separate Options window needed.
      </p>
    </div>

    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Mark as watched at <span class="pct">{threshold}%</span></strong>
          <small>Counts an episode as watched and shows the Next Episode button once playback passes this point.</small>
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
          <small>Advance to the next local episode automatically when an episode finishes (or via the Next Episode pill).</small>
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
          <strong>Fast first launch (0-RAM warmup)</strong>
          <small>Primes Kyomi Player files into the Windows file cache once in the background without keeping a background process in RAM.</small>
        </div>
        <button
          class="switch"
          class:on={app.playback.prewarm}
          role="switch"
          aria-checked={app.playback.prewarm}
          aria-label="Fast first launch warmup"
          onclick={() => app.setPlayback("prewarm", !app.playback.prewarm)}
          id="pref-prewarm"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Seekbar preview thumbnails</strong>
          <small>Show a live frame preview thumbnail when hovering along the video timeline.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.previewThumbs}
          role="switch"
          aria-checked={cfg.previewThumbs}
          aria-label="Seekbar preview thumbnails"
          onclick={() => app.setPlayerConfig("previewThumbs", !cfg.previewThumbs)}
          id="pref-player-thumbs"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Auto-hide controls after <span class="pct">{(cfg.oscDuration / 1000).toFixed(1)}s</span></strong>
          <small>How quickly the top title and bottom cinema HUD fade out while watching.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="750"
          max="5000"
          step="250"
          value={cfg.oscDuration}
          oninput={(e) => app.setPlayerConfig("oscDuration", Number(e.currentTarget.value))}
          style:--fill={`${((cfg.oscDuration - 750) / 4250) * 100}%`}
          id="pref-player-osc-dur"
          aria-label="Controls auto-hide delay"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Auto-fit window to video aspect ratio</strong>
          <small>Resize the windowed player automatically to match each video's dimensions when opened.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.autoFit}
          role="switch"
          aria-checked={cfg.autoFit}
          aria-label="Auto-fit window"
          onclick={() => app.setPlayerConfig("autoFit", !cfg.autoFit)}
          id="pref-player-autofit"
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-player-skip">
  <h2 class="section-title">Opening &amp; Ending Skip <Ja text="OP・ED" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Show Skip Opening / Skip Ending button (<kbd>Tab</kbd>)</strong>
          <small>Detects openings and endings from embedded MKV chapters first, falling back to AniSkip, and highlights them on the seekbar.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.skipOpedButton}
          role="switch"
          aria-checked={cfg.skipOpedButton}
          aria-label="Show skip OP/ED button"
          onclick={() => app.setPlayerConfig("skipOpedButton", !cfg.skipOpedButton)}
          id="pref-player-skip-btn"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Auto-skip openings &amp; endings automatically</strong>
          <small>Jump straight past detected OP/ED segments without pressing Tab.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.autoSkipOped}
          role="switch"
          aria-checked={cfg.autoSkipOped}
          aria-label="Auto-skip openings and endings"
          onclick={() => app.setPlayerConfig("autoSkipOped", !cfg.autoSkipOped)}
          id="pref-player-auto-skip"
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-player-subs">
  <h2 class="section-title">Subtitles &amp; Furigana <Ja text="字幕・振り仮名" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Subtitle font</strong>
          <small>Font used for interactive Japanese subtitles inside Kyomi Player.</small>
        </div>
        <select
          class="select"
          value={cfg.subFont}
          onchange={(e) => app.setPlayerConfig("subFont", e.currentTarget.value)}
          id="pref-player-sub-font"
          aria-label="Subtitle font"
        >
          {#each FONT_PRESETS as opt (opt.value)}
            <option value={opt.value}>{opt.label}</option>
          {/each}
        </select>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Subtitle size <span class="pct">{Math.round(cfg.subScale * 1000)}%</span></strong>
          <small>Scales subtitle text smoothly with window height.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="0.025"
          max="0.10"
          step="0.005"
          value={cfg.subScale}
          oninput={(e) => app.setPlayerConfig("subScale", Number(e.currentTarget.value))}
          style:--fill={`${((cfg.subScale - 0.025) / 0.075) * 100}%`}
          id="pref-player-sub-scale"
          aria-label="Subtitle size"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Vertical position <span class="pct">{Math.round(cfg.subOffset * 100)}%</span></strong>
          <small>Distance from the bottom edge of the video frame.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="0.0"
          max="0.20"
          step="0.005"
          value={cfg.subOffset}
          oninput={(e) => app.setPlayerConfig("subOffset", Number(e.currentTarget.value))}
          style:--fill={`${(cfg.subOffset / 0.2) * 100}%`}
          id="pref-player-sub-offset"
          aria-label="Subtitle vertical position"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Outline thickness <span class="pct">{cfg.subStroke.toFixed(0)}</span></strong>
          <small>Dark outline around Japanese text so subtitles stay crisp over bright scenes.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="0"
          max="22"
          step="1"
          value={cfg.subStroke}
          oninput={(e) => app.setPlayerConfig("subStroke", Number(e.currentTarget.value))}
          style:--fill={`${(cfg.subStroke / 22) * 100}%`}
          id="pref-player-sub-stroke"
          aria-label="Subtitle outline thickness"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Subtitle backdrop opacity <span class="pct">{Math.round((cfg.subBgAlpha / 220) * 100)}%</span></strong>
          <small>Optional dark translucent pill behind Japanese subtitles (0% = clean floating text).</small>
        </div>
        <input
          class="slider"
          type="range"
          min="0"
          max="220"
          step="10"
          value={cfg.subBgAlpha}
          oninput={(e) => app.setPlayerConfig("subBgAlpha", Number(e.currentTarget.value))}
          style:--fill={`${(cfg.subBgAlpha / 220) * 100}%`}
          id="pref-player-sub-bg"
          aria-label="Subtitle backdrop opacity"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Show Furigana above kanji by default</strong>
          <small>Can also be toggled anytime mid-episode with the <strong>振 Furigana</strong> pill or <kbd>R</kbd>.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.furigana}
          role="switch"
          aria-checked={cfg.furigana}
          aria-label="Show furigana by default"
          onclick={() => app.setPlayerConfig("furigana", !cfg.furigana)}
          id="pref-player-furigana"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Furigana size ratio <span class="pct">{Math.round(cfg.furiganaRatio * 100)}%</span></strong>
          <small>Reading size relative to the main kanji text.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="0.28"
          max="0.60"
          step="0.02"
          value={cfg.furiganaRatio}
          oninput={(e) => app.setPlayerConfig("furiganaRatio", Number(e.currentTarget.value))}
          style:--fill={`${((cfg.furiganaRatio - 0.28) / 0.32) * 100}%`}
          id="pref-player-furi-ratio"
          aria-label="Furigana size ratio"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Auto-pause at the end of every subtitle line</strong>
          <small>Great for intensive reading; press Space or <kbd>A</kbd> to toggle anytime.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.subAutoPause}
          role="switch"
          aria-checked={cfg.subAutoPause}
          aria-label="Auto-pause per subtitle"
          onclick={() => app.setPlayerConfig("subAutoPause", !cfg.subAutoPause)}
          id="pref-player-sub-autopause"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Hide subtitles until cursor hovers near bottom</strong>
          <small>Listening-first mode — subtitles appear only when you move your mouse over them.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.subCursorShow}
          role="switch"
          aria-checked={cfg.subCursorShow}
          aria-label="Hide subtitles until hover"
          onclick={() => app.setPlayerConfig("subCursorShow", !cfg.subCursorShow)}
          id="pref-player-sub-cursor"
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-player-lookup">
  <h2 class="section-title">Dictionary Hover Lookup <Ja text="辞書ポップアップ" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Lookup trigger</strong>
          <small>Choose whether hovering any Japanese word opens the dictionary directly, or requires holding Shift.</small>
        </div>
        <select
          class="select"
          value={cfg.lookupMethod}
          onchange={(e) => app.setPlayerConfig("lookupMethod", e.currentTarget.value as "hover" | "modifier")}
          id="pref-player-lookup-method"
          aria-label="Dictionary lookup trigger"
        >
          <option value="hover">Hover directly over word</option>
          <option value="modifier">Hold Shift + Hover</option>
        </select>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Hover delay <span class="pct">{cfg.lookupDelay} ms</span></strong>
          <small>Short delay before the dictionary card opens so moving the mouse across text feels calm.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="0"
          max="800"
          step="50"
          value={cfg.lookupDelay}
          oninput={(e) => app.setPlayerConfig("lookupDelay", Number(e.currentTarget.value))}
          style:--fill={`${(cfg.lookupDelay / 800) * 100}%`}
          id="pref-player-lookup-delay"
          aria-label="Hover delay"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Pause video automatically while hovering subtitles</strong>
          <small>Pauses playback while you read a definition and resumes once you move away.</small>
        </div>
        <button
          class="switch"
          class:on={cfg.pauseOnHover}
          role="switch"
          aria-checked={cfg.pauseOnHover}
          aria-label="Pause on hover"
          onclick={() => app.setPlayerConfig("pauseOnHover", !cfg.pauseOnHover)}
          id="pref-player-pause-hover"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Popup width <span class="pct">{cfg.popupWidth} px</span></strong>
          <small>Width of the floating Tokyo Night dictionary card.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="320"
          max="660"
          step="20"
          value={cfg.popupWidth}
          oninput={(e) => app.setPlayerConfig("popupWidth", Number(e.currentTarget.value))}
          style:--fill={`${((cfg.popupWidth - 320) / 340) * 100}%`}
          id="pref-player-popup-w"
          aria-label="Dictionary popup width"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Popup height <span class="pct">{cfg.popupHeight} px</span></strong>
          <small>Maximum height of the floating dictionary card before scrolling.</small>
        </div>
        <input
          class="slider"
          type="range"
          min="220"
          max="560"
          step="20"
          value={cfg.popupHeight}
          oninput={(e) => app.setPlayerConfig("popupHeight", Number(e.currentTarget.value))}
          style:--fill={`${((cfg.popupHeight - 220) / 340) * 100}%`}
          id="pref-player-popup-h"
          aria-label="Dictionary popup height"
        />
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Definition layout style</strong>
          <small>How multiple dictionary senses are formatted inside the popup.</small>
        </div>
        <select
          class="select"
          value={cfg.glossaryStyle}
          onchange={(e) => app.setPlayerConfig("glossaryStyle", e.currentTarget.value as "bullet" | "line" | "pipe")}
          id="pref-player-glossary-style"
          aria-label="Definition layout style"
        >
          <option value="bullet">Bulleted list</option>
          <option value="line">Line breaks</option>
          <option value="pipe">Compact inline (|)</option>
        </select>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-player-shortcuts">
  <h2 class="section-title">Keyboard Shortcuts <Ja text="ショートカット" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="shortcuts-grid">
      {#each SHORTCUTS as sc (sc.keys)}
        <div class="shortcut-item">
          <kbd>{sc.keys}</kbd>
          <span>{sc.desc}</span>
        </div>
      {/each}
    </div>
  </div>
</section>

<style>
  .block { margin-bottom: 32px; }
  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 12px;
  }
  .block-head .section-title { margin-bottom: 0; }
  .settings-card { padding: 20px 22px; }
  .opt-head { padding-bottom: 6px; }
  .opt-head h3 { margin: 0; font-size: 16px; font-weight: 700; }
  .opt-head p { margin: 4px 0 0; font-size: 13px; line-height: 1.5; }
  .rows { display: flex; flex-direction: column; margin-top: 8px; }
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
  .pct { color: var(--neon-violet); font-variant-numeric: tabular-nums; margin-left: 4px; }
  .select {
    min-width: 210px;
    padding: 8px 12px;
    border-radius: var(--r-sm);
    background: var(--surface-2);
    border: 1px solid var(--line);
    color: var(--text);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .slider {
    -webkit-appearance: none;
    appearance: none;
    width: 180px;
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
  kbd {
    display: inline-block;
    padding: 2px 7px;
    border-radius: 6px;
    background: var(--surface-2);
    border: 1px solid var(--line);
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--neon-violet);
  }
  .shortcuts-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 10px 20px;
  }
  .shortcut-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 12px;
    border-radius: var(--r-sm);
    background: var(--surface-2);
    font-size: 13px;
    color: var(--text-2);
  }
</style>
