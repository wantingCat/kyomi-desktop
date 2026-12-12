<script lang="ts">
  import { tick } from "svelte";
  import {
    api,
    type ImmersionContextItem,
    type ImmersionOverview,
    type ImmersionWordItem,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { clock } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import { isMoraHigh, speakJapanese, splitMoras } from "$lib/ja";
  import { romajiToHiragana, shouldConvertRomaji } from "$lib/romaji";
  import {
    CARD_STYLE_DESCRIPTIONS,
    buildStudyDeck,
    createSessionQueue,
    isReadingAnswerCorrect,
    nextGoodIntervalLabel,
    popNextSessionCard,
    requeueAgainCard,
    type SessionCard,
    type StudyAnswerMode,
    type StudyCardStyle,
    type StudyDeckPreset,
  } from "$lib/srs";

  let {
    overview,
    customPool = null,
    onClearCustomPool,
    onRefresh,
    ankiEnabled = false,
    onMineWord,
    miningWordId = null,
  }: {
    overview: ImmersionOverview;
    customPool?: ImmersionWordItem[] | null;
    onClearCustomPool?: () => void;
    onRefresh: () => Promise<void>;
    ankiEnabled?: boolean;
    onMineWord?: (word: ImmersionWordItem) => void;
    miningWordId?: number | null;
  } = $props();

  let preset = $state<StudyDeckPreset>("due");
  let answerMode = $state<StudyAnswerMode>("flashcard");
  let sessionSize = $state<number | null>(20);
  let selectedShowId = $state<number | null>(null);
  let tooltipOpen = $state<StudyCardStyle | null>(null);

  // Active session state
  let phase = $state<"setup" | "active" | "summary">("setup");
  let queue = $state<SessionCard[]>([]);
  let currentCard = $state<SessionCard | null>(null);
  let revealed = $state(false);
  let hintShown = $state(false);
  let totalPlanned = $state(0);
  let completedCount = $state(0);
  let firstTryGood = $state(0);
  let graduatedCount = $state(0);
  let missedWords = $state<ImmersionWordItem[]>([]);
  let ratingBusy = $state(false);
  let jumpingScene = $state(false);

  // Type-the-Reading input state
  let typedInput = $state("");
  let typedShake = $state(false);
  let typedCorrect = $state(false);
  let inputEl: HTMLInputElement | undefined = $state();

  const cardStyle = $derived<StudyCardStyle>(app.studyPrefs.cardStyle);
  const includeAnki = $derived(app.studyPrefs.includeAnkiInSelfTest);

  $effect(() => {
    if (customPool && customPool.length > 0 && phase === "setup") {
      preset = "custom";
    }
  });

  let showOptions = $derived.by(() => {
    const map = new Map<number, { anilistId: number; title: string; count: number }>();
    for (const w of overview.words) {
      if (w.status !== "learning") continue;
      const seen = new Set<number>();
      for (const c of w.contexts) {
        if (!c.anilistId || seen.has(c.anilistId)) continue;
        seen.add(c.anilistId);
        const existing = map.get(c.anilistId);
        if (existing) {
          existing.count++;
        } else {
          map.set(c.anilistId, {
            anilistId: c.anilistId,
            title: c.animeTitle || `Show #${c.anilistId}`,
            count: 1,
          });
        }
      }
    }
    return [...map.values()].sort((a, b) => b.count - a.count);
  });

  $effect(() => {
    if (preset === "show" && selectedShowId === null && showOptions.length > 0) {
      selectedShowId = showOptions[0].anilistId;
    }
  });

  let customIds = $derived(
    customPool && customPool.length > 0 ? new Set(customPool.map((w) => w.id)) : null,
  );

  let previewResult = $derived(
    buildStudyDeck(overview.words, {
      preset: preset === "custom" && !customIds ? "due" : preset,
      includeAnkiMined: includeAnki,
      showAnilistId: selectedShowId,
      customIds,
      limit: sessionSize,
    }),
  );

  let previewKana = $derived(
    shouldConvertRomaji(typedInput) ? romajiToHiragana(typedInput) : "",
  );

  let againWaitingCount = $derived(queue.filter((c) => c.requeuedUntilMs !== null).length);

  let primaryCtx = $derived<ImmersionContextItem | null>(
    currentCard?.word.contexts[0] ?? null,
  );

  function highlightSentence(
    sentence: string,
    matchedSurface: string,
    expression: string,
  ): { before: string; match: string; after: string } | null {
    const target =
      matchedSurface && sentence.includes(matchedSurface)
        ? matchedSurface
        : sentence.includes(expression)
          ? expression
          : "";
    if (!target) return null;
    const idx = sentence.indexOf(target);
    if (idx < 0) return null;
    return {
      before: sentence.slice(0, idx),
      match: target,
      after: sentence.slice(idx + target.length),
    };
  }

  async function startSession(overrideWords?: ImmersionWordItem[]) {
    const wordsToStudy = overrideWords ?? previewResult.deck;
    if (wordsToStudy.length === 0) return;

    const initialQueue = createSessionQueue(wordsToStudy);
    const { card, remaining } = popNextSessionCard(initialQueue, Date.now());
    queue = remaining;
    currentCard = card;
    totalPlanned = wordsToStudy.length;
    completedCount = 0;
    firstTryGood = 0;
    graduatedCount = 0;
    missedWords = [];
    revealed = false;
    hintShown = false;
    typedInput = "";
    typedShake = false;
    typedCorrect = false;
    phase = "active";

    if (answerMode === "type") {
      await tick();
      inputEl?.focus();
    }
  }

  function revealCard() {
    if (revealed) return;
    revealed = true;
    if (currentCard) {
      speakJapanese(currentCard.word.expression, undefined, currentCard.word.reading);
    }
  }

  function checkTypedReading() {
    if (!currentCard || revealed) return;
    if (!typedInput.trim()) return;
    if (isReadingAnswerCorrect(typedInput, currentCard.word)) {
      typedCorrect = true;
      revealCard();
    } else {
      typedShake = false;
      requestAnimationFrame(() => {
        typedShake = true;
      });
      setTimeout(() => {
        typedShake = false;
      }, 360);
    }
  }

  async function submitRating(rating: "again" | "good" | "known") {
    if (!currentCard || ratingBusy) return;
    ratingBusy = true;
    const card = currentCard;
    try {
      const updated = await api.recordWordReview(card.word.id, rating);
      const refreshedWord: ImmersionWordItem = {
        ...card.word,
        status: updated.status,
        srsReps: updated.srsReps,
        srsIntervalDays: updated.srsIntervalDays,
        nextReviewAt: updated.nextReviewAt,
        lastReviewedAt: updated.lastReviewedAt,
      };

      const nowMs = Date.now();
      let nextQueue = queue;

      if (rating === "again") {
        if (!missedWords.some((w) => w.id === refreshedWord.id)) {
          missedWords = [...missedWords, refreshedWord];
        }
        nextQueue = requeueAgainCard(
          queue,
          { ...card, word: refreshedWord },
          nowMs,
        );
      } else {
        completedCount++;
        if (card.againCount === 0) firstTryGood++;
        if (rating === "known") graduatedCount++;
      }

      const { card: nextCard, remaining } = popNextSessionCard(nextQueue, Date.now());
      queue = remaining;
      currentCard = nextCard;
      revealed = false;
      hintShown = false;
      typedInput = "";
      typedShake = false;
      typedCorrect = false;

      if (!nextCard) {
        phase = "summary";
        await onRefresh();
      } else if (answerMode === "type") {
        await tick();
        inputEl?.focus();
      }
    } catch (err) {
      app.toast(`Couldn't save review: ${err}`, "error");
    } finally {
      ratingBusy = false;
    }
  }

  async function jumpToScene(ctx: ImmersionContextItem) {
    if (!ctx.videoPath || !ctx.anilistId || !ctx.epKey || jumpingScene) return;
    jumpingScene = true;
    try {
      const targetSec = Math.max(0, (ctx.subStartSec ?? ctx.positionSec ?? 0) - 1.5);
      await api.playEpisode(ctx.anilistId, ctx.epKey, ctx.videoPath, targetSec);
      app.toast(`Jumping to ${ctx.animeTitle ?? "Episode"} · Ep ${ctx.epKey} (${clock(targetSec)})`, "info", 3500);
    } catch (err) {
      app.toast(`Couldn't open scene: ${err}`, "error");
    } finally {
      jumpingScene = false;
    }
  }

  function onWindowKey(e: KeyboardEvent) {
    if (phase !== "active" || !currentCard) return;
    const tag = (e.target as HTMLElement | null)?.tagName;
    const inInput = tag === "INPUT" || tag === "TEXTAREA";

    if (!revealed) {
      if (inInput) {
        if (e.key === "Enter") {
          e.preventDefault();
          checkTypedReading();
        } else if (e.key === " " && !typedInput.trim()) {
          e.preventDefault();
          revealCard();
        }
        return;
      }
      if (e.key === " " || e.key === "Enter") {
        e.preventDefault();
        revealCard();
      } else if (e.key.toLowerCase() === "h" && cardStyle === "vocab" && primaryCtx) {
        e.preventDefault();
        hintShown = true;
      } else if (e.key.toLowerCase() === "a") {
        e.preventDefault();
        speakJapanese(currentCard.word.expression, undefined, currentCard.word.reading);
      }
    } else if (!inInput) {
      if (e.key === "1") {
        e.preventDefault();
        void submitRating("again");
      } else if (e.key === "2" || e.key === " ") {
        e.preventDefault();
        void submitRating("good");
      } else if (e.key === "3") {
        e.preventDefault();
        void submitRating("known");
      } else if (e.key.toLowerCase() === "a") {
        e.preventDefault();
        speakJapanese(currentCard.word.expression, undefined, currentCard.word.reading);
      }
    }
  }

  function exitToSetup() {
    phase = "setup";
    void onRefresh();
  }
</script>

<svelte:window onkeydown={onWindowKey} />

<div class="st-wrap">
  {#if phase === "setup"}
    <section class="setup-card">
      <div class="setup-top">
        <div>
          <h2>Self-Test Session <span class="ja-cap" lang="ja">テスト設定</span></h2>
          <p class="muted">
            Zero-config spaced repetition built right on your anime lookups. Pick your card style and jump in.
          </p>
        </div>

        <label class="anki-skip-toggle" title="Skip words you have already exported to Anki so you don't double-review them">
          <input
            type="checkbox"
            checked={!includeAnki}
            onchange={(e) => app.setStudyIncludeAnki(!e.currentTarget.checked)}
          />
          <span>Skip Anki-mined words</span>
        </label>
      </div>

      <!-- Gold-Standard Animecards Card Style Selector with `?` Tooltips -->
      <div class="cfg-group">
        <div class="cfg-label-row">
          <span class="cfg-label">Card Style (Animecards Format)</span>
          <span class="cfg-hint">Hover or click ? to compare Vocab vs. Sentence cards</span>
        </div>

        <div class="style-grid">
          {#each (["vocab", "sentence"] as const) as styleKey}
            {@const meta = CARD_STYLE_DESCRIPTIONS[styleKey]}
            {@const active = cardStyle === styleKey}
            <div class="style-card-wrap">
              <button
                type="button"
                class="style-card"
                class:active
                onclick={() => app.setStudyCardStyle(styleKey)}
              >
                <div class="sc-head">
                  <strong>{meta.label}</strong>
                  {#if meta.badge}
                    <span class="rec-badge">{meta.badge}</span>
                  {/if}
                </div>
                <span class="sc-desc">{meta.summary}</span>
              </button>
              <button
                type="button"
                class="help-tip-btn"
                class:open={tooltipOpen === styleKey}
                aria-label={`Explain ${meta.label}`}
                title={meta.tooltip}
                onclick={(e) => {
                  e.stopPropagation();
                  tooltipOpen = tooltipOpen === styleKey ? null : styleKey;
                }}
              >
                <Icon name="help" size={16} />
              </button>
              {#if tooltipOpen === styleKey}
                <div class="tip-popover" role="tooltip">
                  <p>{meta.tooltip}</p>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </div>

      <div class="cfg-two-col">
        <div class="cfg-group">
          <span class="cfg-label">Answer Mode</span>
          <div class="pill-row">
            <button
              type="button"
              class="opt-pill"
              class:active={answerMode === "flashcard"}
              onclick={() => (answerMode = "flashcard")}
            >
              Flashcard Recall
            </button>
            <button
              type="button"
              class="opt-pill"
              class:active={answerMode === "type"}
              onclick={() => (answerMode = "type")}
            >
              Type-the-Reading
            </button>
          </div>
        </div>

        <div class="cfg-group">
          <span class="cfg-label">Session Size</span>
          <div class="pill-row">
            {#each [10, 20, 30, null] as sz}
              <button
                type="button"
                class="opt-pill"
                class:active={sessionSize === sz}
                onclick={() => (sessionSize = sz)}
              >
                {sz === null ? "All" : `${sz} cards`}
              </button>
            {/each}
          </div>
        </div>
      </div>

      <div class="cfg-group">
        <span class="cfg-label">Word Deck</span>
        <div class="pill-row">
          {#if customPool && customPool.length > 0}
            <button
              type="button"
              class="opt-pill"
              class:active={preset === "custom"}
              onclick={() => (preset = "custom")}
            >
              Selected from Bank ({customPool.length})
            </button>
          {/if}
          <button
            type="button"
            class="opt-pill"
            class:active={preset === "due"}
            onclick={() => {
              preset = "due";
              onClearCustomPool?.();
            }}
          >
            Due for Review ({overview.dueWordsCount})
          </button>
          <button
            type="button"
            class="opt-pill"
            class:active={preset === "leeches"}
            onclick={() => {
              preset = "leeches";
              onClearCustomPool?.();
            }}
          >
            Repeat Lookups (2×+)
          </button>
          <button
            type="button"
            class="opt-pill"
            class:active={preset === "recent"}
            onclick={() => {
              preset = "recent";
              onClearCustomPool?.();
            }}
          >
            Recently Looked Up
          </button>
          {#if showOptions.length > 0}
            <button
              type="button"
              class="opt-pill"
              class:active={preset === "show"}
              onclick={() => {
                preset = "show";
                onClearCustomPool?.();
              }}
            >
              By Show
            </button>
          {/if}
        </div>

        {#if preset === "show" && showOptions.length > 0}
          <select class="show-select" bind:value={selectedShowId}>
            {#each showOptions as s (s.anilistId)}
              <option value={s.anilistId}>{s.title} ({s.count} tracked words)</option>
            {/each}
          </select>
        {/if}
      </div>

      <div class="setup-footer">
        <div class="deck-status">
          <strong>{previewResult.deck.length} card{previewResult.deck.length === 1 ? "" : "s"} ready</strong>
          {#if previewResult.skippedAnkiCount > 0}
            <span class="muted">
              · Skipping {previewResult.skippedAnkiCount} word{previewResult.skippedAnkiCount === 1 ? "" : "s"} already mined to Anki
            </span>
          {/if}
        </div>

        <button
          type="button"
          class="start-btn"
          disabled={previewResult.deck.length === 0}
          onclick={() => startSession()}
        >
          <Icon name="play" size={15} fill />
          <span>Start Self-Test</span>
        </button>
      </div>
    </section>

  {:else if phase === "active" && currentCard}
    {@const word = currentCard.word}
    {@const ctx = primaryCtx}
    {@const showSentenceFront = cardStyle === "sentence" && !!ctx}
    {@const frontParts = ctx ? highlightSentence(ctx.sentence, ctx.matchedSurface, word.expression) : null}

    <section class="stage-wrap">
      <div class="stage-hud">
        <button type="button" class="hud-back" onclick={exitToSetup}>
          <Icon name="arrow-left" size={14} /> Exit
        </button>
        <div class="hud-progress-track">
          <div
            class="hud-progress-fill"
            style:width={`${totalPlanned > 0 ? Math.min(100, Math.round((completedCount / totalPlanned) * 100)) : 0}%`}
          ></div>
        </div>
        <div class="hud-counts">
          <span><strong>{completedCount}</strong> / {totalPlanned}</span>
          {#if againWaitingCount > 0}
            <span class="again-chip" title="Re-queued for 10m or end of session">
              ↻ {againWaitingCount} again
            </span>
          {/if}
        </div>
      </div>

      <article class="study-card">
        <div class="card-meta-bar">
          <span class="meta-pill">{word.lookupCount}× looked up</span>
          <span class="meta-pill mode">{cardStyle === "sentence" ? "Sentence Card" : "Vocab Card"}</span>
          {#if word.ankiNoteId !== null}
            <span class="meta-pill anki">Anki ✓</span>
          {/if}
          {#if currentCard.againCount > 0}
            <span class="meta-pill retry">Retry #{currentCard.againCount}</span>
          {/if}

          <div class="card-meta-right">
            <button
              type="button"
              class="card-audio-btn"
              title="Pronounce (A)"
              onclick={() =>
                speakJapanese(
                  showSentenceFront && !revealed && ctx ? ctx.sentence : word.expression,
                  undefined,
                  showSentenceFront && !revealed ? null : word.reading,
                )}
            >
              🔊 {showSentenceFront && !revealed ? "Sentence" : "Audio"}
            </button>
          </div>
        </div>

        <div class="card-front">
          {#if showSentenceFront && ctx}
            <div class="front-sentence" lang="ja">
              {#if frontParts}
                <span>{frontParts.before}</span><mark>{frontParts.match}</mark><span>{frontParts.after}</span>
              {:else}
                <span>{ctx.sentence}</span>
              {/if}
            </div>
            {#if ctx.animeTitle}
              <div class="front-source">
                {ctx.animeTitle}{ctx.epKey ? ` · Ep ${ctx.epKey}` : ""}
              </div>
            {/if}
          {:else}
            <div class="front-word" lang="ja">{word.expression}</div>
            {#if !revealed && ctx && !hintShown}
              <button type="button" class="hint-btn" onclick={() => (hintShown = true)}>
                <Icon name="eye" size={13} /> Show Anime Sentence Hint <kbd>H</kbd>
              </button>
            {:else if !revealed && ctx && hintShown}
              <div class="front-hint-box" lang="ja">
                {#if frontParts}
                  <span>{frontParts.before}</span><mark>{frontParts.match}</mark><span>{frontParts.after}</span>
                {:else}
                  <span>{ctx.sentence}</span>
                {/if}
              </div>
            {/if}
          {/if}
        </div>

        {#if !revealed}
          {#if answerMode === "type"}
            <div class="type-row">
              <div class="type-input-wrap" class:shake={typedShake}>
                <input
                  bind:this={inputEl}
                  bind:value={typedInput}
                  type="text"
                  placeholder="Type reading in romaji or kana… (Enter to check, Space to reveal)"
                  autocomplete="off"
                  spellcheck="false"
                  class="type-input"
                />
                {#if previewKana}
                  <span class="type-preview" lang="ja">{previewKana}</span>
                {/if}
              </div>
              <div class="type-actions">
                <button type="button" class="reveal-btn secondary" onclick={revealCard}>
                  Reveal <kbd>Space</kbd>
                </button>
                <button type="button" class="reveal-btn" onclick={checkTypedReading}>
                  Check <kbd>Enter</kbd>
                </button>
              </div>
            </div>
          {:else}
            <div class="reveal-row">
              <button type="button" class="reveal-btn wide" onclick={revealCard}>
                Show Answer <kbd>Space</kbd>
              </button>
            </div>
          {/if}
        {:else}
          <div class="card-back">
            {#if typedCorrect}
              <div class="correct-banner">✓ Reading matched!</div>
            {/if}

            <div class="back-head">
              <div class="back-ruby" lang="ja">
                {#if word.furigana.length > 0}
                  {#each word.furigana as seg}
                    {#if seg.reading}
                      <ruby>{seg.text}<rt>{seg.reading}</rt></ruby>
                    {:else}
                      <span>{seg.text}</span>
                    {/if}
                  {/each}
                {:else}
                  <span>{word.expression}</span>
                  {#if word.reading && word.reading !== word.expression}
                    <span class="back-read">【{word.reading}】</span>
                  {/if}
                {/if}
              </div>

              {#if word.pitches.length > 0}
                <div class="back-pitches">
                  {#each word.pitches.slice(0, 2) as pitch}
                    {@const moras = splitMoras(pitch.reading || word.reading || word.expression)}
                    <span class="pitch-box">
                      {#each moras as mora, mIdx}
                        {@const high = isMoraHigh(mIdx, pitch.downstep)}
                        {@const nextHigh = mIdx + 1 < moras.length ? isMoraHigh(mIdx + 1, pitch.downstep) : false}
                        <span
                          class="mora"
                          class:high
                          class:low={!high}
                          class:drop={high && !nextHigh && pitch.downstep === mIdx + 1}
                        >{mora}</span>
                      {/each}
                      <sup>[{pitch.downstep}]</sup>
                    </span>
                  {/each}
                </div>
              {/if}
            </div>

            <ol class="back-glosses">
              {#each word.glossaries.slice(0, 5) as g}
                <li>{g}</li>
              {/each}
            </ol>

            {#if ctx}
              <div class="back-context">
                <div class="bc-sent" lang="ja">
                  {#if frontParts}
                    <span>{frontParts.before}</span><mark>{frontParts.match}</mark><span>{frontParts.after}</span>
                  {:else}
                    <span>{ctx.sentence}</span>
                  {/if}
                </div>
                <div class="bc-foot">
                  <span class="muted">
                    {ctx.animeTitle || "Anime Episode"}
                    {#if ctx.epKey}· Ep {ctx.epKey}{/if}
                    {#if ctx.positionSec !== null}· {clock(ctx.positionSec)}{/if}
                  </span>
                  <div class="bc-btns">
                    <button type="button" class="mini-btn" onclick={() => speakJapanese(ctx.sentence)}>
                      🔊 Sentence
                    </button>
                    {#if ctx.videoPath && ctx.anilistId && ctx.epKey}
                      <button
                        type="button"
                        class="mini-btn jump"
                        disabled={jumpingScene}
                        onclick={() => jumpToScene(ctx)}
                      >
                        <Icon name="play" size={11} fill />
                        <span>{jumpingScene ? "Opening…" : "Jump to Scene"}</span>
                      </button>
                    {/if}
                  </div>
                </div>
              </div>
            {/if}

            <div class="srs-bar">
              <button
                type="button"
                class="srs-btn again"
                disabled={ratingBusy}
                onclick={() => submitRating("again")}
              >
                <span class="srs-key">1</span>
                <strong>Again</strong>
                <small>10m / end of session</small>
              </button>

              <button
                type="button"
                class="srs-btn good"
                disabled={ratingBusy}
                onclick={() => submitRating("good")}
              >
                <span class="srs-key">2</span>
                <strong>Good</strong>
                <small>Next in {nextGoodIntervalLabel(word.srsReps, word.srsIntervalDays)}</small>
              </button>

              <button
                type="button"
                class="srs-btn known"
                disabled={ratingBusy}
                onclick={() => submitRating("known")}
              >
                <span class="srs-key">3</span>
                <strong>Known ✓</strong>
                <small>Graduate word</small>
              </button>
            </div>
          </div>
        {/if}
      </article>
    </section>

  {:else if phase === "summary"}
    {@const accuracy = totalPlanned > 0 ? Math.round((firstTryGood / totalPlanned) * 100) : 100}
    <section class="summary-card">
      <div class="sum-icon"><Icon name="trophy" size={30} /></div>
      <h2>Session Complete! <span class="ja-cap" lang="ja">お疲れさま</span></h2>
      <div class="sum-stats">
        <div class="sum-stat">
          <strong>{totalPlanned}</strong>
          <span>Cards Reviewed</span>
        </div>
        <div class="sum-stat">
          <strong>{accuracy}%</strong>
          <span>First-Try Recall</span>
        </div>
        <div class="sum-stat">
          <strong>{graduatedCount}</strong>
          <span>Marked Known ✓</span>
        </div>
      </div>

      {#if missedWords.length > 0}
        <div class="missed-box">
          <h3>Words to reinforce ({missedWords.length})</h3>
          <div class="missed-list">
            {#each missedWords as mw (mw.id)}
              <div class="missed-row">
                <div class="mw-left">
                  <strong lang="ja">{mw.expression}</strong>
                  {#if mw.reading && mw.reading !== mw.expression}
                    <span class="muted" lang="ja">({mw.reading})</span>
                  {/if}
                  <span class="mw-def">{mw.glossaries[0] ?? ""}</span>
                </div>
                <div class="mw-actions">
                  <button
                    type="button"
                    class="mini-btn"
                    onclick={() => speakJapanese(mw.expression, undefined, mw.reading)}
                  >
                    🔊
                  </button>
                  {#if ankiEnabled && onMineWord}
                    <button
                      type="button"
                      class="mini-btn jump"
                      disabled={miningWordId === mw.id}
                      onclick={() => onMineWord(mw)}
                    >
                      {miningWordId === mw.id ? "…" : mw.ankiNoteId ? "Anki ✓" : "+ Anki"}
                    </button>
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <div class="sum-actions">
        <button type="button" class="reveal-btn secondary" onclick={exitToSetup}>
          Back to Setup
        </button>
        {#if missedWords.length > 0}
          <button type="button" class="reveal-btn" onclick={() => startSession(missedWords)}>
            Drill Missed ({missedWords.length})
          </button>
        {:else if previewResult.deck.length > 0}
          <button type="button" class="reveal-btn" onclick={() => startSession()}>
            Start Next Session
          </button>
        {/if}
      </div>
    </section>
  {/if}
</div>

<style>
  .st-wrap {
    max-width: 920px;
    width: 100%;
    margin: 0 auto;
  }
  .setup-card,
  .study-card,
  .summary-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 16px;
    box-shadow: var(--shadow-sm);
    padding: 24px 26px;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  .setup-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }
  .setup-top h2,
  .summary-card h2 {
    margin: 0;
    font-size: 21px;
    font-weight: 800;
  }
  .ja-cap {
    margin-left: 8px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-2);
  }
  .muted { color: var(--text-2); font-size: 13px; margin: 4px 0 0; }
  .anki-skip-toggle {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px;
    border-radius: 99px;
    background: var(--bg);
    border: 1px solid var(--border-strong);
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text);
    cursor: pointer;
    user-select: none;
  }
  .anki-skip-toggle input { accent-color: var(--neon-violet); width: 15px; height: 15px; }

  .cfg-group { display: flex; flex-direction: column; gap: 9px; }
  .cfg-label-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .cfg-label {
    font-size: 11.5px;
    font-weight: 800;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-2);
  }
  .cfg-hint { font-size: 11.5px; color: var(--text-2); opacity: 0.85; }
  .cfg-two-col {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
  }
  @media (max-width: 720px) {
    .cfg-two-col { grid-template-columns: 1fr; }
  }

  .style-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
  @media (max-width: 720px) {
    .style-grid { grid-template-columns: 1fr; }
  }
  .style-card-wrap { position: relative; }
  .style-card {
    width: 100%;
    text-align: left;
    padding: 15px 46px 15px 16px;
    border-radius: 12px;
    border: 1px solid var(--border-strong);
    background: var(--bg);
    color: var(--text);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 5px;
    transition: all 130ms ease;
  }
  .style-card:hover { background: var(--surface-2); }
  .style-card.active {
    border-color: var(--neon-violet);
    background: rgba(167, 139, 250, 0.12);
    box-shadow: 0 0 0 1px var(--neon-violet);
  }
  .sc-head { display: flex; align-items: center; gap: 8px; }
  .sc-head strong { font-size: 14.5px; }
  .rec-badge {
    font-size: 10px;
    font-weight: 800;
    padding: 2px 7px;
    border-radius: 99px;
    background: rgba(52, 211, 153, 0.16);
    color: #6ee7b7;
  }
  .sc-desc { font-size: 12px; color: var(--text-2); line-height: 1.45; }
  .help-tip-btn {
    position: absolute;
    top: 50%;
    right: 12px;
    transform: translateY(-50%);
    width: 28px;
    height: 28px;
    padding: 0;
    line-height: 0;
    border-radius: 50%;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-2);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: color 130ms ease, background 130ms ease, border-color 130ms ease;
  }
  .help-tip-btn:hover,
  .help-tip-btn.open {
    color: #e9d5ff;
    background: rgba(167, 139, 250, 0.16);
    border-color: rgba(167, 139, 250, 0.45);
  }
  .tip-popover {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    right: 0;
    z-index: 20;
    padding: 12px 14px;
    border-radius: 10px;
    background: #131729;
    border: 1px solid rgba(167, 139, 250, 0.45);
    box-shadow: var(--shadow-lg);
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text);
  }
  .tip-popover p { margin: 0; }

  .pill-row { display: flex; gap: 8px; flex-wrap: wrap; }
  .opt-pill {
    padding: 7px 13px;
    border-radius: 9px;
    border: 1px solid var(--border-strong);
    background: var(--bg);
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    transition: all 120ms ease;
  }
  .opt-pill:hover { color: var(--text); background: var(--surface-2); }
  .opt-pill.active {
    background: rgba(167, 139, 250, 0.18);
    border-color: var(--neon-violet);
    color: #e9d5ff;
  }
  .show-select {
    max-width: 420px;
    padding: 8px 12px;
    border-radius: 9px;
    background: var(--bg);
    border: 1px solid var(--border-strong);
    color: var(--text);
    font: inherit;
    font-size: 13px;
  }

  .setup-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  .deck-status { font-size: 13.5px; }
  .start-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 10px 22px;
    border-radius: var(--r-pill);
    border: 1px solid transparent;
    background: var(--cta);
    background-origin: border-box;
    background-clip: border-box;
    color: var(--on-cta);
    font-size: 14px;
    font-weight: 800;
    cursor: pointer;
    transition: all 140ms ease;
  }
  .start-btn:hover:not(:disabled) {
    background: var(--cta-hover);
    background-origin: border-box;
    background-clip: border-box;
    box-shadow: var(--neon-glow);
  }
  .start-btn:disabled { opacity: 0.45; cursor: not-allowed; }

  .stage-wrap { display: flex; flex-direction: column; gap: 14px; }
  .stage-hud {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .hud-back {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-radius: 99px;
    border: 1px solid var(--border-strong);
    background: var(--surface);
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
  }
  .hud-back:hover { color: var(--text); }
  .hud-progress-track {
    flex: 1;
    height: 7px;
    border-radius: 99px;
    background: var(--surface);
    overflow: hidden;
  }
  .hud-progress-fill {
    height: 100%;
    border-radius: 99px;
    background: linear-gradient(90deg, var(--neon-violet), var(--neon-pink));
    transition: width 220ms ease;
  }
  .hud-counts {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .hud-counts strong { color: var(--text); }
  .again-chip {
    padding: 2px 8px;
    border-radius: 99px;
    background: rgba(251, 191, 36, 0.16);
    color: #fde68a;
    font-size: 11.5px;
    font-weight: 700;
  }

  .card-meta-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .meta-pill {
    font-size: 11.5px;
    font-weight: 700;
    padding: 3px 9px;
    border-radius: 99px;
    background: var(--surface-2);
    color: var(--text-2);
  }
  .meta-pill.anki { background: rgba(59, 130, 246, 0.18); color: #93c5fd; }
  .meta-pill.retry { background: rgba(251, 191, 36, 0.16); color: #fde68a; }
  .card-meta-right { margin-left: auto; }
  .card-audio-btn {
    padding: 5px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: var(--bg);
    color: var(--text);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .card-audio-btn:hover { background: var(--surface-2); }

  .card-front {
    min-height: 160px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    gap: 14px;
    padding: 20px 10px;
  }
  .front-word {
    font-size: clamp(42px, 6vw, 60px);
    font-weight: 800;
    line-height: 1.2;
    color: var(--text);
  }
  .front-sentence {
    font-size: clamp(22px, 3vw, 30px);
    font-weight: 700;
    line-height: 1.65;
    max-width: 720px;
    color: var(--text);
  }
  .front-sentence mark,
  .front-hint-box mark,
  .bc-sent mark {
    background: rgba(167, 139, 250, 0.25);
    color: #e9d5ff;
    padding: 1px 5px;
    border-radius: 6px;
  }
  .front-source { font-size: 12.5px; color: var(--text-2); }
  .hint-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 13px;
    border-radius: 99px;
    border: 1px dashed var(--border-strong);
    background: transparent;
    color: var(--text-2);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .hint-btn:hover { color: var(--text); border-color: var(--neon-violet); }
  .front-hint-box {
    padding: 10px 16px;
    border-radius: 10px;
    background: var(--bg);
    border: 1px solid var(--border);
    font-size: 17px;
    font-weight: 600;
    line-height: 1.55;
  }

  .type-row { display: flex; flex-direction: column; gap: 12px; align-items: center; }
  .type-input-wrap {
    width: min(520px, 100%);
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 12px;
    border-radius: 12px;
    background: var(--bg);
    border: 1.5px solid var(--border-strong);
  }
  .type-input-wrap:focus-within {
    border-color: var(--neon-violet);
    box-shadow: 0 0 0 3px rgba(167, 139, 250, 0.16);
  }
  .type-input-wrap.shake {
    border-color: #f87171;
    animation: k-shake 320ms ease;
  }
  @keyframes k-shake {
    0%, 100% { transform: translateX(0); }
    25% { transform: translateX(-7px); }
    50% { transform: translateX(7px); }
    75% { transform: translateX(-4px); }
  }
  .type-input {
    flex: 1;
    min-width: 0;
    height: 40px;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text);
    font-size: 16px;
    font-family: inherit;
  }
  .type-preview {
    padding: 3px 9px;
    border-radius: 99px;
    background: rgba(45, 212, 191, 0.16);
    color: #5eead4;
    font-size: 13px;
    font-weight: 700;
  }
  .type-actions,
  .reveal-row {
    display: flex;
    justify-content: center;
    gap: 10px;
  }
  .reveal-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 11px 22px;
    border-radius: var(--r-pill);
    border: 1px solid transparent;
    background: var(--cta);
    background-origin: border-box;
    background-clip: border-box;
    color: var(--on-cta);
    font-size: 14px;
    font-weight: 800;
    cursor: pointer;
  }
  .reveal-btn.wide { min-width: 240px; }
  .reveal-btn.secondary {
    background: var(--surface-2);
    border-color: var(--border-strong);
    color: var(--text);
  }
  kbd {
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 5px;
    background: rgba(0, 0, 0, 0.25);
  }

  .card-back {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
  .correct-banner {
    align-self: center;
    padding: 4px 12px;
    border-radius: 99px;
    background: rgba(52, 211, 153, 0.16);
    color: #6ee7b7;
    font-size: 12.5px;
    font-weight: 800;
  }
  .back-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .back-ruby { font-size: 28px; font-weight: 800; }
  .back-ruby rt { font-size: 12px; color: var(--neon-pink); font-weight: 600; }
  .back-read { font-size: 16px; color: var(--text-2); margin-left: 6px; font-weight: 600; }
  .back-pitches { display: flex; gap: 6px; flex-wrap: wrap; }
  .pitch-box {
    display: inline-flex;
    align-items: center;
    padding: 3px 9px;
    border-radius: 7px;
    background: var(--bg);
    border: 1px solid var(--border);
    font-size: 13px;
    font-weight: 700;
  }
  .pitch-box .mora.high { border-top: 2px solid var(--neon-pink); }
  .pitch-box .mora.low { border-bottom: 2px solid rgba(255, 255, 255, 0.25); }
  .pitch-box .mora.drop { border-right: 2px solid var(--neon-pink); }
  .pitch-box sup { font-size: 10px; color: var(--neon-pink); margin-left: 3px; }
  .back-glosses {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 15px;
    line-height: 1.5;
  }
  .back-context {
    padding: 13px 15px;
    border-radius: 12px;
    background: var(--bg);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .bc-sent { font-size: 16px; font-weight: 700; line-height: 1.55; }
  .bc-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .bc-btns { display: flex; gap: 6px; }
  .mini-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 7px;
    border: 1px solid var(--border-strong);
    background: var(--surface);
    color: var(--text);
    font-size: 11.5px;
    font-weight: 700;
    cursor: pointer;
  }
  .mini-btn.jump {
    background: rgba(167, 139, 250, 0.18);
    border-color: rgba(167, 139, 250, 0.45);
    color: #e9d5ff;
  }

  .srs-bar {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
    padding-top: 6px;
  }
  .srs-btn {
    position: relative;
    padding: 13px 12px;
    border-radius: 12px;
    border: 1px solid var(--border-strong);
    background: var(--bg);
    color: var(--text);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    transition: all 130ms ease;
  }
  .srs-btn strong { font-size: 15px; }
  .srs-btn small { font-size: 11.5px; color: var(--text-2); }
  .srs-key {
    position: absolute;
    top: 7px;
    left: 9px;
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-2);
    opacity: 0.7;
  }
  .srs-btn.again:hover {
    background: rgba(248, 113, 113, 0.16);
    border-color: #f87171;
  }
  .srs-btn.good:hover {
    background: rgba(167, 139, 250, 0.18);
    border-color: var(--neon-violet);
  }
  .srs-btn.known:hover {
    background: rgba(52, 211, 153, 0.18);
    border-color: #34d399;
  }

  .summary-card { align-items: center; text-align: center; }
  .sum-icon {
    width: 58px;
    height: 58px;
    border-radius: 16px;
    background: rgba(167, 139, 250, 0.16);
    color: #e9d5ff;
    display: grid;
    place-items: center;
  }
  .sum-stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(120px, 1fr));
    gap: 12px;
    width: min(520px, 100%);
  }
  .sum-stat {
    padding: 14px;
    border-radius: 12px;
    background: var(--bg);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .sum-stat strong { font-size: 26px; font-weight: 800; color: var(--text); }
  .sum-stat span { font-size: 11.5px; color: var(--text-2); }
  .missed-box {
    width: 100%;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .missed-box h3 { margin: 0; font-size: 13px; color: var(--text-2); text-transform: uppercase; letter-spacing: 0.06em; }
  .missed-list { display: flex; flex-direction: column; gap: 6px; }
  .missed-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 12px;
    border-radius: 10px;
    background: var(--bg);
    border: 1px solid var(--border);
  }
  .mw-left { display: flex; align-items: baseline; gap: 8px; min-width: 0; flex: 1; flex-wrap: wrap; }
  .mw-def { font-size: 12.5px; color: var(--text-2); }
  .mw-actions { display: flex; gap: 6px; flex-shrink: 0; }
  .sum-actions { display: flex; gap: 10px; flex-wrap: wrap; justify-content: center; }
</style>
