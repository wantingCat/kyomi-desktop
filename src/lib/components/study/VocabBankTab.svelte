<script lang="ts">
  import { goto } from "$app/navigation";
  import {
    api,
    img,
    type ImmersionContextItem,
    type ImmersionOverview,
    type ImmersionWordItem,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { clock, relativeTime } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA, isMoraHigh, speakJapanese, splitMoras } from "$lib/ja";

  let {
    overview,
    onRefresh,
    onTestWords,
    ankiEnabled = false,
    onMineWord,
    onOpenRecentMined,
    miningWordId = null,
  }: {
    overview: ImmersionOverview;
    onRefresh: () => Promise<void>;
    onTestWords: (words: ImmersionWordItem[]) => void;
    ankiEnabled?: boolean;
    onMineWord?: (word: ImmersionWordItem) => void;
    onOpenRecentMined?: () => void;
    miningWordId?: number | null;
  } = $props();

  let statusFilter = $state<"all" | "learning" | "known" | "anki" | "ignored">("all");
  let sortBy = $state<"count" | "due" | "recent" | "oldest">("count");
  let searchQuery = $state("");
  let debouncedSearchQuery = $state("");
  let selectedWordId = $state<number | null>(null);
  let jumpingCtxId = $state<number | null>(null);

  const VOCAB_PAGE_SIZE = 80;
  let vocabLimit = $state(VOCAB_PAGE_SIZE);

  $effect(() => {
    const q = searchQuery;
    if (!q) {
      debouncedSearchQuery = "";
      return;
    }
    const timer = setTimeout(() => {
      debouncedSearchQuery = q;
    }, 120);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    void statusFilter;
    void sortBy;
    void debouncedSearchQuery;
    vocabLimit = VOCAB_PAGE_SIZE;
  });

  $effect(() => {
    if (selectedWordId === null && overview.words.length > 0) {
      const firstActive = overview.words.find((w) => w.status !== "ignored") ?? overview.words[0];
      selectedWordId = firstActive?.id ?? null;
    }
  });

  let filteredWords = $derived.by(() => {
    const q = debouncedSearchQuery.trim().toLowerCase();
    let list = overview.words.filter((w) => {
      if (statusFilter === "all") return w.status !== "ignored";
      if (statusFilter === "anki") return w.ankiNoteId !== null;
      return w.status === statusFilter;
    });

    if (q) {
      list = list.filter((w) => {
        if (w.expression.toLowerCase().includes(q)) return true;
        if (w.reading.toLowerCase().includes(q)) return true;
        if (w.matchedForms.some((f) => f.toLowerCase().includes(q))) return true;
        if (w.glossaries.some((g) => g.toLowerCase().includes(q))) return true;
        if (w.contexts.some((c) => c.sentence.toLowerCase().includes(q))) return true;
        return false;
      });
    }

    const nowSec = Math.floor(Date.now() / 1000);
    const sorted = [...list];
    if (sortBy === "count") {
      sorted.sort((a, b) => b.lookupCount - a.lookupCount || b.lastSeenAt - a.lastSeenAt);
    } else if (sortBy === "due") {
      sorted.sort((a, b) => {
        const aDue = a.status === "learning" && (a.nextReviewAt === null || a.nextReviewAt <= nowSec) ? 0 : 1;
        const bDue = b.status === "learning" && (b.nextReviewAt === null || b.nextReviewAt <= nowSec) ? 0 : 1;
        if (aDue !== bDue) return aDue - bDue;
        return (a.nextReviewAt ?? 0) - (b.nextReviewAt ?? 0) || b.lookupCount - a.lookupCount;
      });
    } else if (sortBy === "recent") {
      sorted.sort((a, b) => b.lastSeenAt - a.lastSeenAt || b.lookupCount - a.lookupCount);
    } else {
      sorted.sort((a, b) => a.firstSeenAt - b.firstSeenAt);
    }
    return sorted;
  });

  let selectedWord = $derived.by(() => {
    if (selectedWordId === null) return filteredWords[0] ?? null;
    return overview.words.find((w) => w.id === selectedWordId) ?? filteredWords[0] ?? null;
  });

  let visibleWords = $derived(
    filteredWords.length > vocabLimit ? filteredWords.slice(0, vocabLimit) : filteredWords,
  );

  function formatSrsBadge(word: ImmersionWordItem): { label: string; due: boolean } | null {
    if (word.status !== "learning") return null;
    const nowSec = Math.floor(Date.now() / 1000);
    if (word.nextReviewAt === null) return { label: "New", due: true };
    if (word.nextReviewAt <= nowSec) return { label: "Due", due: true };
    const diffDays = Math.max(1, Math.round((word.nextReviewAt - nowSec) / 86400));
    return { label: `${diffDays}d`, due: false };
  }

  async function updateWordStatus(
    word: ImmersionWordItem,
    nextStatus: "learning" | "known" | "ignored",
    e?: MouseEvent,
  ) {
    e?.stopPropagation();
    if (word.status === nextStatus) return;
    try {
      await api.setWordStatus({
        expression: word.expression,
        reading: word.reading,
        status: nextStatus,
      });
      await onRefresh();
    } catch (err) {
      app.toast(`Couldn't update word status: ${err}`, "error");
    }
  }

  async function removeWord(word: ImmersionWordItem, e?: MouseEvent) {
    e?.stopPropagation();
    try {
      await api.deleteImmersionWord(word.id);
      if (selectedWordId === word.id) {
        selectedWordId = filteredWords.find((w) => w.id !== word.id)?.id ?? null;
      }
      await onRefresh();
    } catch (err) {
      app.toast(`Couldn't remove word: ${err}`, "error");
    }
  }

  async function jumpToScene(ctx: ImmersionContextItem) {
    if (!ctx.videoPath || !ctx.anilistId || !ctx.epKey || jumpingCtxId === ctx.id) return;
    jumpingCtxId = ctx.id;
    try {
      const targetSec = Math.max(0, (ctx.subStartSec ?? ctx.positionSec ?? 0) - 1.5);
      await api.playEpisode(ctx.anilistId, ctx.epKey, ctx.videoPath, targetSec);
      app.toast(`Jumping to ${ctx.animeTitle ?? "Episode"} · Ep ${ctx.epKey} (${clock(targetSec)})`, "info", 3500);
    } catch (err) {
      app.toast(`Couldn't open scene: ${err}`, "error");
    } finally {
      jumpingCtxId = null;
    }
  }

  function highlightTargetInSentence(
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
</script>

<section class="vb-section">
  <div class="vocab-toolbar">
    <div class="vt-left">
      <div class="status-tabs">
        <button
          type="button"
          class="st-tab"
          class:active={statusFilter === "all"}
          onclick={() => (statusFilter = "all")}
        >
          All <span class="cnt">{overview.uniqueWordsCount}</span>
        </button>
        <button
          type="button"
          class="st-tab"
          class:active={statusFilter === "learning"}
          onclick={() => (statusFilter = "learning")}
        >
          ● Tracked <span class="cnt">{overview.learningWordsCount}</span>
        </button>
        <button
          type="button"
          class="st-tab"
          class:active={statusFilter === "known"}
          onclick={() => (statusFilter = "known")}
        >
          ✓ Known <span class="cnt">{overview.knownWordsCount}</span>
        </button>
        {#if overview.ankiMinedCount > 0}
          <button
            type="button"
            class="st-tab"
            class:active={statusFilter === "anki"}
            onclick={() => (statusFilter = "anki")}
          >
            ★ Anki <span class="cnt">{overview.ankiMinedCount}</span>
          </button>
        {/if}
        {#if overview.ignoredWordsCount > 0}
          <button
            type="button"
            class="st-tab"
            class:active={statusFilter === "ignored"}
            onclick={() => (statusFilter = "ignored")}
          >
            Ignored <span class="cnt">{overview.ignoredWordsCount}</span>
          </button>
        {/if}
      </div>
    </div>

    <div class="vt-right">
      <div class="search-box">
        <Icon name="search" size={14} />
        <input
          type="text"
          placeholder="Search kanji, kana, or meaning…"
          aria-label="Search words by kanji, reading or meaning"
          bind:value={searchQuery}
        />
        {#if searchQuery}
          <button type="button" class="clear-btn" onclick={() => (searchQuery = "")} aria-label="Clear search">
            <Icon name="x" size={12} />
          </button>
        {/if}
      </div>

      <select class="sort-select" bind:value={sortBy} aria-label="Sort words">
        <option value="count">Most Looked Up (20× → 1×)</option>
        <option value="due">Due for Review First</option>
        <option value="recent">Recently Looked Up</option>
        <option value="oldest">First Encountered</option>
      </select>

      {#if onOpenRecentMined && overview.ankiMinedCount > 0}
        <button type="button" class="vb-btn" onclick={onOpenRecentMined}>
          <Icon name="layers" size={14} />
          <span>Recent Mined</span>
        </button>
      {/if}

      {#if filteredWords.length > 0}
        <button
          type="button"
          class="vb-btn primary"
          onclick={() => onTestWords(filteredWords)}
          title="Launch Self-Test with these words"
        >
          <Icon name="sparkles" size={14} />
          <span>Test These ({filteredWords.length})</span>
        </button>
      {/if}
    </div>
  </div>

  {#if filteredWords.length === 0}
    <div class="vocab-empty-state">
      <div class="ve-icon"><Icon name="languages" size={32} /></div>
      <h3>
        {overview.words.length === 0
          ? "No words looked up yet"
          : "No words match your current filter"}
      </h3>
      <p>
        {#if overview.words.length === 0}
          Hover any Japanese subtitle word inside <strong>Kyomi Player</strong> to look it up. Every lookup is counted, ranked by frequency, and saved here with its exact anime sentence!
        {:else}
          Try clearing your search query or switching status tabs above.
        {/if}
      </p>
    </div>
  {:else}
    <div class="vocab-split-layout">
      <div class="vocab-list">
        {#each visibleWords as word, idx (word.id)}
          {@const isSelected = selectedWord?.id === word.id}
          {@const latestCtx = word.contexts[0] ?? null}
          {@const srs = formatSrsBadge(word)}
          <div
            class="vocab-row"
            class:selected={isSelected}
            class:status-known={word.status === "known"}
            role="button"
            tabindex="0"
            onclick={() => (selectedWordId = word.id)}
            onkeydown={(e) => e.key === "Enter" && (selectedWordId = word.id)}
          >
            <div class="vr-rank-col">
              <span class="vr-rank">#{idx + 1}</span>
              <span
                class="vr-count-badge"
                class:leeches={word.lookupCount >= 5}
                class:warm={word.lookupCount >= 2 && word.lookupCount < 5}
                title={`Looked up ${word.lookupCount} time${word.lookupCount === 1 ? "" : "s"}`}
              >
                {word.lookupCount}×
              </span>
            </div>

            <div class="vr-main-col">
              <div class="vr-head-line">
                <div class="vr-headword">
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
                  {/if}
                </div>

                {#if word.ankiNoteId !== null}
                  <span class="vr-anki-pill" title="Mined to Anki">Anki ✓</span>
                {:else if srs}
                  <span class="vr-srs-pill" class:due={srs.due} title="Built-in Self-Test review schedule">
                    {srs.label}
                  </span>
                {/if}

                {#if word.matchedForms.some((f) => f !== word.expression)}
                  <div class="vr-surface-forms">
                    {#each word.matchedForms.filter((f) => f !== word.expression).slice(0, 2) as form}
                      <span class="surface-chip">seen as {form}</span>
                    {/each}
                  </div>
                {/if}

                {#if word.frequencies.length > 0}
                  <span class="vr-freq-pill">Freq: {word.frequencies[0]}</span>
                {/if}
              </div>

              <div class="vr-meaning">
                {word.glossaries.slice(0, 2).join(" · ") || "No definition recorded"}
              </div>

              {#if latestCtx}
                <div class="vr-context-preview">
                  <span class="ctx-quote">「{latestCtx.sentence.replace(/\n/g, " ")}」</span>
                  {#if latestCtx.animeTitle}
                    <span class="ctx-anime">
                      — {latestCtx.animeTitle}{latestCtx.epKey ? ` · Ep ${latestCtx.epKey}` : ""}
                    </span>
                  {/if}
                </div>
              {/if}
            </div>

            <div class="vr-actions-col">
              <button
                type="button"
                class="vr-icon-btn"
                title="Pronounce"
                onclick={(e) => speakJapanese(word.expression, e, word.reading)}
              >
                🔊
              </button>
              {#if ankiEnabled && onMineWord}
                <button
                  type="button"
                  class="vr-status-btn anki"
                  class:active={word.ankiNoteId !== null}
                  disabled={miningWordId === word.id}
                  title={word.ankiNoteId !== null ? "Already in Anki (click to mine again)" : "Mine to Anki with scene clip"}
                  onclick={(e) => {
                    e.stopPropagation();
                    onMineWord(word);
                  }}
                >
                  {miningWordId === word.id ? "…" : word.ankiNoteId !== null ? "Anki ✓" : "+ Anki"}
                </button>
              {/if}
              <button
                type="button"
                class="vr-status-btn learning"
                class:active={word.status === "learning"}
                title="Mark as Tracked / Learning"
                onclick={(e) => updateWordStatus(word, "learning", e)}
              >
                {word.status === "learning" ? "● Tracked" : "+ Track"}
              </button>
              <button
                type="button"
                class="vr-status-btn known"
                class:active={word.status === "known"}
                title="Mark as Known"
                onclick={(e) => updateWordStatus(word, "known", e)}
              >
                {word.status === "known" ? "✓ Known" : "Known"}
              </button>
            </div>
          </div>
        {/each}
        {#if visibleWords.length < filteredWords.length}
          <div class="vocab-more-row">
            <button
              type="button"
              class="vb-btn"
              onclick={() => (vocabLimit = Math.min(filteredWords.length, vocabLimit + VOCAB_PAGE_SIZE))}
            >
              Show more ({filteredWords.length - visibleWords.length} remaining)
            </button>
          </div>
        {/if}
      </div>

      {#if selectedWord}
        <aside class="vocab-inspector">
          <div class="vi-top">
            <div class="vi-badges">
              <span class="vi-lookup-pill" class:leeches={selectedWord.lookupCount >= 5}>
                Looked up {selectedWord.lookupCount}×
              </span>
              {#if selectedWord.ankiNoteId !== null}
                <span class="vr-anki-pill">Anki ✓</span>
              {/if}
              <span class="vi-seen-meta">
                Last seen {relativeTime(selectedWord.lastSeenAt)}
              </span>
            </div>

            <div class="vi-top-btns">
              <button
                type="button"
                class="vi-audio-btn"
                title="Pronounce word"
                onclick={() => speakJapanese(selectedWord.expression, undefined, selectedWord.reading)}
              >
                🔊 Pronounce
              </button>
              {#if ankiEnabled && onMineWord}
                <button
                  type="button"
                  class="vi-anki-btn"
                  disabled={miningWordId === selectedWord.id}
                  onclick={() => onMineWord(selectedWord)}
                >
                  {miningWordId === selectedWord.id
                    ? "Mining…"
                    : selectedWord.ankiNoteId !== null
                      ? "Anki ✓"
                      : "+ Mine to Anki"}
                </button>
              {/if}
              <button
                type="button"
                class="vi-delete-btn"
                title="Remove word from bank"
                onclick={() => removeWord(selectedWord)}
              >
                <Icon name="trash" size={14} />
              </button>
            </div>
          </div>

          <div class="vi-headword-block">
            <div class="vi-headword">
              {#if selectedWord.furigana.length > 0}
                {#each selectedWord.furigana as seg}
                  {#if seg.reading}
                    <ruby>{seg.text}<rt>{seg.reading}</rt></ruby>
                  {:else}
                    <span>{seg.text}</span>
                  {/if}
                {/each}
              {:else}
                <span>{selectedWord.expression}</span>
              {/if}
            </div>

            {#if selectedWord.reading && selectedWord.reading !== selectedWord.expression}
              <div class="vi-kana-sub">【{selectedWord.reading}】</div>
            {/if}
          </div>

          <div class="vi-status-switcher">
            <button
              type="button"
              class="vis-btn learning"
              class:active={selectedWord.status === "learning"}
              onclick={() => updateWordStatus(selectedWord, "learning")}
            >
              ● Tracked (Learning)
            </button>
            <button
              type="button"
              class="vis-btn known"
              class:active={selectedWord.status === "known"}
              onclick={() => updateWordStatus(selectedWord, "known")}
            >
              ✓ Known
            </button>
            <button
              type="button"
              class="vis-btn ignored"
              class:active={selectedWord.status === "ignored"}
              onclick={() => updateWordStatus(selectedWord, "ignored")}
            >
              ✕ Ignore
            </button>
          </div>

          <div class="vi-meta-tags">
            {#if selectedWord.pitches.length > 0}
              {#each selectedWord.pitches.slice(0, 3) as pitch}
                {@const moras = splitMoras(pitch.reading || selectedWord.reading || selectedWord.expression)}
                <span class="vi-pitch" title="Pitch accent [{pitch.downstep}]">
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
                  <sup class="pitch-num">[{pitch.downstep}]</sup>
                </span>
              {/each}
            {/if}

            {#each selectedWord.frequencies as freq}
              <span class="vi-tag freq">Freq: {freq}</span>
            {/each}

            {#each selectedWord.posTags.split(/\s+/).filter(Boolean) as tag}
              <span class="vi-tag pos">{tag}</span>
            {/each}
          </div>

          {#if selectedWord.matchedForms.length > 0}
            <div class="vi-forms-box">
              <span class="forms-label">Encountered inflections:</span>
              {#each selectedWord.matchedForms as form}
                <span class="form-pill">{form}</span>
              {/each}
            </div>
          {/if}

          <div class="vi-section">
            <h3>Meanings &amp; Definitions</h3>
            <ol class="vi-glossary-list">
              {#each selectedWord.glossaries as gloss}
                <li>{gloss}</li>
              {/each}
            </ol>
          </div>

          <div class="vi-section">
            <h3>
              Anime Context Sentences <Ja text={JA.stats.words} class="ja-sub" />
              <span class="sec-count">{selectedWord.contexts.length}</span>
            </h3>
            {#if selectedWord.contexts.length === 0}
              <p class="vi-muted">No subtitle sentence recorded for this word yet.</p>
            {:else}
              <div class="vi-contexts-list">
                {#each selectedWord.contexts as ctx (ctx.id)}
                  {@const parts = highlightTargetInSentence(
                    ctx.sentence,
                    ctx.matchedSurface,
                    selectedWord.expression,
                  )}
                  {@const cover = img(ctx.coverPath, ctx.coverUrl)}
                  <div class="vi-context-card">
                    <div class="vic-sentence">
                      {#if parts}
                        <span>{parts.before}</span><mark>{parts.match}</mark><span>{parts.after}</span>
                      {:else}
                        <span>{ctx.sentence}</span>
                      {/if}
                    </div>

                    <div class="vic-footer">
                      <div class="vic-source">
                        {#if cover}
                          <img src={cover} alt="" class="vic-thumb" />
                        {/if}
                        <span>
                          {ctx.animeTitle || "Anime Episode"}
                          {#if ctx.epKey}· Ep {ctx.epKey}{/if}
                          {#if ctx.positionSec !== null}· {clock(ctx.positionSec)}{/if}
                        </span>
                      </div>

                      <div class="vic-actions">
                        <button
                          type="button"
                          class="vic-btn"
                          title="Pronounce sentence"
                          onclick={() => speakJapanese(ctx.sentence)}
                        >
                          🔊
                        </button>
                        {#if ctx.videoPath && ctx.anilistId && ctx.epKey}
                          <button
                            type="button"
                            class="vic-btn jump"
                            disabled={jumpingCtxId === ctx.id}
                            title="Play this exact scene in Kyomi Player"
                            onclick={() => jumpToScene(ctx)}
                          >
                            <Icon name="play" size={11} fill />
                            <span>{jumpingCtxId === ctx.id ? "Opening…" : "Jump to Scene"}</span>
                          </button>
                        {:else if ctx.anilistId}
                          <button
                            type="button"
                            class="vic-btn"
                            title="Open Anime Page"
                            onclick={() => goto(`/anime/${ctx.anilistId}`)}
                          >
                            Open Anime →
                          </button>
                        {/if}
                      </div>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        </aside>
      {/if}
    </div>
  {/if}
</section>

<style>
  .vb-section {
    --fg: var(--text);
    --fg-muted: var(--text-2);
    --fg-subtle: var(--text-2);
    --bg-card: var(--surface);
    --bg-hover: var(--surface-2);
    --accent-soft: color-mix(in srgb, var(--accent) 16%, transparent);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .vocab-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
    background: var(--bg-card);
    border-radius: 14px;
    box-shadow: var(--shadow-sm);
    padding: 14px 18px;
  }
  .vt-left { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .status-tabs { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .st-tab {
    background: var(--bg);
    border: 1px solid var(--border);
    color: var(--fg-muted);
    font-size: 12px;
    font-weight: 700;
    padding: 6px 11px;
    border-radius: 8px;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    transition: all 120ms ease;
  }
  .st-tab:hover { color: var(--fg); border-color: var(--border-strong); }
  .st-tab.active {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--accent);
  }
  .st-tab .cnt {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.07);
  }
  .vt-right { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .search-box {
    display: flex;
    align-items: center;
    gap: 8px;
    background: var(--bg);
    border: 1px solid var(--border-strong);
    border-radius: 9px;
    padding: 6px 11px;
    min-width: 240px;
    color: var(--fg-muted);
  }
  .search-box input {
    background: none;
    border: none;
    outline: none;
    color: var(--fg);
    font-size: 12.5px;
    width: 100%;
  }
  .clear-btn { background: none; border: none; color: var(--fg-muted); cursor: pointer; padding: 0 2px; }
  .sort-select {
    background: var(--bg);
    border: 1px solid var(--border-strong);
    color: var(--fg);
    font-size: 12.5px;
    font-weight: 600;
    padding: 7px 11px;
    border-radius: 9px;
    cursor: pointer;
  }
  .vb-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 13px;
    border-radius: var(--r-pill);
    border: 1px solid var(--border-strong);
    background: var(--bg);
    color: var(--fg);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
    transition: all 120ms ease;
  }
  .vb-btn:hover { background: var(--surface-2); }
  .vb-btn.primary {
    background: var(--cta);
    background-origin: border-box;
    background-clip: border-box;
    border-color: transparent;
    color: var(--on-cta);
  }
  .vb-btn.primary:hover {
    background: var(--cta-hover);
    background-origin: border-box;
    background-clip: border-box;
    box-shadow: var(--neon-glow);
  }

  .vocab-empty-state {
    background: var(--bg-card);
    border: 1px dashed var(--border-strong);
    border-radius: 14px;
    padding: 56px 28px;
    text-align: center;
    max-width: 640px;
    margin: 12px auto;
  }
  .ve-icon { color: var(--accent); margin-bottom: 10px; }
  .vocab-empty-state h3 { margin: 0 0 8px; font-size: 18px; font-weight: 800; }
  .vocab-empty-state p { margin: 0; font-size: 13.5px; line-height: 1.6; color: var(--fg-muted); }

  .vocab-split-layout {
    display: grid;
    grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }
  @media (max-width: 1080px) {
    .vocab-split-layout { grid-template-columns: minmax(0, 1fr); }
  }
  .vocab-list { min-width: 0; display: flex; flex-direction: column; gap: 8px; }
  .vocab-more-row { display: flex; justify-content: center; padding-top: 6px; }
  .vocab-row {
    min-width: 0;
    overflow: hidden;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 13px 16px;
    background: var(--bg-card);
    border: 1px solid var(--border);
    border-radius: 12px;
    cursor: pointer;
    transition: all 120ms ease;
  }
  .vocab-row:hover { border-color: var(--border-strong); background: var(--bg-hover); }
  .vocab-row.selected { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }
  .vocab-row.status-known { opacity: 0.86; }
  .vr-rank-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    min-width: 48px;
    flex-shrink: 0;
  }
  .vr-rank { font-size: 11px; font-weight: 700; color: var(--fg-subtle); font-variant-numeric: tabular-nums; }
  .vr-count-badge {
    font-size: 13px;
    font-weight: 800;
    padding: 3px 9px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.07);
    color: var(--fg);
    border: 1px solid var(--border-strong);
    font-variant-numeric: tabular-nums;
  }
  .vr-count-badge.warm {
    background: rgba(244, 114, 182, 0.16);
    border-color: rgba(244, 114, 182, 0.45);
    color: var(--neon-pink);
  }
  .vr-count-badge.leeches {
    background: rgba(139, 92, 246, 0.22);
    border-color: rgba(139, 92, 246, 0.65);
    color: #c4b5fd;
  }
  .vr-main-col { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .vr-head-line { display: flex; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  .vr-headword { font-size: 21px; font-weight: 800; color: var(--fg); line-height: 1.3; }
  .vr-headword ruby { ruby-align: center; }
  .vr-headword rt { font-size: 10.5px; font-weight: 600; color: var(--neon-pink); }
  .vr-anki-pill {
    font-size: 10.5px;
    font-weight: 800;
    padding: 2px 7px;
    border-radius: 99px;
    background: rgba(59, 130, 246, 0.18);
    border: 1px solid rgba(96, 165, 250, 0.45);
    color: #93c5fd;
  }
  .vr-srs-pill {
    font-size: 10.5px;
    font-weight: 700;
    padding: 1px 7px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--fg-muted);
  }
  .vr-srs-pill.due {
    background: rgba(167, 139, 250, 0.18);
    color: #d8b4fe;
  }
  .vr-surface-forms { display: inline-flex; gap: 5px; flex-wrap: wrap; }
  .surface-chip {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 7px;
    border-radius: 6px;
    background: rgba(244, 114, 182, 0.12);
    color: var(--neon-pink);
  }
  .vr-freq-pill {
    font-size: 10.5px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 5px;
    background: rgba(42, 157, 143, 0.18);
    color: #5eead4;
  }
  .vr-meaning {
    font-size: 13px;
    line-height: 1.45;
    color: var(--fg-muted);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .vr-context-preview {
    font-size: 11.5px;
    color: var(--fg-subtle);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ctx-quote { color: var(--fg-muted); }
  .vr-actions-col { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }
  .vr-icon-btn {
    background: var(--bg);
    border: 1px solid var(--border);
    color: var(--fg);
    width: 30px;
    height: 28px;
    border-radius: 7px;
    cursor: pointer;
    font-size: 12px;
  }
  .vr-icon-btn:hover { border-color: var(--border-strong); background: var(--surface-2); }
  .vr-status-btn {
    background: var(--bg);
    border: 1px solid var(--border-strong);
    color: var(--fg-muted);
    font-size: 11px;
    font-weight: 700;
    padding: 5px 9px;
    border-radius: 7px;
    cursor: pointer;
    transition: all 120ms ease;
  }
  .vr-status-btn.learning.active {
    background: rgba(139, 92, 246, 0.2);
    border-color: rgba(139, 92, 246, 0.65);
    color: #c4b5fd;
  }
  .vr-status-btn.known.active {
    background: rgba(42, 157, 143, 0.22);
    border-color: rgba(42, 157, 143, 0.65);
    color: #5eead4;
  }
  .vr-status-btn.anki.active {
    background: rgba(59, 130, 246, 0.22);
    border-color: rgba(96, 165, 250, 0.65);
    color: #93c5fd;
  }

  .vocab-inspector {
    min-width: 0;
    position: sticky;
    top: calc(var(--nav-h) + var(--nav-inset) + 14px);
    background: var(--bg-card);
    border: 1px solid var(--border-strong);
    border-radius: 14px;
    padding: 20px 22px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .vi-top { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; }
  .vi-badges { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .vi-lookup-pill {
    font-size: 12px;
    font-weight: 800;
    padding: 4px 10px;
    border-radius: 99px;
    background: rgba(244, 114, 182, 0.18);
    color: var(--neon-pink);
    border: 1px solid rgba(244, 114, 182, 0.45);
  }
  .vi-lookup-pill.leeches {
    background: rgba(139, 92, 246, 0.24);
    color: #c4b5fd;
    border-color: rgba(139, 92, 246, 0.6);
  }
  .vi-seen-meta { font-size: 11.5px; color: var(--fg-subtle); }
  .vi-top-btns { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .vi-audio-btn,
  .vi-anki-btn {
    background: var(--bg);
    border: 1px solid var(--border-strong);
    color: var(--fg);
    font-size: 12px;
    font-weight: 700;
    padding: 5px 10px;
    border-radius: 8px;
    cursor: pointer;
  }
  .vi-anki-btn {
    background: rgba(59, 130, 246, 0.16);
    border-color: rgba(96, 165, 250, 0.45);
    color: #bfdbfe;
  }
  .vi-anki-btn:hover { background: rgba(59, 130, 246, 0.28); }
  .vi-delete-btn {
    background: var(--bg);
    border: 1px solid var(--border);
    color: var(--fg-muted);
    width: 30px;
    height: 30px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .vi-delete-btn:hover { color: #ef4444; border-color: rgba(239, 68, 68, 0.5); }
  .vi-headword-block { display: flex; align-items: baseline; gap: 12px; flex-wrap: wrap; }
  .vi-headword { font-size: 34px; font-weight: 800; color: var(--fg); line-height: 1.3; }
  .vi-headword rt { font-size: 13px; font-weight: 600; color: var(--neon-pink); }
  .vi-kana-sub { font-size: 16px; font-weight: 600; color: var(--fg-muted); }
  .vi-status-switcher { display: grid; grid-template-columns: 1.2fr 1fr 0.8fr; gap: 8px; }
  .vis-btn {
    background: var(--bg);
    border: 1px solid var(--border-strong);
    color: var(--fg-muted);
    font-size: 12px;
    font-weight: 700;
    padding: 8px 10px;
    border-radius: 9px;
    cursor: pointer;
    transition: all 120ms ease;
  }
  .vis-btn.learning.active {
    background: rgba(139, 92, 246, 0.22);
    border-color: rgba(139, 92, 246, 0.7);
    color: #c4b5fd;
  }
  .vis-btn.known.active {
    background: rgba(42, 157, 143, 0.24);
    border-color: rgba(42, 157, 143, 0.7);
    color: #5eead4;
  }
  .vis-btn.ignored.active {
    background: rgba(255, 255, 255, 0.14);
    border-color: var(--border-strong);
    color: var(--fg);
  }
  .vi-meta-tags { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .vi-tag { font-size: 11px; font-weight: 700; padding: 2px 8px; border-radius: 6px; }
  .vi-tag.freq { background: rgba(42, 157, 143, 0.2); color: #5eead4; }
  .vi-tag.pos { background: rgba(244, 114, 182, 0.16); color: var(--neon-pink); }
  .vi-pitch {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border-radius: 6px;
    background: var(--bg);
    border: 1px solid var(--border);
    font-size: 12.5px;
    font-weight: 700;
  }
  .vi-pitch .mora { position: relative; padding: 0 1px; }
  .vi-pitch .mora.high { border-top: 2px solid var(--neon-pink); }
  .vi-pitch .mora.low { border-bottom: 2px solid rgba(255, 255, 255, 0.25); }
  .vi-pitch .mora.drop { border-right: 2px solid var(--neon-pink); }
  .pitch-num { font-size: 9.5px; color: var(--neon-pink); margin-left: 3px; }
  .vi-forms-box { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; font-size: 12px; color: var(--fg-muted); }
  .form-pill {
    background: var(--bg);
    border: 1px solid var(--border);
    padding: 2px 8px;
    border-radius: 6px;
    font-weight: 700;
    color: var(--fg);
  }
  .vi-section h3 {
    margin: 0 0 8px;
    font-size: 12px;
    font-weight: 800;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-subtle);
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .sec-count {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 99px;
    background: var(--bg);
    color: var(--fg-muted);
  }
  .vi-muted { font-size: 12.5px; color: var(--fg-muted); margin: 0; }
  .vi-glossary-list {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 14px;
    line-height: 1.5;
    color: var(--fg);
  }
  .vi-contexts-list { display: flex; flex-direction: column; gap: 10px; }
  .vi-context-card {
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .vic-sentence { font-size: 15px; font-weight: 700; line-height: 1.5; color: var(--fg); }
  .vic-sentence mark {
    background: rgba(244, 114, 182, 0.25);
    color: var(--neon-pink);
    padding: 0 3px;
    border-radius: 4px;
  }
  .vic-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--fg-muted);
    flex-wrap: wrap;
  }
  .vic-source { display: flex; align-items: center; gap: 7px; min-width: 0; }
  .vic-thumb { width: 18px; height: 24px; border-radius: 3px; object-fit: cover; }
  .vic-actions { display: flex; align-items: center; gap: 6px; }
  .vic-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    background: var(--bg-card);
    border: 1px solid var(--border);
    color: var(--fg);
    font-size: 11px;
    font-weight: 700;
    padding: 4px 9px;
    border-radius: 7px;
    cursor: pointer;
    transition: all 120ms ease;
  }
  .vic-btn:hover { border-color: var(--border-strong); background: var(--surface-2); }
  .vic-btn.jump {
    background: rgba(167, 139, 250, 0.16);
    border-color: rgba(167, 139, 250, 0.45);
    color: #e9d5ff;
  }
  .vic-btn.jump:hover { background: rgba(167, 139, 250, 0.28); }
</style>
