<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import {
    api,
    type StudyGameMode,
    type StudyPersonalBest,
    type StudyScoreRow,
    type SubmitStudyScoreResult,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { speakJapanese } from "$lib/ja";
  import {
    ALL_ROW_IDS,
    BASIC_ROW_IDS,
    COMBO_ROW_IDS,
    DAKUTEN_ROW_IDS,
    KANA_FONT_FAMILIES,
    KANA_ROWS,
    buildKanaPool,
    calculateKanaScore,
    computeKanaPresetKey,
    describePresetKey,
    evaluateKanaInput,
    shuffleKana,
    type KanaFontVariant,
    type KanaItem,
    type KanaScript,
  } from "$lib/kana";

  type KanaRunMode = "kana_full" | "kana_blitz";
  type Phase = "setup" | "active" | "results";

  const BLITZ_DURATION_MS = 60_000;
  const FONT_CYCLE: KanaFontVariant[] = ["sans", "mincho", "rounded"];

  let phase = $state<Phase>("setup");
  let script = $state<KanaScript>("hiragana");
  let runMode = $state<KanaRunMode>("kana_full");
  let selectedRows = $state<string[]>([...BASIC_ROW_IDS]);
  let fontMix = $state(false);
  let autoPronounce = $state(false);

  // Leaderboard & personal bests
  let personalBests = $state<StudyPersonalBest[]>([]);
  let previewBoard = $state<StudyScoreRow[]>([]);
  let loadingBoard = $state(false);

  // Active run state
  let isDrill = $state(false);
  let activePool = $state<KanaItem[]>([]);
  let queue = $state<KanaItem[]>([]);
  let queueIdx = $state(0);
  let activeFont = $state<KanaFontVariant>("sans");
  let typed = $state("");
  let inputEl = $state<HTMLInputElement | null>(null);

  let feedback = $state<"idle" | "correct" | "wrong" | "revealed">("idle");
  let revealAnswer = $state<string>("");
  let revealAlt = $state<string[]>([]);
  let wrongFlashNonce = $state(0);

  let startMs = $state(0);
  let nowMs = $state(0);
  let timerHandle: number | null = null;
  let revealTimeout: ReturnType<typeof setTimeout> | null = null;
  let feedbackTimeout: ReturnType<typeof setTimeout> | null = null;

  let correctCount = $state(0);
  let wrongCount = $state(0);
  let revealedCount = $state(0);
  let streak = $state(0);
  let bestStreak = $state(0);
  let missedMap = $state<Record<string, { item: KanaItem; misses: number }>>({});

  // Results state
  let finalDurationMs = $state(0);
  let finalScore = $state(0);
  let finalAccuracy = $state(100);
  let finalAvgMs = $state(0);
  let submitResult = $state<SubmitStudyScoreResult | null>(null);
  let submittingScore = $state(false);

  const selectedRowSet = $derived(new Set(selectedRows));
  const selectedPool = $derived(buildKanaPool(script, selectedRows));
  const presetKey = $derived(computeKanaPresetKey(script, selectedRows));

  const basicRows = KANA_ROWS.filter((r) => r.category === "basic");
  const dakutenRows = KANA_ROWS.filter((r) => r.category === "dakuten");
  const comboRows = KANA_ROWS.filter((r) => r.category === "combo");

  const currentPersonalBest = $derived(
    personalBests.find((pb) => pb.gameMode === runMode && pb.presetKey === presetKey) ?? null
  );

  const currentItem = $derived<KanaItem | null>(queue[queueIdx] ?? null);

  const elapsedMs = $derived(phase === "active" ? Math.max(0, nowMs - startMs) : finalDurationMs);
  const blitzRemainingMs = $derived(Math.max(0, BLITZ_DURATION_MS - elapsedMs));

  const liveAccuracy = $derived.by(() => {
    const totalAttempts = correctCount + wrongCount + revealedCount;
    if (totalAttempts === 0) return 100;
    return Math.round((correctCount / totalAttempts) * 100);
  });

  const missedList = $derived(
    Object.values(missedMap).sort((a, b) => b.misses - a.misses)
  );

  onMount(() => {
    void refreshBestsAndBoard();
  });

  onDestroy(() => {
    stopTimers();
  });

  $effect(() => {
    // Reactively reload personal bests & leaderboard preview when mode/script/rows change in setup
    const mode = runMode;
    const key = presetKey;
    if (phase !== "setup") return;
    void loadSetupLeaderboard(mode, key);
  });

  async function refreshBestsAndBoard() {
    try {
      personalBests = await api.getStudyPersonalBests(null);
    } catch {
      /* ignore in non-tauri preview */
    }
    await loadSetupLeaderboard(runMode, presetKey);
  }

  async function loadSetupLeaderboard(mode: KanaRunMode, key: string) {
    if (selectedRows.length === 0) {
      previewBoard = [];
      return;
    }
    loadingBoard = true;
    try {
      previewBoard = await api.getStudyLeaderboard(mode, key, 10);
    } catch {
      previewBoard = [];
    } finally {
      loadingBoard = false;
    }
  }

  function stopTimers() {
    if (timerHandle !== null) {
      cancelAnimationFrame(timerHandle);
      timerHandle = null;
    }
    if (revealTimeout) {
      clearTimeout(revealTimeout);
      revealTimeout = null;
    }
    if (feedbackTimeout) {
      clearTimeout(feedbackTimeout);
      feedbackTimeout = null;
    }
  }

  function toggleRow(id: string) {
    if (selectedRowSet.has(id)) {
      selectedRows = selectedRows.filter((r) => r !== id);
    } else {
      selectedRows = [...selectedRows, id];
    }
  }

  function applyPreset(ids: string[]) {
    selectedRows = [...ids];
  }

  function isPresetActive(ids: string[]): boolean {
    if (selectedRows.length !== ids.length) return false;
    return ids.every((id) => selectedRowSet.has(id));
  }

  function presetBestScore(ids: string[]): number | null {
    const key = computeKanaPresetKey(script, ids);
    return personalBests.find((pb) => pb.gameMode === runMode && pb.presetKey === key)?.bestScore ?? null;
  }

  function pickFont(): KanaFontVariant {
    if (!fontMix) return "sans";
    return FONT_CYCLE[Math.floor(Math.random() * FONT_CYCLE.length)];
  }

  function buildNextBlitzBatch(pool: KanaItem[], lastId?: string): KanaItem[] {
    const shuffled = shuffleKana(pool);
    if (shuffled.length > 1 && lastId && shuffled[0].id === lastId) {
      [shuffled[0], shuffled[1]] = [shuffled[1], shuffled[0]];
    }
    return shuffled;
  }

  async function startRun(customDrillItems?: KanaItem[]) {
    const pool = customDrillItems && customDrillItems.length > 0 ? customDrillItems : selectedPool;
    if (pool.length === 0) {
      app.toast("Select at least one kana row to practice.", "info");
      return;
    }
    stopTimers();
    isDrill = Boolean(customDrillItems && customDrillItems.length > 0);
    activePool = [...pool];
    queue = shuffleKana(pool);
    queueIdx = 0;
    activeFont = pickFont();
    typed = "";
    feedback = "idle";
    revealAnswer = "";
    revealAlt = [];
    correctCount = 0;
    wrongCount = 0;
    revealedCount = 0;
    streak = 0;
    bestStreak = 0;
    missedMap = {};
    submitResult = null;
    finalDurationMs = 0;
    finalScore = 0;

    startMs = performance.now();
    nowMs = startMs;
    phase = "active";

    startClockLoop();
    await tick();
    inputEl?.focus();
    if (autoPronounce && queue[0]) {
      void speakJapanese(queue[0].kana);
    }
  }

  function startClockLoop() {
    const step = () => {
      if (phase !== "active") return;
      nowMs = performance.now();
      if (runMode === "kana_blitz" && !isDrill && nowMs - startMs >= BLITZ_DURATION_MS) {
        void finishRun(BLITZ_DURATION_MS);
        return;
      }
      timerHandle = requestAnimationFrame(step);
    };
    timerHandle = requestAnimationFrame(step);
  }

  function recordMiss(item: KanaItem) {
    const existing = missedMap[item.id];
    missedMap = {
      ...missedMap,
      [item.id]: {
        item,
        misses: (existing?.misses ?? 0) + 1,
      },
    };
  }

  function clearInput() {
    typed = "";
    if (inputEl) inputEl.value = "";
  }

  function advanceToNext() {
    if (revealTimeout) {
      clearTimeout(revealTimeout);
      revealTimeout = null;
    }
    revealAnswer = "";
    revealAlt = [];
    clearInput();

    const lastId = currentItem?.id;
    const nextIdx = queueIdx + 1;

    if (runMode === "kana_blitz" && !isDrill) {
      if (nextIdx >= queue.length) {
        queue = buildNextBlitzBatch(activePool, lastId);
        queueIdx = 0;
      } else {
        queueIdx = nextIdx;
      }
      activeFont = pickFont();
      if (autoPronounce && queue[queueIdx]) {
        void speakJapanese(queue[queueIdx].kana);
      }
      return;
    }

    if (nextIdx >= queue.length) {
      const dur = Math.max(100, Math.round(performance.now() - startMs));
      void finishRun(dur);
      return;
    }

    queueIdx = nextIdx;
    activeFont = pickFont();
    if (autoPronounce && queue[queueIdx]) {
      void speakJapanese(queue[queueIdx].kana);
    }
  }

  function handleInputChange(rawVal: string, el?: HTMLInputElement | null) {
    if (phase !== "active" || !currentItem) return;
    if (feedback === "revealed") {
      // Typing during the brief reveal immediately skips to next card
      if (el) el.value = "";
      advanceToNext();
      return;
    }
    // Strip spaces so Space key never lands inside the romaji buffer
    const cleaned = rawVal.replace(/\s+/g, "").toLowerCase();
    typed = cleaned;
    if (el && el.value !== cleaned) {
      el.value = cleaned;
    }

    const status = evaluateKanaInput(cleaned, currentItem.romaji);
    if (status === "empty" || status === "prefix") {
      return;
    }

    if (status === "match") {
      correctCount += 1;
      streak += 1;
      if (streak > bestStreak) bestStreak = streak;
      feedback = "correct";
      if (feedbackTimeout) clearTimeout(feedbackTimeout);
      feedbackTimeout = setTimeout(() => {
        if (feedback === "correct") feedback = "idle";
      }, 220);
      if (el) el.value = "";
      advanceToNext();
      return;
    }

    // Wrong keystroke: shake, flash crimson, count mistake, clear input immediately
    wrongCount += 1;
    streak = 0;
    recordMiss(currentItem);
    clearInput();
    if (el) el.value = "";
    feedback = "wrong";
    wrongFlashNonce += 1;
    if (feedbackTimeout) clearTimeout(feedbackTimeout);
    feedbackTimeout = setTimeout(() => {
      if (feedback === "wrong") feedback = "idle";
    }, 380);
  }

  function handleRevealSkip() {
    if (phase !== "active" || !currentItem) return;
    if (feedback === "revealed") {
      advanceToNext();
      return;
    }
    revealedCount += 1;
    streak = 0;
    recordMiss(currentItem);
    clearInput();
    revealAnswer = currentItem.displayRomaji;
    revealAlt = currentItem.romaji.slice(1);
    feedback = "revealed";
    void speakJapanese(currentItem.kana);

    if (revealTimeout) clearTimeout(revealTimeout);
    revealTimeout = setTimeout(() => {
      if (phase === "active" && feedback === "revealed") {
        feedback = "idle";
        advanceToNext();
      }
    }, 750);
  }

  function handleInputKeydown(e: KeyboardEvent) {
    if (phase !== "active") return;
    if (e.code === "Space" || e.key === " ") {
      e.preventDefault();
      handleRevealSkip();
    } else if (e.key === "Enter" && feedback === "revealed") {
      e.preventDefault();
      feedback = "idle";
      advanceToNext();
    } else if (e.key === "Escape") {
      e.preventDefault();
      exitToSetup();
    }
  }

  async function finishRun(durationMs: number) {
    stopTimers();
    phase = "results";
    finalDurationMs = Math.max(100, Math.round(durationMs));
    const totalAttempts = correctCount + wrongCount + revealedCount;
    finalAccuracy = totalAttempts > 0 ? Math.round((correctCount / totalAttempts) * 1000) / 10 : 0;
    finalAvgMs = correctCount > 0 ? Math.round(finalDurationMs / correctCount) : 0;
    finalScore = calculateKanaScore({
      correct: correctCount,
      wrong: wrongCount,
      revealed: revealedCount,
      durationMs: finalDurationMs,
      bestStreak,
    });

    if (isDrill || correctCount === 0) {
      submitResult = null;
      return;
    }

    submittingScore = true;
    try {
      const mode: StudyGameMode = runMode;
      submitResult = await api.submitStudyScore({
        gameMode: mode,
        presetKey,
        script,
        score: finalScore,
        accuracyPct: finalAccuracy,
        totalItems: correctCount,
        wrongCount: wrongCount + revealedCount,
        durationMs: finalDurationMs,
        avgMs: finalAvgMs,
        bestStreak,
      });
      previewBoard = submitResult.leaderboard;
      personalBests = await api.getStudyPersonalBests(null);
    } catch (e) {
      app.toast(`Could not save score: ${e}`, "error");
    } finally {
      submittingScore = false;
    }
  }

  function exitToSetup() {
    stopTimers();
    phase = "setup";
    void loadSetupLeaderboard(runMode, presetKey);
  }

  function formatDuration(ms: number): string {
    const secs = ms / 1000;
    if (secs < 60) return `${secs.toFixed(1)}s`;
    const m = Math.floor(secs / 60);
    const rem = (secs % 60).toFixed(1).padStart(4, "0");
    return `${m}m ${rem}s`;
  }

  function formatDateShort(tsSec: number): string {
    if (!tsSec) return "";
    const d = new Date(tsSec * 1000);
    return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  }
</script>

<div class="kana-shell">
  {#if phase === "setup"}
    <div class="kp-setup-grid">
      <div class="kp-config-col">
        <!-- Script & Run Mode Bar -->
        <section class="kp-card">
          <div class="kp-top-controls">
            <div class="kp-ctrl-group">
              <span class="kp-label">SCRIPT <Ja text="文字" class="lbl-ja" /></span>
              <div class="kp-seg">
                <button
                  type="button"
                  class:active={script === "hiragana"}
                  onclick={() => (script = "hiragana")}
                >
                  Hiragana <Ja text="あ" class="seg-ja" />
                </button>
                <button
                  type="button"
                  class:active={script === "katakana"}
                  onclick={() => (script = "katakana")}
                >
                  Katakana <Ja text="ア" class="seg-ja" />
                </button>
                <button
                  type="button"
                  class:active={script === "mixed"}
                  onclick={() => (script = "mixed")}
                >
                  Mixed <Ja text="あア" class="seg-ja" />
                </button>
              </div>
            </div>

            <div class="kp-ctrl-group">
              <span class="kp-label">RUN MODE <Ja text="モード" class="lbl-ja" /></span>
              <div class="kp-seg">
                <button
                  type="button"
                  class:active={runMode === "kana_full"}
                  onclick={() => (runMode = "kana_full")}
                >
                  <Icon name="layers" size={13} /> Full-Set Run
                </button>
                <button
                  type="button"
                  class:active={runMode === "kana_blitz"}
                  onclick={() => (runMode = "kana_blitz")}
                >
                  <Icon name="zap" size={13} /> 60s Time Attack
                </button>
              </div>
            </div>
          </div>

          <div class="kp-options-row">
            <label class="kp-toggle">
              <input type="checkbox" bind:checked={fontMix} />
              <span>Font Mix <small>(Sans / Mincho / Gothic)</small></span>
            </label>
            <label class="kp-toggle">
              <input type="checkbox" bind:checked={autoPronounce} />
              <span>Auto-Pronounce <small>(play audio on each kana)</small></span>
            </label>
          </div>

          <div class="kp-presets">
            <span class="kp-label">QUICK PRESETS</span>
            <div class="kp-preset-pills">
              <button
                type="button"
                class="preset-pill"
                class:active={isPresetActive(BASIC_ROW_IDS)}
                onclick={() => applyPreset(BASIC_ROW_IDS)}
              >
                <span>All Basic ({script === "mixed" ? 92 : 46})</span>
                {#if presetBestScore(BASIC_ROW_IDS) !== null}
                  <span class="pb-chip">★ {presetBestScore(BASIC_ROW_IDS)?.toLocaleString()}</span>
                {/if}
              </button>
              <button
                type="button"
                class="preset-pill"
                class:active={isPresetActive([...BASIC_ROW_IDS, ...DAKUTEN_ROW_IDS])}
                onclick={() => applyPreset([...BASIC_ROW_IDS, ...DAKUTEN_ROW_IDS])}
              >
                <span>Basic + Dakuten ({script === "mixed" ? 142 : 71})</span>
                {#if presetBestScore([...BASIC_ROW_IDS, ...DAKUTEN_ROW_IDS]) !== null}
                  <span class="pb-chip"
                    >★ {presetBestScore([...BASIC_ROW_IDS, ...DAKUTEN_ROW_IDS])?.toLocaleString()}</span
                  >
                {/if}
              </button>
              <button
                type="button"
                class="preset-pill"
                class:active={isPresetActive(ALL_ROW_IDS)}
                onclick={() => applyPreset(ALL_ROW_IDS)}
              >
                <span>All + Combos ({script === "mixed" ? 208 : 104})</span>
                {#if presetBestScore(ALL_ROW_IDS) !== null}
                  <span class="pb-chip">★ {presetBestScore(ALL_ROW_IDS)?.toLocaleString()}</span>
                {/if}
              </button>
              <button
                type="button"
                class="preset-pill"
                class:active={isPresetActive(DAKUTEN_ROW_IDS)}
                onclick={() => applyPreset(DAKUTEN_ROW_IDS)}
              >
                Dakuten Only
              </button>
              <button
                type="button"
                class="preset-pill"
                class:active={isPresetActive(COMBO_ROW_IDS)}
                onclick={() => applyPreset(COMBO_ROW_IDS)}
              >
                Combos Only
              </button>
              <button
                type="button"
                class="preset-pill clear"
                onclick={() => (selectedRows = [])}
              >
                Clear
              </button>
            </div>
          </div>
        </section>

        <!-- RealKana-Style Row Selector Grid -->
        <section class="kp-card kp-rows-card">
          <div class="row-group">
            <div class="row-group-head">
              <h3>Basic Kana <Ja text="清音" class="rg-ja" /></h3>
              <span class="rg-count">46 per script</span>
            </div>
            <div class="row-grid">
              {#each basicRows as row (row.id)}
                {@const active = selectedRowSet.has(row.id)}
                <button
                  type="button"
                  class="kana-row-btn"
                  class:active
                  onclick={() => toggleRow(row.id)}
                  aria-pressed={active}
                >
                  <span class="kr-glyphs">
                    {#each script === "katakana" ? row.katakana : row.hiragana as g}
                      <Ja text={g.kana} />
                    {/each}
                  </span>
                  {#if script === "mixed"}
                    <span class="kr-glyphs sub">
                      {#each row.katakana as g}
                        <Ja text={g.kana} />
                      {/each}
                    </span>
                  {/if}
                  <span class="kr-label">{row.label}-row</span>
                </button>
              {/each}
            </div>
          </div>

          <div class="row-group">
            <div class="row-group-head">
              <h3>Dakuten &amp; Handakuten <Ja text="濁音・半濁音" class="rg-ja" /></h3>
              <span class="rg-count">25 per script</span>
            </div>
            <div class="row-grid">
              {#each dakutenRows as row (row.id)}
                {@const active = selectedRowSet.has(row.id)}
                <button
                  type="button"
                  class="kana-row-btn"
                  class:active
                  onclick={() => toggleRow(row.id)}
                  aria-pressed={active}
                >
                  <span class="kr-glyphs">
                    {#each script === "katakana" ? row.katakana : row.hiragana as g}
                      <Ja text={g.kana} />
                    {/each}
                  </span>
                  {#if script === "mixed"}
                    <span class="kr-glyphs sub">
                      {#each row.katakana as g}
                        <Ja text={g.kana} />
                      {/each}
                    </span>
                  {/if}
                  <span class="kr-label">{row.label}-row</span>
                </button>
              {/each}
            </div>
          </div>

          <div class="row-group">
            <div class="row-group-head">
              <h3>Combos / Yōon <Ja text="拗音" class="rg-ja" /></h3>
              <span class="rg-count">33 per script</span>
            </div>
            <div class="row-grid combo">
              {#each comboRows as row (row.id)}
                {@const active = selectedRowSet.has(row.id)}
                <button
                  type="button"
                  class="kana-row-btn"
                  class:active
                  onclick={() => toggleRow(row.id)}
                  aria-pressed={active}
                >
                  <span class="kr-glyphs combo-g">
                    {#each script === "katakana" ? row.katakana : row.hiragana as g}
                      <Ja text={g.kana} />
                    {/each}
                  </span>
                  {#if script === "mixed"}
                    <span class="kr-glyphs sub combo-g">
                      {#each row.katakana as g}
                        <Ja text={g.kana} />
                      {/each}
                    </span>
                  {/if}
                  <span class="kr-label">{row.label}</span>
                </button>
              {/each}
            </div>
          </div>
        </section>
      </div>

      <!-- Sticky Right Launch & Highscore Panel -->
      <aside class="kp-side-col">
        <div class="kp-card kp-launch-card">
          <div class="launch-eyebrow">
            {runMode === "kana_full" ? "FULL-SET RUN" : "60-SECOND TIME ATTACK"}
          </div>
          <h2 class="launch-title">{describePresetKey(presetKey)}</h2>
          <p class="launch-meta">
            <strong>{selectedPool.length}</strong> kana selected across
            <strong>{selectedRows.length}</strong>
            {selectedRows.length === 1 ? "row" : "rows"}
          </p>

          {#if currentPersonalBest}
            <div class="pb-banner">
              <Icon name="trophy" size={16} />
              <div class="pb-banner-txt">
                <span class="pb-lbl">Personal Best</span>
                <strong>{currentPersonalBest.bestScore.toLocaleString()} pts</strong>
                <small>
                  {Math.round(currentPersonalBest.bestAccuracyPct)}% acc ·
                  {formatDuration(currentPersonalBest.bestDurationMs)} ·
                  {currentPersonalBest.plays} {currentPersonalBest.plays === 1 ? "run" : "runs"}
                </small>
              </div>
            </div>
          {:else}
            <div class="pb-banner empty">
              <Icon name="trophy" size={16} />
              <span>No high score yet for this selection — set the first record!</span>
            </div>
          {/if}

          <button
            type="button"
            class="btn-start"
            disabled={selectedPool.length === 0}
            onclick={() => startRun()}
          >
            <Icon name="play" size={16} />
            <span>
              {runMode === "kana_full"
                ? `Start Practice (${selectedPool.length} kana)`
                : "Start 60s Time Attack"}
            </span>
          </button>

          <div class="kp-hints">
            <span>Type romaji — auto-advances instantly</span>
            <span><kbd>Space</kbd> reveals answer &amp; advances</span>
            <span>Accepts Hepburn &amp; Kunrei-shiki (<code>shi/si</code>, <code>tsu/tu</code>)</span>
          </div>
        </div>

        <div class="kp-card kp-board-card">
          <div class="board-head">
            <h3><Icon name="trophy" size={15} /> Top Scores</h3>
            <span class="board-sub">{runMode === "kana_full" ? "Full-Set" : "60s Blitz"}</span>
          </div>

          {#if loadingBoard}
            <p class="board-empty">Loading scores…</p>
          {:else if previewBoard.length === 0}
            <p class="board-empty">Complete a run on this preset to start your leaderboard.</p>
          {:else}
            <ol class="board-list">
              {#each previewBoard.slice(0, 8) as row, i (row.id)}
                <li class="board-row" class:gold={i === 0} class:silver={i === 1} class:bronze={i === 2}>
                  <span class="b-rank">#{i + 1}</span>
                  <span class="b-score">{row.score.toLocaleString()}</span>
                  <span class="b-meta">
                    {Math.round(row.accuracyPct)}% · {row.avgMs}ms
                  </span>
                  <span class="b-date">{formatDateShort(row.createdAt)}</span>
                </li>
              {/each}
            </ol>
          {/if}
        </div>
      </aside>
    </div>
  {:else if phase === "active" && currentItem}
    <!-- Active RealKana-style Typing Stage -->
    <div class="kp-active-wrap">
      <div class="kp-hud">
        <button type="button" class="hud-exit" onclick={exitToSetup}>
          <Icon name="chevron-left" size={15} /> Change Rows
        </button>

        <div class="hud-stats">
          {#if runMode === "kana_blitz" && !isDrill}
            <div class="hud-pill timer" class:urgent={blitzRemainingMs <= 10_000}>
              <Icon name="zap" size={13} />
              <span>{(blitzRemainingMs / 1000).toFixed(1)}s</span>
            </div>
            <div class="hud-pill">
              <span>Cleared: <strong>{correctCount}</strong></span>
            </div>
          {:else}
            <div class="hud-pill">
              <span><strong>{queueIdx + 1}</strong> / {queue.length}</span>
            </div>
            <div class="hud-pill timer">
              <span>{formatDuration(elapsedMs)}</span>
            </div>
          {/if}

          <div class="hud-pill streak" class:hot={streak >= 10}>
            <Icon name="flame" size={13} />
            <span>{streak}</span>
          </div>

          <div class="hud-pill">
            <span>{liveAccuracy}%</span>
          </div>
        </div>
      </div>

      {#if runMode === "kana_full" || isDrill}
        <div class="kp-progress-track">
          <div
            class="kp-progress-fill"
            style={`width: ${Math.min(100, Math.round((queueIdx / Math.max(1, queue.length)) * 100))}%`}
          ></div>
        </div>
      {:else}
        <div class="kp-progress-track">
          <div
            class="kp-progress-fill blitz"
            style={`width: ${Math.min(100, Math.round((blitzRemainingMs / BLITZ_DURATION_MS) * 100))}%`}
          ></div>
        </div>
      {/if}

      <div
        class="kp-stage-card"
        class:flash-correct={feedback === "correct"}
        class:flash-wrong={feedback === "wrong"}
        class:flash-revealed={feedback === "revealed"}
      >
        <div class="stage-meta">
          <span class="script-tag">
            {currentItem.script === "hiragana" ? "HIRAGANA" : "KATAKANA"}
            {#if isDrill} · DRILL{/if}
          </span>
          <button
            type="button"
            class="audio-btn"
            onclick={() => currentItem && speakJapanese(currentItem.kana)}
            title="Hear pronunciation"
            aria-label="Hear pronunciation"
          >
            <Icon name="volume" size={16} />
          </button>
        </div>

        {#key `${currentItem.id}-${queueIdx}-${wrongFlashNonce}`}
          <div
            class="kana-glyph"
            class:shake={feedback === "wrong"}
            style={`font-family: ${KANA_FONT_FAMILIES[activeFont]}`}
          >
            {currentItem.kana}
          </div>
        {/key}

        <div class="stage-feedback-slot">
          {#if feedback === "revealed"}
            <div class="reveal-pill">
              <strong>{revealAnswer}</strong>
              {#if revealAlt.length > 0}
                <span class="reveal-alt">({revealAlt.join(" / ")})</span>
              {/if}
            </div>
          {:else if feedback === "wrong"}
            <span class="wrong-hint">Not quite — type again or press <kbd>Space</kbd></span>
          {:else}
            <span class="idle-hint">Type the romaji · <kbd>Space</kbd> to reveal</span>
          {/if}
        </div>

        <div class="input-box-wrap">
          <input
            bind:this={inputEl}
            type="text"
            class="romaji-input"
            class:is-wrong={feedback === "wrong"}
            value={typed}
            oninput={(e) => handleInputChange(e.currentTarget.value, e.currentTarget)}
            onkeydown={handleInputKeydown}
            placeholder="romaji..."
            autocomplete="off"
            autocapitalize="off"
            autocorrect="off"
            spellcheck="false"
            aria-label="Type romaji for this kana"
          />
          <button
            type="button"
            class="reveal-btn"
            onclick={handleRevealSkip}
            title="Show answer and move on (Space)"
          >
            Reveal <kbd>Space</kbd>
          </button>
        </div>
      </div>
    </div>
  {:else}
    <!-- Results & Highscore Leaderboard -->
    <div class="kp-results-wrap">
      <div class="kp-card results-hero">
        {#if submitResult?.isNewHighScore}
          <div class="highscore-banner">
            <Icon name="trophy" size={18} />
            <span>
              NEW HIGH SCORE!
              {#if submitResult.previousBest !== null}
                (+{(finalScore - submitResult.previousBest).toLocaleString()} pts)
              {/if}
            </span>
          </div>
        {:else if isDrill}
          <div class="drill-banner">Missed-Kana Practice Drill Complete</div>
        {/if}

        <div class="results-title-row">
          <div>
            <h2>{describePresetKey(presetKey)}</h2>
            <p class="results-sub">
              {runMode === "kana_full" ? "Full-Set Run" : "60s Time Attack"}
              {#if submitResult && !isDrill}
                · Ranked <strong>#{submitResult.rank}</strong> on your board
              {/if}
            </p>
          </div>
          <div class="big-score">
            <span class="bs-val">{finalScore.toLocaleString()}</span>
            <span class="bs-lbl">SCORE</span>
          </div>
        </div>

        <div class="stat-tiles">
          <div class="stat-tile">
            <span class="st-val">{finalAccuracy.toFixed(1)}%</span>
            <span class="st-lbl">Accuracy</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{formatDuration(finalDurationMs)}</span>
            <span class="st-lbl">Time</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{finalAvgMs} ms</span>
            <span class="st-lbl">Avg / Kana</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{correctCount}</span>
            <span class="st-lbl">Correct</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{bestStreak}</span>
            <span class="st-lbl">Best Streak</span>
          </div>
          <div class="stat-tile" class:warn={wrongCount + revealedCount > 0}>
            <span class="st-val">{wrongCount + revealedCount}</span>
            <span class="st-lbl">Mistakes</span>
          </div>
        </div>

        <div class="results-actions">
          <button type="button" class="btn-start" onclick={() => startRun()}>
            <Icon name="refresh" size={15} /> Play Again
          </button>
          {#if missedList.length > 0}
            <button
              type="button"
              class="btn-secondary"
              onclick={() => startRun(missedList.map((m) => m.item))}
            >
              <Icon name="sparkles" size={15} /> Drill Missed Kana ({missedList.length})
            </button>
          {/if}
          <button type="button" class="btn-ghost" onclick={exitToSetup}>
            Change Rows
          </button>
        </div>
      </div>

      <div class="results-lower">
        <section class="kp-card">
          <div class="board-head">
            <h3>Weakest Kana</h3>
            <span class="board-sub">Click any kana to hear it</span>
          </div>
          {#if missedList.length === 0}
            <div class="perfect-box">
              <Icon name="check" size={18} />
              <span>Flawless run! Zero mistakes across all {correctCount} kana.</span>
            </div>
          {:else}
            <div class="weak-chips">
              {#each missedList as entry (entry.item.id)}
                <button
                  type="button"
                  class="weak-chip"
                  onclick={() => speakJapanese(entry.item.kana)}
                  title="Click to hear pronunciation"
                >
                  <span class="wc-kana">{entry.item.kana}</span>
                  <span class="wc-romaji">{entry.item.displayRomaji}</span>
                  <span class="wc-count">{entry.misses}×</span>
                </button>
              {/each}
            </div>
          {/if}
        </section>

        <section class="kp-card">
          <div class="board-head">
            <h3><Icon name="trophy" size={15} /> Top-10 Highscores</h3>
            <span class="board-sub">{describePresetKey(presetKey)}</span>
          </div>

          {#if submittingScore}
            <p class="board-empty">Saving score…</p>
          {:else if isDrill}
            <p class="board-empty">
              Custom missed-kana drills don't alter preset leaderboards. Run a full preset to chase your high score!
            </p>
          {:else if previewBoard.length === 0}
            <p class="board-empty">No scores recorded yet.</p>
          {:else}
            <ol class="board-list full">
              {#each previewBoard as row, i (row.id)}
                <li
                  class="board-row"
                  class:gold={i === 0}
                  class:silver={i === 1}
                  class:bronze={i === 2}
                  class:is-current={submitResult?.entry.id === row.id}
                >
                  <span class="b-rank">#{i + 1}</span>
                  <span class="b-score">{row.score.toLocaleString()}</span>
                  <span class="b-meta">
                    {Math.round(row.accuracyPct)}% · {formatDuration(row.durationMs)} · {row.avgMs}ms
                  </span>
                  <span class="b-streak">🔥 {row.bestStreak}</span>
                  <span class="b-date">{formatDateShort(row.createdAt)}</span>
                </li>
              {/each}
            </ol>
          {/if}
        </section>
      </div>
    </div>
  {/if}
</div>

<style>
  .kana-shell {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .kp-setup-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 340px;
    gap: 18px;
    align-items: start;
  }
  @media (max-width: 1080px) {
    .kp-setup-grid {
      grid-template-columns: 1fr;
    }
  }
  .kp-config-col,
  .kp-side-col {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .kp-side-col {
    position: sticky;
    top: calc(var(--nav-h) + var(--nav-inset) + 14px);
  }
  .kp-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 16px;
    padding: 18px 20px;
    box-shadow: var(--shadow-sm);
  }
  .kp-top-controls {
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
    justify-content: space-between;
  }
  .kp-ctrl-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .kp-label {
    font-family: var(--font-label);
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.1em;
    color: var(--text-3);
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .kp-label :global(.lbl-ja) {
    font-weight: 500;
    opacity: 0.75;
  }
  .kp-seg {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 4px;
    border-radius: 11px;
    background: var(--bg-2);
    border: 1px solid var(--border);
  }
  .kp-seg button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 12px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-2);
    font-family: inherit;
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    transition: all 130ms var(--ease);
  }
  .kp-seg button:hover {
    color: var(--text);
  }
  .kp-seg button.active {
    background: var(--surface-3);
    color: var(--text);
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.25);
  }
  .kp-seg :global(.seg-ja) {
    opacity: 0.7;
    font-size: 11.5px;
  }
  .kp-options-row {
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  .kp-toggle {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--text);
    cursor: pointer;
    user-select: none;
  }
  .kp-toggle input {
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
    cursor: pointer;
  }
  .kp-toggle small {
    color: var(--text-3);
    font-size: 11.5px;
  }
  .kp-presets {
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .kp-preset-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }
  .preset-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 11px;
    border-radius: 99px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    font-family: inherit;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: all 130ms var(--ease);
  }
  .preset-pill:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }
  .preset-pill.active {
    border-color: rgba(168, 85, 247, 0.65);
    background: rgba(168, 85, 247, 0.16);
    color: #f3e8ff;
  }
  .preset-pill.clear {
    color: var(--text-3);
  }
  .preset-pill.clear:hover {
    color: #fca5a5;
    border-color: rgba(248, 113, 113, 0.45);
  }
  .pb-chip {
    font-size: 10.5px;
    font-weight: 800;
    padding: 1px 6px;
    border-radius: 99px;
    background: rgba(250, 204, 21, 0.18);
    color: #fde047;
    font-variant-numeric: tabular-nums;
  }

  /* Row Grid */
  .kp-rows-card {
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  .row-group {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .row-group-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
  }
  .row-group-head h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 800;
    color: var(--text);
    display: inline-flex;
    align-items: baseline;
    gap: 7px;
  }
  .row-group-head :global(.rg-ja) {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-3);
  }
  .rg-count {
    font-size: 11.5px;
    color: var(--text-3);
  }
  .row-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(142px, 1fr));
    gap: 8px;
  }
  .row-grid.combo {
    grid-template-columns: repeat(auto-fill, minmax(126px, 1fr));
  }
  .kana-row-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    padding: 11px 8px 9px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    cursor: pointer;
    transition: all 140ms var(--ease);
    font-family: inherit;
  }
  .kana-row-btn:hover {
    border-color: var(--border-strong);
    color: var(--text);
    transform: translateY(-1px);
  }
  .kana-row-btn.active {
    border-color: rgba(168, 85, 247, 0.7);
    background: linear-gradient(155deg, rgba(168, 85, 247, 0.19), rgba(236, 72, 153, 0.1));
    color: var(--text);
    box-shadow: 0 0 0 1px rgba(168, 85, 247, 0.25) inset;
  }
  .kr-glyphs {
    display: inline-flex;
    gap: 5px;
    font-size: 16px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }
  .kr-glyphs.combo-g {
    font-size: 13.5px;
    gap: 4px;
  }
  .kr-glyphs.sub {
    font-size: 12px;
    opacity: 0.65;
  }
  .kr-label {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-3);
    margin-top: 2px;
  }
  .kana-row-btn.active .kr-label {
    color: #d8b4fe;
  }

  /* Launch panel */
  .kp-launch-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .launch-eyebrow {
    font-family: var(--font-label);
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.12em;
    color: #c084fc;
  }
  .launch-title {
    margin: 0;
    font-size: 20px;
    font-weight: 800;
    color: var(--text);
  }
  .launch-meta {
    margin: 0;
    font-size: 13px;
    color: var(--text-2);
  }
  .pb-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 12px;
    border-radius: 12px;
    background: rgba(250, 204, 21, 0.1);
    border: 1px solid rgba(250, 204, 21, 0.28);
    color: #fde047;
    font-size: 12.5px;
  }
  .pb-banner.empty {
    background: var(--bg-2);
    border-color: var(--border);
    color: var(--text-3);
  }
  .pb-banner-txt {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .pb-lbl {
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    opacity: 0.85;
  }
  .pb-banner-txt strong {
    font-size: 16px;
    color: #fef08a;
  }
  .pb-banner-txt small {
    font-size: 11px;
    color: var(--text-2);
  }
  .btn-start {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 12px 18px;
    border-radius: 12px;
    border: none;
    background: var(--cta);
    color: var(--on-cta);
    font-family: inherit;
    font-size: 13.5px;
    font-weight: 800;
    cursor: pointer;
    box-shadow: var(--neon-glow);
    transition: transform 130ms var(--ease), filter 130ms var(--ease);
  }
  .btn-start:hover:not(:disabled) {
    filter: brightness(1.08);
    transform: translateY(-1px);
  }
  .btn-start:disabled {
    opacity: 0.45;
    cursor: not-allowed;
    box-shadow: none;
  }
  .kp-hints {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding-top: 6px;
    font-size: 11.5px;
    color: var(--text-3);
  }
  .kp-hints kbd,
  .stage-feedback-slot kbd,
  .reveal-btn kbd {
    display: inline-block;
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--surface-3);
    border: 1px solid var(--border-strong);
    font-family: inherit;
    font-size: 10.5px;
    font-weight: 700;
    color: var(--text);
  }
  .kp-hints code {
    font-size: 11px;
    color: #c4b5fd;
  }

  /* Leaderboard */
  .board-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 10px;
  }
  .board-head h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 800;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .board-sub {
    font-size: 11.5px;
    color: var(--text-3);
  }
  .board-empty {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-3);
    line-height: 1.5;
  }
  .board-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .board-row {
    display: grid;
    grid-template-columns: 30px auto 1fr auto;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border-radius: 10px;
    background: var(--bg-2);
    border: 1px solid transparent;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .board-list.full .board-row {
    grid-template-columns: 32px 84px 1fr 56px 56px;
  }
  .board-row.gold .b-rank { color: #fde047; font-weight: 900; }
  .board-row.silver .b-rank { color: #e2e8f0; font-weight: 800; }
  .board-row.bronze .b-rank { color: #fdba74; font-weight: 800; }
  .board-row.is-current {
    border-color: rgba(168, 85, 247, 0.75);
    background: rgba(168, 85, 247, 0.14);
  }
  .b-rank { color: var(--text-3); font-weight: 700; }
  .b-score { font-weight: 800; color: var(--text); }
  .b-meta { color: var(--text-2); text-align: right; }
  .b-streak { color: #fb923c; font-weight: 700; text-align: right; }
  .b-date { color: var(--text-3); font-size: 11px; text-align: right; }

  /* Active Stage */
  .kp-active-wrap {
    max-width: 720px;
    width: 100%;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .kp-hud {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .hud-exit {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 7px 12px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-2);
    font-family: inherit;
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
  }
  .hud-exit:hover { color: var(--text); border-color: var(--border-strong); }
  .hud-stats {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .hud-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 11px;
    border-radius: 99px;
    background: var(--surface);
    border: 1px solid var(--border);
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .hud-pill strong { color: var(--text); }
  .hud-pill.timer { color: #c4b5fd; }
  .hud-pill.timer.urgent {
    border-color: rgba(248, 113, 113, 0.7);
    background: rgba(248, 113, 113, 0.14);
    color: #fca5a5;
  }
  .hud-pill.streak.hot {
    border-color: rgba(251, 146, 60, 0.6);
    background: rgba(251, 146, 60, 0.14);
    color: #fdba74;
  }
  .kp-progress-track {
    height: 6px;
    border-radius: 99px;
    background: var(--surface-2);
    overflow: hidden;
  }
  .kp-progress-fill {
    height: 100%;
    border-radius: 99px;
    background: var(--cta);
    transition: width 160ms var(--ease);
  }
  .kp-progress-fill.blitz {
    transition: width 80ms linear;
  }
  .kp-stage-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 22px;
    padding: 26px 32px 34px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 18px;
    box-shadow: var(--shadow-md);
    transition: border-color 140ms var(--ease), box-shadow 140ms var(--ease);
  }
  .kp-stage-card.flash-correct {
    border-color: rgba(52, 211, 153, 0.75);
    box-shadow: 0 0 28px rgba(52, 211, 153, 0.22);
  }
  .kp-stage-card.flash-wrong {
    border-color: rgba(248, 113, 113, 0.85);
    box-shadow: 0 0 28px rgba(248, 113, 113, 0.24);
  }
  .kp-stage-card.flash-revealed {
    border-color: rgba(251, 191, 36, 0.8);
    box-shadow: 0 0 26px rgba(251, 191, 36, 0.2);
  }
  .stage-meta {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .script-tag {
    font-family: var(--font-label);
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.14em;
    color: var(--text-3);
  }
  .audio-btn {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: all 130ms var(--ease);
  }
  .audio-btn:hover {
    color: var(--text);
    border-color: rgba(168, 85, 247, 0.65);
    background: rgba(168, 85, 247, 0.14);
  }
  .kana-glyph {
    font-size: clamp(84px, 13vw, 126px);
    line-height: 1.08;
    font-weight: 700;
    color: var(--text);
    user-select: none;
    padding: 8px 0;
  }
  .kana-glyph.shake {
    animation: kana-shake 280ms ease;
    color: #fca5a5;
  }
  @keyframes kana-shake {
    0%, 100% { transform: translateX(0); }
    20% { transform: translateX(-10px); }
    45% { transform: translateX(9px); }
    70% { transform: translateX(-6px); }
    88% { transform: translateX(4px); }
  }
  .stage-feedback-slot {
    min-height: 30px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .idle-hint {
    font-size: 12.5px;
    color: var(--text-3);
  }
  .wrong-hint {
    font-size: 12.5px;
    font-weight: 700;
    color: #fca5a5;
  }
  .reveal-pill {
    display: inline-flex;
    align-items: baseline;
    gap: 8px;
    padding: 5px 14px;
    border-radius: 99px;
    background: rgba(251, 191, 36, 0.16);
    border: 1px solid rgba(251, 191, 36, 0.45);
    color: #fde68a;
    font-size: 15px;
  }
  .reveal-alt {
    font-size: 12px;
    opacity: 0.8;
  }
  .input-box-wrap {
    width: 100%;
    max-width: 400px;
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .romaji-input {
    flex: 1;
    height: 48px;
    border-radius: 13px;
    border: 1.5px solid var(--border-strong);
    background: var(--bg-2);
    color: var(--text);
    font-family: inherit;
    font-size: 20px;
    font-weight: 700;
    text-align: center;
    letter-spacing: 0.06em;
    outline: none;
    transition: border-color 120ms var(--ease), box-shadow 120ms var(--ease);
  }
  .romaji-input:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(168, 85, 247, 0.22);
  }
  .romaji-input.is-wrong {
    border-color: #f87171;
    box-shadow: 0 0 0 3px rgba(248, 113, 113, 0.22);
  }
  .reveal-btn {
    height: 48px;
    padding: 0 14px;
    border-radius: 13px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
    font-family: inherit;
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }
  .reveal-btn:hover { color: var(--text); border-color: var(--border-strong); }

  /* Results */
  .kp-results-wrap {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .results-hero {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .highscore-banner {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    align-self: flex-start;
    padding: 7px 14px;
    border-radius: 99px;
    background: linear-gradient(135deg, rgba(250, 204, 21, 0.22), rgba(249, 115, 22, 0.18));
    border: 1px solid rgba(250, 204, 21, 0.55);
    color: #fef08a;
    font-size: 12.5px;
    font-weight: 800;
    letter-spacing: 0.05em;
  }
  .drill-banner {
    display: inline-flex;
    align-self: flex-start;
    padding: 5px 12px;
    border-radius: 99px;
    background: rgba(168, 85, 247, 0.16);
    border: 1px solid rgba(168, 85, 247, 0.45);
    color: #e9d5ff;
    font-size: 12px;
    font-weight: 700;
  }
  .results-title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }
  .results-title-row h2 {
    margin: 0;
    font-size: 24px;
    font-weight: 800;
  }
  .results-sub {
    margin: 4px 0 0;
    font-size: 13px;
    color: var(--text-2);
  }
  .big-score {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
  }
  .bs-val {
    font-size: 38px;
    font-weight: 900;
    line-height: 1;
    background: var(--cta);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
    font-variant-numeric: tabular-nums;
  }
  .bs-lbl {
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.14em;
    color: var(--text-3);
    margin-top: 3px;
  }
  .stat-tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
    gap: 10px;
  }
  .stat-tile {
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-2);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .stat-tile.warn {
    border-color: rgba(248, 113, 113, 0.4);
  }
  .st-val {
    font-size: 18px;
    font-weight: 800;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .st-lbl {
    font-size: 11px;
    color: var(--text-3);
    font-weight: 600;
  }
  .results-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .btn-secondary {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 11px 16px;
    border-radius: 12px;
    border: 1px solid rgba(168, 85, 247, 0.55);
    background: rgba(168, 85, 247, 0.16);
    color: #f3e8ff;
    font-family: inherit;
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
  }
  .btn-secondary:hover { background: rgba(168, 85, 247, 0.26); }
  .btn-ghost {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 11px 16px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    font-family: inherit;
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
  }
  .btn-ghost:hover { color: var(--text); border-color: var(--border-strong); }

  .results-lower {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr);
    gap: 18px;
    align-items: start;
  }
  @media (max-width: 960px) {
    .results-lower { grid-template-columns: 1fr; }
  }
  .perfect-box {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px;
    border-radius: 12px;
    background: rgba(52, 211, 153, 0.1);
    border: 1px solid rgba(52, 211, 153, 0.35);
    color: #a7f3d0;
    font-size: 13px;
    font-weight: 600;
  }
  .weak-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .weak-chip {
    display: inline-flex;
    align-items: baseline;
    gap: 7px;
    padding: 8px 12px;
    border-radius: 11px;
    border: 1px solid rgba(248, 113, 113, 0.35);
    background: rgba(248, 113, 113, 0.08);
    color: var(--text);
    cursor: pointer;
    font-family: inherit;
    transition: transform 120ms var(--ease), border-color 120ms var(--ease);
  }
  .weak-chip:hover {
    transform: translateY(-1px);
    border-color: rgba(248, 113, 113, 0.65);
  }
  .wc-kana { font-size: 20px; font-weight: 700; }
  .wc-romaji { font-size: 13px; font-weight: 700; color: #fca5a5; }
  .wc-count { font-size: 11px; color: var(--text-3); font-weight: 700; }
</style>
