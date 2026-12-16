<script lang="ts">
  import type { MediaDetail } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import { app } from "$lib/app.svelte";
  import { goto } from "$app/navigation";

  let { d, anilistSaving, effectiveWatched, totalEps, updateAnilist }: {
    d: MediaDetail;
    anilistSaving: boolean;
    effectiveWatched: number;
    totalEps: number;
    updateAnilist: (opts: { status?: string | null; progress?: number | null; score?: number | null }) => Promise<void>;
  } = $props();

  const ANILIST_STATUSES = [
    { key: "CURRENT", label: "Watching" },
    { key: "PLANNING", label: "Planning" },
    { key: "COMPLETED", label: "Completed" },
    { key: "PAUSED", label: "Paused" },
    { key: "DROPPED", label: "Dropped" },
    { key: "REPEATING", label: "Rewatching" },
  ] as const;
</script>

<div class="anilist-tracker card" id="detail-anilist-tracker">
  <div class="tracker-head">
    <span class="tracker-brand">
      <Icon name="user" size={13} />
      AniList Tracker
      {#if anilistSaving}<span class="spinner spinner-xs"></span>{/if}
    </span>
    {#if !app.anilist?.connected}
      <button
        class="tracker-signin-link"
        onclick={() => {
          try { localStorage.setItem("kyomi.settings.category", "integrations"); } catch {}
          goto("/settings");
        }}
      >
        Connect AniList in Settings to sync →
      </button>
    {/if}
  </div>

  <div class="tracker-controls">
    <div class="status-pills" role="group" aria-label="AniList status">
      {#each ANILIST_STATUSES as st (st.key)}
        <button
          class="status-pill"
          class:active={d.anilistStatus === st.key}
          disabled={anilistSaving}
          onclick={() => updateAnilist({ status: st.key })}
          id={`al-status-${st.key.toLowerCase()}`}
        >
          {st.label}
        </button>
      {/each}
    </div>

    <div class="tracker-right">
      <div class="prog-stepper" aria-label="Episode progress">
        <button
          class="step-btn"
          disabled={anilistSaving || effectiveWatched <= 0}
          onclick={() => updateAnilist({ progress: Math.max(0, effectiveWatched - 1) })}
          title="Decrease watched episodes by 1"
          id="al-prog-dec"
        >
          −
        </button>
        <span class="prog-readout">
          <strong>{effectiveWatched}</strong><span>/{totalEps || "?"}</span> eps
        </span>
        <button
          class="step-btn plus"
          disabled={anilistSaving || (totalEps > 0 && effectiveWatched >= totalEps)}
          onclick={() => updateAnilist({ progress: effectiveWatched + 1 })}
          title={`Mark episode ${effectiveWatched + 1} as watched`}
          id="al-prog-inc"
        >
          +1 Ep
        </button>
      </div>

      <label class="score-picker" title="Your AniList score">
        <Icon name="star" size={13} fill />
        <select
          value={d.anilistScore ? String(Math.round(d.anilistScore)) : ""}
          disabled={anilistSaving}
          onchange={(ev) => {
            const val = (ev.currentTarget as HTMLSelectElement).value;
            if (val) updateAnilist({ score: Number(val) });
          }}
          id="al-score-select"
        >
          <option value="">Score —</option>
          <option value="10">10 · Masterpiece</option>
          <option value="9">9 · Great</option>
          <option value="8">8 · Very Good</option>
          <option value="7">7 · Good</option>
          <option value="6">6 · Fine</option>
          <option value="5">5 · Average</option>
          <option value="4">4 · Bad</option>
          <option value="3">3 · Very Bad</option>
          <option value="2">2 · Horrible</option>
          <option value="1">1 · Appalling</option>
        </select>
      </label>
    </div>
  </div>
</div>

<style>
  .anilist-tracker {
    margin-top: 14px;
    padding: 12px 14px;
    border-radius: var(--r-md);
    border: none;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .tracker-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .tracker-brand {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--font-display);
    font-size: 12px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-2);
  }
  .tracker-signin-link {
    background: transparent;
    border: 0;
    padding: 0;
    color: var(--coral);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .tracker-signin-link:hover { text-decoration: underline; }
  .tracker-controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .status-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .status-pill {
    height: 30px;
    padding: 0 11px;
    border-radius: 8px;
    border: 1.5px solid var(--border-strong);
    background: var(--bg-elev);
    color: var(--text-2);
    font-family: var(--font-display);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: all var(--t-fast) var(--ease);
  }
  .status-pill:hover:not(:disabled) {
    color: var(--text);
    border-color: var(--line);
    transform: translate(-1px, -1px);
  }
  .status-pill.active {
    background: var(--coral);
    color: var(--on-coral);
    border-color: var(--line);
    box-shadow: 2px 2px 0 var(--line);
  }
  .tracker-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .prog-stepper {
    display: inline-flex;
    align-items: center;
    border-radius: 8px;
    border: 1.5px solid var(--line);
    background: var(--bg-elev);
    overflow: hidden;
    height: 32px;
  }
  .step-btn {
    height: 100%;
    padding: 0 10px;
    border: 0;
    background: var(--surface-2);
    color: var(--text);
    font-family: var(--font-display);
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease);
  }
  .step-btn:hover:not(:disabled) {
    background: var(--coral);
    color: var(--on-coral);
  }
  .step-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .step-btn.plus { border-left: 1.5px solid var(--line); }
  .prog-readout {
    padding: 0 10px;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    border-left: 1.5px solid var(--line);
  }
  .prog-readout strong {
    font-weight: 800;
    color: var(--text);
  }
  .prog-readout span { color: var(--text-3); }
  .score-picker {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 32px;
    padding: 0 8px 0 9px;
    border-radius: 8px;
    border: 1.5px solid var(--line);
    background: var(--bg-elev);
    color: var(--amber);
  }
  .score-picker select {
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--font-display);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    outline: none;
  }
  .score-picker select option {
    background: var(--surface);
    color: var(--text);
  }
</style>
