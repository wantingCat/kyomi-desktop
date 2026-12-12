<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api, events, type LookupResult, type QuickDictOpenPayload, type TermHit } from "$lib/api";
  import { speakJapanese } from "$lib/ja";
  import { hasJapanese, romajiToHiragana, shouldConvertRomaji } from "$lib/romaji";
  import Icon from "$lib/components/Icon.svelte";
  import KyomiLogo from "$lib/components/KyomiLogo.svelte";

  let inputEl: HTMLInputElement | undefined = $state();
  let resultsEl: HTMLDivElement | undefined = $state();

  let rawQuery = $state("");
  let charOffset = $state(0);
  let shortcutLabel = $state("Alt+Shift+D");
  let hideOnBlur = $state(true);

  let loading = $state(false);
  let result = $state<LookupResult | null>(null);
  let dictCount = $state<number | null>(null);
  let statusBusyKey = $state<string | null>(null);
  let ankiEnabled = $state(false);
  let ankiBusyKey = $state<string | null>(null);
  let minedKeys = $state<Record<string, boolean>>({});
  let popupNotice = $state<{ text: string; kind: "ok" | "err" } | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;

  let isComposing = false;
  let lastCompositionEndAt = 0;
  let openedAt = 0;
  let lookupSeq = 0;
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;

  const isRomajiMode = $derived(shouldConvertRomaji(rawQuery));
  const convertedQuery = $derived(isRomajiMode ? romajiToHiragana(rawQuery) : rawQuery.trim());
  const chars = $derived(Array.from(convertedQuery));
  const showSentenceStrip = $derived(
    !isRomajiMode && hasJapanese(convertedQuery) && chars.length > 3,
  );

  function focusAndSelect() {
    openedAt = performance.now();
    void tick().then(() => {
      requestAnimationFrame(() => {
        if (!inputEl) return;
        inputEl.focus();
        if (inputEl.value.length > 0) {
          inputEl.select();
        }
      });
    });
  }

  function applyConfig(payload: QuickDictOpenPayload) {
    if (payload.shortcut) shortcutLabel = payload.shortcut;
    hideOnBlur = payload.hideOnBlur;
  }

  function dismiss() {
    void api.hideQuickDict();
  }

  function runLookup(query: string, offset: number) {
    const clean = query.trim();
    const seq = ++lookupSeq;
    if (!clean) {
      loading = false;
      result = null;
      return;
    }
    loading = true;
    api
      .lookupJapaneseAt(clean, offset)
      .then((res) => {
        if (seq !== lookupSeq) return;
        result = res;
        loading = false;
        if (resultsEl) resultsEl.scrollTop = 0;
      })
      .catch(() => {
        if (seq !== lookupSeq) return;
        loading = false;
      });
  }

  $effect(() => {
    const q = convertedQuery;
    const off = charOffset;
    if (debounceTimer) clearTimeout(debounceTimer);
    if (!q) {
      lookupSeq++;
      loading = false;
      result = null;
      return;
    }
    debounceTimer = setTimeout(() => {
      runLookup(q, off);
    }, 65);
    return () => {
      if (debounceTimer) clearTimeout(debounceTimer);
    };
  });

  function onInputChange() {
    charOffset = 0;
  }

  function selectCharOffset(idx: number) {
    charOffset = idx;
    inputEl?.focus();
  }

  function clearQuery() {
    rawQuery = "";
    charOffset = 0;
    result = null;
    inputEl?.focus();
  }

  function onGlobalKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && !isComposing) {
      e.preventDefault();
      dismiss();
    }
  }

  function pitchClass(downstep: number): string {
    if (downstep === 0) return "heiban";
    if (downstep === 1) return "atamadaka";
    return "nakadaka";
  }

  function termKey(t: TermHit): string {
    return `${t.expression}|${t.reading}`;
  }

  function showNotice(text: string, kind: "ok" | "err" = "ok") {
    popupNotice = { text, kind };
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => {
      popupNotice = null;
    }, 3200);
  }

  async function mineQuickTerm(term: TermHit) {
    const key = termKey(term);
    if (ankiBusyKey === key) return;
    ankiBusyKey = key;
    try {
      const sentence =
        hasJapanese(rawQuery) && rawQuery.trim().length > term.expression.length
          ? rawQuery.trim()
          : null;
      const res = await api.ankiMineWord({
        expression: term.expression,
        reading: term.reading,
        matchedSurface: term.matchedText || term.expression,
        furigana: term.furigana,
        glossaries: term.glossaries,
        pitches: term.pitches,
        frequencies: term.frequencies,
        sentence,
        showTitle: "Quick Dictionary",
      });
      minedKeys = { ...minedKeys, [key]: true };
      showNotice(
        res.duplicate
          ? `"${term.expression}" is already in Anki`
          : `Added "${term.expression}" to ${res.deckName}!`,
        "ok",
      );
    } catch (e) {
      showNotice(String(e), "err");
    } finally {
      ankiBusyKey = null;
    }
  }

  async function setStatus(term: TermHit, status: "learning" | "known" | "ignored") {
    const key = termKey(term);
    if (statusBusyKey === key) return;
    statusBusyKey = key;
    try {
      const updated = await api.setWordStatus({
        expression: term.expression,
        reading: term.reading,
        status,
        matchedText: term.matchedText || term.expression,
        furigana: term.furigana,
        glossaries: term.glossaries,
        pitches: term.pitches,
        frequencies: term.frequencies,
        posTags: term.definitionTags.join(", "),
        sentence: hasJapanese(rawQuery) && rawQuery.trim().length > term.expression.length ? rawQuery.trim() : null,
      });
      if (result) {
        result = {
          ...result,
          terms: result.terms.map((item) =>
            item.expression === term.expression && item.reading === term.reading
              ? { ...item, wordStatus: updated.status, lookupCount: updated.lookupCount }
              : item,
          ),
        };
      }
    } finally {
      statusBusyKey = null;
    }
  }

  onMount(() => {
    let disposed = false;
    let unsubOpen: (() => void) | undefined;
    let unsubPrefs: (() => void) | undefined;
    let unsubBlur: (() => void) | undefined;

    focusAndSelect();

    api
      .getPrefs()
      .then((prefs) => {
        if (disposed) return;
        if (prefs.quick_dict_shortcut?.trim()) shortcutLabel = prefs.quick_dict_shortcut.trim();
        hideOnBlur = prefs.quick_dict_hide_on_blur !== "0";
        ankiEnabled = prefs.anki_enabled === "1";
      })
      .catch(() => {});

    api
      .listDictionaries()
      .then((list) => {
        if (!disposed) dictCount = list.length;
      })
      .catch(() => {});

    void (async () => {
      unsubOpen = await events.onQuickDictOpen((payload) => {
        applyConfig(payload);
        focusAndSelect();
        api
          .listDictionaries()
          .then((list) => {
            if (!disposed) dictCount = list.length;
          })
          .catch(() => {});
        api
          .getPrefs()
          .then((prefs) => {
            if (!disposed) ankiEnabled = prefs.anki_enabled === "1";
          })
          .catch(() => {});
      });
      unsubPrefs = await events.onQuickDictPrefs((payload) => {
        applyConfig(payload);
      });
      unsubBlur = await events.onQuickDictBlur(() => {
        if (!hideOnBlur) return;
        if (isComposing) return;
        if (performance.now() - lastCompositionEndAt < 180) return;
        if (performance.now() - openedAt < 260) return;
        dismiss();
      });
    })();

    return () => {
      disposed = true;
      unsubOpen?.();
      unsubPrefs?.();
      unsubBlur?.();
    };
  });
