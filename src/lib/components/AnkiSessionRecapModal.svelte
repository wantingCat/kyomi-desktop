<script lang="ts">
  import { onDestroy } from "svelte";
  import { api, type AnkiMinedCardItem } from "$lib/api";
  import { app, type AnkiRecapModalTarget } from "$lib/app.svelte";
  import Icon from "./Icon.svelte";
  import Ja from "./Ja.svelte";

  interface Props {
    target: AnkiRecapModalTarget;
    onclose: () => void;
  }

  let { target, onclose }: Props = $props();

  interface DraftState {
    expression: string;
    reading: string;
    sentence: string;
    meaning: string;
    cardStyle: "vocab" | "sentence";
    dirty: boolean;
    saving: boolean;
    deleting: boolean;
  }

  let cards = $state<AnkiMinedCardItem[]>([]);
  let drafts = $state<Record<number, DraftState>>({});
  let mediaCache = $state<Record<string, string>>({});
  let loading = $state(true);
  let playingKey = $state<string | null>(null);
  let activeAudio: HTMLAudioElement | null = null;

  $effect(() => {
    const t = target;
    void loadCards(t);
  });

  onDestroy(() => {
    stopAudio();
  });

  function stopAudio() {
    if (activeAudio) {
      activeAudio.pause();
      activeAudio = null;
    }
    playingKey = null;
  }

  async function loadCards(t: AnkiRecapModalTarget) {
    loading = true;
    try {
      const list =
        t.mode === "session"
          ? await api.ankiGetSessionRecap(t.sessionId)
          : await api.ankiGetRecentMined(30);
      cards = list;
      const nextDrafts: Record<number, DraftState> = {};
      for (const c of list) {
        nextDrafts[c.id] = {
          expression: c.expression,
          reading: c.reading,
          sentence: c.sentence,
          meaning: c.meaning,
          cardStyle: c.cardStyle === "sentence" ? "sentence" : "vocab",
          dirty: false,
          saving: false,
          deleting: false,
        };
      }
      drafts = nextDrafts;

      // Lazy-fetch scene screenshots from local AnkiConnect (zero leftover temp files on disk)
      for (const c of list) {
        if (c.screenshotFile && !mediaCache[c.screenshotFile]) {
          void fetchMedia(c.screenshotFile);
        }
      }
    } catch (e) {
      app.toast(`Could not load mined Anki cards: ${e}`, "error");
    } finally {
      loading = false;
    }
  }

  async function fetchMedia(filename: string): Promise<string | null> {
    if (mediaCache[filename]) return mediaCache[filename];
    try {
      const url = await api.ankiGetMediaDataUrl(filename);
      if (url) {
        mediaCache = { ...mediaCache, [filename]: url };
        return url;
      }
    } catch {
      /* Anki may be closed */
    }
    return null;
  }

  async function playMediaClip(filename: string) {
    if (playingKey === filename) {
      stopAudio();
      return;
    }
    stopAudio();
    playingKey = filename;
    const url = await fetchMedia(filename);
    if (!url) {
      playingKey = null;
      app.toast("Open Anki to preview saved audio clips.", "warn", 3500);
      return;
    }
    try {
      const audio = new Audio(url);
      activeAudio = audio;
      audio.onended = () => {
        if (playingKey === filename) playingKey = null;
      };
      audio.onerror = () => {
        if (playingKey === filename) playingKey = null;
      };
      await audio.play();
    } catch {
      playingKey = null;
    }
  }

  function patchDraft(cardId: number, patch: Partial<DraftState>) {
    const cur = drafts[cardId];
    if (!cur) return;
    drafts = {
      ...drafts,
      [cardId]: { ...cur, ...patch, dirty: true },
    };
  }

  async function saveCard(cardId: number) {
    const d = drafts[cardId];
    if (!d || d.saving) return;
    drafts = { ...drafts, [cardId]: { ...d, saving: true } };
    try {
      const updated = await api.ankiUpdateMinedCard({
        cardId,
        expression: d.expression,
        reading: d.reading,
        sentence: d.sentence,
        meaning: d.meaning,
        cardStyle: d.cardStyle,
      });
      cards = cards.map((c) => (c.id === cardId ? updated : c));
      drafts = {
        ...drafts,
        [cardId]: {
          ...d,
          expression: updated.expression,
          reading: updated.reading,
          sentence: updated.sentence,
          meaning: updated.meaning,
          cardStyle: updated.cardStyle === "sentence" ? "sentence" : "vocab",
          dirty: false,
          saving: false,
        },
      };
      app.toast(`Saved "${updated.expression}" to Anki!`, "info", 3000);
    } catch (e) {
      drafts = { ...drafts, [cardId]: { ...d, saving: false } };
      app.toast(`Could not update Anki note: ${e}`, "error", 6000);
    }
  }

  async function deleteCard(card: AnkiMinedCardItem) {
    const d = drafts[card.id];
    if (!d || d.deleting) return;
    drafts = { ...drafts, [card.id]: { ...d, deleting: true } };
    try {
      await api.ankiDeleteMinedCard(card.id);
      cards = cards.filter((c) => c.id !== card.id);
      app.toast(`Deleted "${card.expression}" from Anki.`, "info", 3000);
    } catch (e) {
      drafts = { ...drafts, [card.id]: { ...d, deleting: false } };
      app.toast(`Could not delete note: ${e}`, "error", 6000);
    }
  }

  async function openInAnkiBrowser(noteId: number) {
    try {
      await api.ankiOpenInBrowser(`nid:${noteId}`);
    } catch (e) {
      app.toast(`Could not open Anki Browser: ${e}`, "error");
    }
  }

  async function handleDone() {
    stopAudio();
    if (target.mode === "session") {
      try {
        await api.ankiMarkRecapReviewed(target.sessionId);
      } catch {
        /* ignore */
      }
    }
    onclose();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      void handleDone();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="recap-backdrop" role="presentation" onclick={handleDone}>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="recap-modal"
    role="dialog"
    aria-modal="true"
    aria-label="Mined Anki Cards Recap"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <header class="rm-head">
      <div>
        <div class="rm-eyebrow">
          <Icon name="layers" size={14} />
          <span>
            {target.mode === "session" ? "SESSION MINED CARDS RECAP" : "RECENTLY MINED TO ANKI"} ·
            <Ja text="暗記" />
          </span>
        </div>
        <h2>
          {#if target.mode === "session"}
            You mined {cards.length} {cards.length === 1 ? "card" : "cards"} this session
          {:else}
            Recent Anki Cards ({cards.length})
          {/if}
        </h2>
        <p class="rm-sub">
          Preview screenshots &amp; dialogue audio, tweak wording, flip between Vocab/Sentence style, or delete cards directly in Anki.
        </p>
      </div>
      <button type="button" class="rm-close" onclick={handleDone} aria-label="Close">
        <Icon name="x" size={16} />
      </button>
    </header>

    <div class="rm-body">
      {#if loading}
        <div class="rm-empty">
          <span class="spinner"></span>
          <span>Loading mined cards…</span>
        </div>
      {:else if cards.length === 0}
        <div class="rm-empty">
          <Icon name="layers" size={26} />
          <span>No mined Anki cards yet. Hover a word in Kyomi Player or Vocabulary Bank and click <strong>+ Anki</strong>!</span>
        </div>
      {:else}
        {#each cards as card (card.id)}
          {@const d = drafts[card.id]}
          {#if d}
            <article class="recap-card">
              <div class="rc-media-col">
                {#if card.screenshotFile && mediaCache[card.screenshotFile]}
                  <img
                    class="rc-shot"
                    src={mediaCache[card.screenshotFile]}
                    alt={`Scene screenshot for ${card.expression}`}
                  />
                {:else}
                  <div class="rc-shot-empty">
                    <Icon name="film" size={20} />
                    <span>{card.screenshotFile ? "Screenshot in Anki" : "No screenshot"}</span>
                  </div>
                {/if}

                <div class="rc-audio-row">
                  {#if card.sentenceAudioFile}
                    <button
                      type="button"
                      class="rc-audio-btn"
                      class:playing={playingKey === card.sentenceAudioFile}
                      onclick={() => card.sentenceAudioFile && playMediaClip(card.sentenceAudioFile)}
                    >
                      <Icon name="volume" size={13} />
                      <span>{playingKey === card.sentenceAudioFile ? "Stop" : "Dialogue"}</span>
                    </button>
                  {/if}
                  {#if card.wordAudioFile}
                    <button
                      type="button"
                      class="rc-audio-btn"
                      class:playing={playingKey === card.wordAudioFile}
                      onclick={() => card.wordAudioFile && playMediaClip(card.wordAudioFile)}
                    >
                      <Icon name="volume" size={13} />
                      <span>{playingKey === card.wordAudioFile ? "Stop" : "Word"}</span>
                    </button>
                  {/if}
                </div>

                {#if card.showTitle}
                  <div class="rc-source">{card.showTitle}</div>
                {/if}
                <div class="rc-deck">{card.deckName} · {card.modelName}</div>
              </div>

              <div class="rc-fields-col">
                <div class="rc-top-row">
                  <div class="rc-pair">
                    <label class="mini-lbl">
                      <span>Expression</span>
                      <input
                        class="mini-in expr"
                        value={d.expression}
                        oninput={(e) => patchDraft(card.id, { expression: (e.currentTarget as HTMLInputElement).value })}
                      />
                    </label>
                    <label class="mini-lbl">
                      <span>Reading</span>
                      <input
                        class="mini-in"
                        value={d.reading}
                        oninput={(e) => patchDraft(card.id, { reading: (e.currentTarget as HTMLInputElement).value })}
                      />
                    </label>
                  </div>

                  <div class="style-flip">
                    <button
                      type="button"
                      class:active={d.cardStyle === "vocab"}
                      onclick={() => patchDraft(card.id, { cardStyle: "vocab" })}
                      title="Front shows target word only"
                    >
                      Vocab
                    </button>
                    <button
                      type="button"
                      class:active={d.cardStyle === "sentence"}
                      onclick={() => patchDraft(card.id, { cardStyle: "sentence" })}
                      title="Front shows highlighted anime sentence"
                    >
                      Sentence
                    </button>
                  </div>
                </div>

                <label class="mini-lbl">
                  <span>Anime Sentence</span>
                  <input
                    class="mini-in"
                    value={d.sentence}
                    oninput={(e) => patchDraft(card.id, { sentence: (e.currentTarget as HTMLInputElement).value })}
                    placeholder="Optional anime sentence…"
                  />
                </label>

                <label class="mini-lbl">
                  <span>Meaning</span>
                  <textarea
                    class="mini-ta"
                    rows="2"
                    value={d.meaning}
                    oninput={(e) => patchDraft(card.id, { meaning: (e.currentTarget as HTMLTextAreaElement).value })}
                  ></textarea>
                </label>

                <div class="rc-actions">
                  <button
                    type="button"
                    class="btn-save"
                    disabled={!d.dirty || d.saving}
                    onclick={() => saveCard(card.id)}
                  >
                    {d.saving ? "Saving…" : d.dirty ? "Save to Anki" : "Synced ✓"}
                  </button>
                  <button
                    type="button"
                    class="btn-link"
                    onclick={() => openInAnkiBrowser(card.ankiNoteId)}
                  >
                    <Icon name="external" size={13} /> Open in Anki
                  </button>
                  <button
                    type="button"
                    class="btn-del"
                    disabled={d.deleting}
                    onclick={() => deleteCard(card)}
                  >
                    <Icon name="trash" size={13} /> {d.deleting ? "Deleting…" : "Delete"}
                  </button>
                </div>
              </div>
            </article>
          {/if}
        {/each}
      {/if}
    </div>

    <footer class="rm-foot">
      <span class="faint">Media is stored directly inside Anki's collection — zero temp files left on disk.</span>
      <button type="button" class="btn-done" onclick={handleDone}>
        Done
      </button>
    </footer>
  </div>
</div>

<style>
  .recap-backdrop {
    position: fixed;
    inset: 0;
    z-index: 950;
    background: rgba(5, 7, 14, 0.78);
    backdrop-filter: blur(8px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }
  .recap-modal {
    width: min(980px, 100%);
    max-height: 88vh;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: 20px;
    box-shadow: var(--shadow-lg, 0 24px 70px rgba(0, 0, 0, 0.6));
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .rm-head {
    padding: 20px 24px 16px;
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 14px;
  }
  .rm-eyebrow {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--font-label);
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.12em;
    color: #38bdf8;
    margin-bottom: 4px;
  }
  .rm-head h2 { margin: 0; font-size: 21px; font-weight: 800; }
  .rm-sub { margin: 4px 0 0; font-size: 12.5px; color: var(--text-2); }
  .rm-close {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }
  .rm-close:hover { color: var(--text); border-color: var(--border-strong); }

  .rm-body {
    flex: 1;
    overflow-y: auto;
    padding: 18px 24px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .rm-empty {
    padding: 54px 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    text-align: center;
    color: var(--text-2);
    font-size: 13.5px;
  }
  .recap-card {
    display: grid;
    grid-template-columns: 230px minmax(0, 1fr);
    gap: 16px;
    padding: 14px;
    border-radius: 14px;
    background: var(--bg-2);
    border: 1px solid var(--border);
  }
  @media (max-width: 720px) {
    .recap-card { grid-template-columns: 1fr; }
  }
  .rc-media-col {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .rc-shot {
    width: 100%;
    aspect-ratio: 16 / 9;
    object-fit: cover;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: #070912;
  }
  .rc-shot-empty {
    width: 100%;
    aspect-ratio: 16 / 9;
    border-radius: 10px;
    border: 1px dashed var(--border);
    background: rgba(15, 23, 42, 0.5);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    color: var(--text-3);
    font-size: 11.5px;
  }
  .rc-audio-row {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .rc-audio-btn {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 6px 10px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-2);
    font-family: inherit;
    font-size: 11.5px;
    font-weight: 700;
    cursor: pointer;
  }
  .rc-audio-btn:hover,
  .rc-audio-btn.playing {
    color: #e9d5ff;
    border-color: rgba(168, 85, 247, 0.7);
    background: rgba(168, 85, 247, 0.16);
  }
  .rc-source { font-size: 11.5px; font-weight: 700; color: var(--text-2); }
  .rc-deck { font-size: 11px; color: var(--text-3); }

  .rc-fields-col {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  .rc-top-row {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .rc-pair {
    display: flex;
    gap: 10px;
    flex: 1;
    min-width: 220px;
  }
  .mini-lbl {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 1;
    min-width: 0;
  }
  .mini-lbl span {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-3);
  }
  .mini-in,
  .mini-ta {
    width: 100%;
    padding: 7px 10px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    font-family: inherit;
    font-size: 13px;
    outline: none;
    box-sizing: border-box;
  }
  .mini-in.expr { font-size: 15px; font-weight: 700; }
  .mini-in:focus,
  .mini-ta:focus { border-color: var(--accent); }
  .mini-ta { resize: vertical; line-height: 1.45; }

  .style-flip {
    display: inline-flex;
    padding: 3px;
    border-radius: 9px;
    background: var(--surface);
    border: 1px solid var(--border);
  }
  .style-flip button {
    border: none;
    background: transparent;
    color: var(--text-3);
    padding: 5px 10px;
    border-radius: 7px;
    font-family: inherit;
    font-size: 11.5px;
    font-weight: 700;
    cursor: pointer;
  }
  .style-flip button.active {
    background: rgba(168, 85, 247, 0.24);
    color: #f3e8ff;
  }

  .rc-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-top: 2px;
  }
  .btn-save {
    padding: 6px 13px;
    border-radius: 9px;
    border: none;
    background: var(--cta);
    color: var(--on-cta);
    font-family: inherit;
    font-size: 12px;
    font-weight: 800;
    cursor: pointer;
  }
  .btn-save:disabled {
    background: rgba(52, 211, 153, 0.16);
    color: #6ee7b7;
    cursor: default;
  }
  .btn-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 10px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-2);
    font-family: inherit;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .btn-link:hover { color: var(--text); border-color: var(--border-strong); }
  .btn-del {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 10px;
    border-radius: 9px;
    border: 1px solid rgba(248, 113, 113, 0.35);
    background: rgba(248, 113, 113, 0.08);
    color: #fca5a5;
    font-family: inherit;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .btn-del:hover { background: rgba(248, 113, 113, 0.18); }

  .rm-foot {
    padding: 14px 24px;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 12px;
  }
  .btn-done {
    padding: 9px 22px;
    border-radius: 11px;
    border: none;
    background: var(--cta);
    color: var(--on-cta);
    font-family: inherit;
    font-size: 13px;
    font-weight: 800;
    cursor: pointer;
    box-shadow: var(--neon-glow);
  }
</style>