</script>

<svelte:window onkeydown={onGlobalKeydown} />

<div class="popup-shell">
  <header class="popup-head" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <span class="brand-jp" data-tauri-drag-region>辞書</span>
      <span class="brand-title" data-tauri-drag-region>Quick Dictionary</span>
    </div>
    <div class="head-right">
      {#if shortcutLabel}
        <kbd class="shortcut-badge" title="Global shortcut">{shortcutLabel}</kbd>
      {/if}
      <button
        type="button"
        class="close-btn"
        onclick={dismiss}
        aria-label="Close quick dictionary"
        title="Close (Esc)"
      >
        <Icon name="x" size={14} />
      </button>
    </div>
  </header>

  <div class="search-wrap">
    <div class="search-box">
      <Icon name="search" size={15} class="search-ic" />
      <input
        bind:this={inputEl}
        bind:value={rawQuery}
        oninput={onInputChange}
        oncompositionstart={() => (isComposing = true)}
        oncompositionend={() => {
          isComposing = false;
          lastCompositionEndAt = performance.now();
          onInputChange();
        }}
        type="text"
        class="search-input"
        placeholder="Type Japanese or romaji…"
        autocomplete="off"
        autocorrect="off"
        spellcheck="false"
        aria-label="Search Japanese word"
        id="quick-dict-input"
      />
      {#if isRomajiMode && convertedQuery}
        <span class="kana-pill" title="Romaji auto-converted to hiragana">{convertedQuery}</span>
      {/if}
      {#if rawQuery}
        <button type="button" class="clear-btn" onclick={clearQuery} aria-label="Clear search">
          <Icon name="x" size={13} />
        </button>
      {/if}
    </div>

    {#if showSentenceStrip}
      <div class="sentence-strip" role="group" aria-label="Click any character to search from that position">
        {#each chars as ch, idx}
          {@const inMatch =
            result && result.matchLen > 0 && idx >= charOffset && idx < charOffset + result.matchLen}
          <button
            type="button"
            class="char-chip"
            class:active={idx === charOffset}
            class:matched={!!inMatch}
            onclick={() => selectCharOffset(idx)}
          >
            {ch}
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <div class="results-pane" bind:this={resultsEl}>
    {#if !convertedQuery}
      <div class="empty-state">
        <div class="empty-icon">
          <Icon name="book-open" size={24} />
        </div>
        <p class="empty-title">Instant Japanese Lookup</p>
        <p class="empty-sub">
          Type with Japanese IME, type romaji like <code>taberu</code> or <code>benkyou</code>, or paste any sentence.
        </p>
        <p class="empty-hint">
          Press <kbd>Esc</kbd> or <kbd>{shortcutLabel}</kbd> to hide.
        </p>
      </div>
    {:else if loading && !result}
      <div class="empty-state">
        <KyomiLogo size={44} mode="loading" />
        <p class="empty-sub">Searching dictionaries…</p>
      </div>
    {:else if result && (result.terms.length > 0 || result.kanji.length > 0)}
      {#if result.terms.length > 0}
        <div class="term-list">
          {#each result.terms as term (term.expression + "|" + term.reading + "|" + term.dictionaryTitle)}
            {@const key = termKey(term)}
            <article class="term-card">
              <div class="term-top">
                <div class="headword-block">
                  <div class="headword jp">
                    {#if term.furigana && term.furigana.length > 0}
                      {#each term.furigana as seg}
                        {#if seg.reading}
                          <ruby>{seg.text}<rt>{seg.reading}</rt></ruby>
                        {:else}
                          <span>{seg.text}</span>
                        {/if}
                      {/each}
                    {:else}
                      <span>{term.expression}</span>
                    {/if}
                  </div>
                  {#if term.reading && term.reading !== term.expression && (!term.furigana || term.furigana.length === 0)}
                    <span class="reading jp">{term.reading}</span>
                  {/if}
                </div>

                <div class="status-pills">
                  <button
                    type="button"
                    class="st-pill speak-pill"
                    onclick={(e) => speakJapanese(term.expression, e, term.reading)}
                    title="Hear Japanese pronunciation"
                    aria-label="Hear pronunciation"
                  >
                    <Icon name="volume" size={12} />
                  </button>
                  {#if ankiEnabled}
                    <button
                      type="button"
                      class="st-pill anki-pill"
                      class:on-anki={!!minedKeys[key]}
                      disabled={ankiBusyKey === key || !!minedKeys[key]}
                      onclick={() => mineQuickTerm(term)}
                      title="Mine word to Anki"
                    >
                      {minedKeys[key] ? "Anki ✓" : ankiBusyKey === key ? "…" : "+ Anki"}
                    </button>
                  {/if}
                  <button
                    type="button"
                    class="st-pill"
                    class:on-learning={term.wordStatus === "learning"}
                    disabled={statusBusyKey === key}
                    onclick={() => setStatus(term, "learning")}
                    title="Track in Kyomi Vocabulary Bank"
                  >
                    Track
                  </button>
                  <button
                    type="button"
                    class="st-pill"
                    class:on-known={term.wordStatus === "known"}
                    disabled={statusBusyKey === key}
                    onclick={() => setStatus(term, "known")}
                    title="Mark as Known"
                  >
                    Known
                  </button>
                  <button
                    type="button"
                    class="st-pill"
                    class:on-ignored={term.wordStatus === "ignored"}
                    disabled={statusBusyKey === key}
                    onclick={() => setStatus(term, "ignored")}
                    title="Ignore word"
                  >
                    Ignore
                  </button>
                </div>
              </div>

              {#if term.deinflectionReasons.length > 0 || term.pitches.length > 0 || term.frequencies.length > 0 || term.dictionaryTitle}
                <div class="meta-row">
                  {#if term.deinflectionReasons.length > 0}
                    <span class="meta-chip reason">{term.deinflectionReasons.join(" ← ")}</span>
                  {/if}
                  {#each term.pitches.slice(0, 3) as p}
                    <span class={`meta-chip pitch ${pitchClass(p.downstep)}`} title={`Pitch accent downstep ${p.downstep}`}>
                      [{p.downstep}]
                    </span>
                  {/each}
                  {#each term.frequencies.slice(0, 2) as f}
                    <span class="meta-chip freq">{f}</span>
                  {/each}
                  {#if term.lookupCount > 0}
                    <span class="meta-chip count" title="Times looked up in Kyomi">{term.lookupCount}×</span>
                  {/if}
                  <span class="meta-chip dict">{term.dictionaryTitle}</span>
                </div>
              {/if}

              <ol class="gloss-list">
                {#each term.glossaries.slice(0, 6) as gloss}
                  <li>{gloss}</li>
                {/each}
              </ol>
            </article>
          {/each}
        </div>
      {/if}

      {#if result.kanji.length > 0}
        <div class="kanji-section">
          <div class="section-cap">Kanji</div>
          <div class="kanji-list">
            {#each result.kanji.slice(0, 4) as k (k.character + "|" + k.dictionaryTitle)}
              <div class="kanji-card">
                <div class="kanji-char jp">{k.character}</div>
                <div class="kanji-info">
                  {#if k.meanings.length > 0}
                    <div class="kanji-meanings">{k.meanings.slice(0, 5).join(", ")}</div>
                  {/if}
                  <div class="kanji-readings jp">
                    {#if k.onyomi.length > 0}
                      <span><strong>On:</strong> {k.onyomi.slice(0, 4).join("、")}</span>
                    {/if}
                    {#if k.kunyomi.length > 0}
                      <span><strong>Kun:</strong> {k.kunyomi.slice(0, 4).join("、")}</span>
                    {/if}
                  </div>
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {:else}
      <div class="empty-state">
        <p class="empty-title">No matches for “{convertedQuery}”</p>
        {#if dictCount === 0}
          <p class="empty-sub">
            Import a Yomitan dictionary in <strong>Kyomi Settings → Subtitles &amp; Dictionaries</strong> to unlock full definitions.
          </p>
        {:else}
          <p class="empty-sub">
            Try typing the full kana reading, kanji, or checking your spelling.
          </p>
        {/if}
      </div>
    {/if}
  </div>

  {#if popupNotice}
    <div class="popup-notice" class:err={popupNotice.kind === "err"}>
      {popupNotice.text}
    </div>
  {/if}
</div>

<style>
  .popup-shell {
    position: relative;
    display: flex;
    flex-direction: column;
    width: 100vw;
    height: 100vh;
    background: #0b0d14;
    color: var(--text, #eef0f8);
    border: 1px solid #303756;
    border-radius: 12px;
    overflow: hidden;
    box-sizing: border-box;
    user-select: text;
  }

  .popup-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px 8px 12px;
    background: #101320;
    border-bottom: 1px solid #222740;
    cursor: grab;
    user-select: none;
    flex: none;
  }
  .popup-head:active {
    cursor: grabbing;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }
  .brand-jp {
    font-family: "Noto Sans JP Variable", "Noto Sans JP", sans-serif;
    font-size: 11px;
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 6px;
    background: rgba(167, 139, 250, 0.18);
    color: #c4b5fd;
    border: 1px solid rgba(167, 139, 250, 0.35);
  }
  .brand-title {
    font-size: 12.5px;
    font-weight: 600;
    color: #d6dbf0;
    letter-spacing: 0.01em;
  }

  .head-right {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .shortcut-badge {
    font-family: var(--font-mono, monospace);
    font-size: 10.5px;
    padding: 2px 6px;
    border-radius: 5px;
    background: #181c2e;
    border: 1px solid #2c3352;
    color: #9aa3c7;
  }
  .close-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: 6px;
    border: 0;
    background: transparent;
    color: #9aa3c7;
    cursor: pointer;
    transition: background 120ms ease, color 120ms ease;
  }
  .close-btn:hover {
    background: rgba(255, 255, 255, 0.09);
    color: #ffffff;
  }

  .search-wrap {
    padding: 10px 12px 8px;
    background: #0d101a;
    border-bottom: 1px solid #1e2339;
    flex: none;
  }
  .search-box {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    height: 38px;
    border-radius: 10px;
    background: #151929;
    border: 1.5px solid #303756;
    transition: border-color 140ms ease, box-shadow 140ms ease;
  }
  .search-box:focus-within {
    border-color: #a78bfa;
    box-shadow: 0 0 0 2px rgba(167, 139, 250, 0.18);
  }
  .search-box :global(.search-ic) {
    color: #8f98bc;
    flex: none;
  }
  .search-input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: #ffffff;
    font-size: 14.5px;
    font-family: "Inter Variable", "Noto Sans JP Variable", sans-serif;
  }
  .search-input::placeholder {
    color: #6b7394;
  }
  .kana-pill {
    flex: none;
    max-width: 110px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 2px 7px;
    border-radius: 99px;
    background: rgba(45, 212, 191, 0.14);
    border: 1px solid rgba(45, 212, 191, 0.35);
    color: #5eead4;
    font-size: 12px;
    font-family: "Noto Sans JP Variable", "Noto Sans JP", sans-serif;
  }
  .clear-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 99px;
    border: 0;
    background: rgba(255, 255, 255, 0.06);
    color: #9aa3c7;
    cursor: pointer;
    flex: none;
  }
  .clear-btn:hover {
    background: rgba(255, 255, 255, 0.14);
    color: #fff;
  }

  .sentence-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    margin-top: 8px;
    padding: 5px 6px;
    border-radius: 8px;
    background: #131726;
    border: 1px solid #222842;
  }
  .char-chip {
    border: 0;
    padding: 1px 3px;
    border-radius: 4px;
    background: transparent;
    color: #b7c0e0;
    font-family: "Noto Sans JP Variable", "Noto Sans JP", sans-serif;
    font-size: 13px;
    cursor: pointer;
  }
  .char-chip:hover {
    background: rgba(167, 139, 250, 0.16);
    color: #fff;
  }
  .char-chip.matched {
    background: rgba(167, 139, 250, 0.18);
    color: #e9d5ff;
  }
  .char-chip.active {
    background: #7c3aed;
    color: #ffffff;
  }

  .results-pane {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px 14px;
  }
  .results-pane::-webkit-scrollbar {
    width: 6px;
  }
  .results-pane::-webkit-scrollbar-thumb {
    background: #2b324f;
    border-radius: 99px;
  }

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    height: 100%;
    padding: 20px 18px;
    gap: 8px;
    color: #8d96b8;
  }
  .empty-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    border-radius: 12px;
    background: rgba(167, 139, 250, 0.12);
    color: #c4b5fd;
    margin-bottom: 4px;
  }
  .empty-title {
    margin: 0;
    font-size: 14.5px;
    font-weight: 600;
    color: #e4e8f7;
  }
  .empty-sub {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    max-width: 300px;
  }
  .empty-sub code {
    padding: 1px 5px;
    border-radius: 5px;
    background: #171b2d;
    color: #c4b5fd;
    font-family: var(--font-mono, monospace);
    font-size: 11.5px;
  }
  .empty-hint {
    margin: 6px 0 0;
    font-size: 11.5px;
    color: #6b7394;
  }
  .empty-hint kbd {
    padding: 1px 5px;
    border-radius: 4px;
    background: #171b2d;
    border: 1px solid #2b324f;
    color: #aeb7d6;
    font-family: var(--font-mono, monospace);
    font-size: 10.5px;
  }

  .term-list {
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  .term-card {
    padding: 10px 12px;
    border-radius: 10px;
    background: #131726;
    border: 1px solid #232944;
  }
  .term-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }
  .headword-block {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }
  .headword {
    font-size: 19px;
    font-weight: 700;
    color: #ffffff;
    line-height: 1.35;
  }
  .headword ruby rt {
    font-size: 10px;
    font-weight: 500;
    color: #a78bfa;
  }
  .reading {
    font-size: 12.5px;
    color: #9ba4c9;
  }

  .status-pills {
    display: flex;
    gap: 4px;
    flex: none;
  }
  .st-pill {
    padding: 2px 7px;
    border-radius: 99px;
    border: 1px solid #2d3556;
    background: #181d30;
    color: #98a2c7;
    font-size: 10.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background 120ms ease, color 120ms ease, border-color 120ms ease;
  }
  .st-pill:hover {
    background: #232a45;
    color: #fff;
  }
  .st-pill.on-learning {
    background: rgba(167, 139, 250, 0.22);
    border-color: #a78bfa;
    color: #e9d5ff;
  }
  .st-pill.on-known {
    background: rgba(45, 212, 191, 0.2);
    border-color: #2dd4bf;
    color: #99f6e4;
  }
  .st-pill.on-ignored {
    background: rgba(148, 163, 184, 0.2);
    border-color: #64748b;
    color: #cbd5e1;
  }

  .meta-row {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 6px;
  }
  .meta-chip {
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 5px;
    background: #1b2035;
    color: #a4aed0;
  }
  .meta-chip.reason {
    background: rgba(122, 162, 247, 0.14);
    color: #93c5fd;
  }
  .meta-chip.pitch.heiban {
    background: rgba(45, 212, 191, 0.14);
    color: #5eead4;
  }
  .meta-chip.pitch.atamadaka {
    background: rgba(251, 113, 133, 0.15);
    color: #fda4af;
  }
  .meta-chip.pitch.nakadaka {
    background: rgba(251, 191, 36, 0.15);
    color: #fcd34d;
  }
  .meta-chip.freq {
    background: rgba(167, 139, 250, 0.14);
    color: #c4b5fd;
  }
  .meta-chip.count {
    background: rgba(244, 114, 182, 0.14);
    color: #f9a8d4;
  }
  .meta-chip.dict {
    background: transparent;
    border: 1px solid #262d49;
    color: #7e88ab;
  }

  .gloss-list {
    margin: 7px 0 0;
    padding-left: 17px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12.5px;
    line-height: 1.45;
    color: #dce1f4;
  }

  .kanji-section {
    margin-top: 12px;
  }
  .section-cap {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: #7d87ab;
    margin-bottom: 6px;
  }
  .kanji-list {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .kanji-card {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 8px 10px;
    border-radius: 9px;
    background: #121625;
    border: 1px solid #212740;
  }
  .kanji-char {
    font-size: 26px;
    font-weight: 700;
    color: #c4b5fd;
    width: 36px;
    text-align: center;
    flex: none;
  }
  .kanji-info {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .kanji-meanings {
    font-size: 12.5px;
    font-weight: 600;
    color: #e6eaf8;
  }
  .kanji-readings {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 11.5px;
    color: #939dc2;
  }
  .kanji-readings strong {
    color: #7c87ae;
  }
  .speak-pill {
    padding: 3px 6px !important;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .anki-pill {
    border-color: rgba(56, 189, 248, 0.4) !important;
    color: #bae6fd !important;
  }
  .anki-pill:hover:not(:disabled) {
    background: rgba(56, 189, 248, 0.16) !important;
  }
  .anki-pill.on-anki {
    background: rgba(52, 211, 153, 0.2) !important;
    border-color: rgba(52, 211, 153, 0.55) !important;
    color: #a7f3d0 !important;
  }
  .popup-notice {
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 10px;
    padding: 7px 11px;
    border-radius: 9px;
    background: rgba(16, 185, 129, 0.92);
    color: #05130f;
    font-size: 12px;
    font-weight: 700;
    text-align: center;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.45);
    pointer-events: none;
  }
  .popup-notice.err {
    background: rgba(239, 68, 68, 0.94);
    color: #ffffff;
  }
</style>
