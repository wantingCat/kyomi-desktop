<script lang="ts">
  import type { MediaDetail } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { displayTitle, formatLabel, franchiseLabel, seasonJa } from "$lib/format";

  let { d, seasons }: { d: MediaDetail; seasons: MediaDetail["franchise"] } = $props();
</script>

{#if seasons.length > 1}
  <nav class="seasons" aria-label="Seasons">
    {#each seasons as s, i (s.anilistId)}
      {@const t = s.episodes ?? (s.format === "MOVIE" ? 1 : null)}
      {@const done = t !== null && t > 0 && s.watchedCount >= t}
      {@const current = s.anilistId === d.anilistId}
      <a
        class="season"
        class:active={current}
        class:done
        href={`/anime/${s.anilistId}`}
        data-sveltekit-replacestate
        data-sveltekit-noscroll
        aria-current={current ? "page" : undefined}
        title={displayTitle(s)}
        style:--i={i}
        id={`season-tab-${s.anilistId}`}
      >
        <span class="s-label"><Ja text={seasonJa(s, seasons)} class="s-ja" />{franchiseLabel(s, seasons[0])}</span>
        <span class="s-meta">{[formatLabel(s.format), s.seasonYear].filter(Boolean).join(" · ")}</span>
        <span class="s-progress">
          {#if done}
            <Icon name="check" size={11} stroke={3} /> Watched
          {:else}
            {s.watchedCount}/{t ?? "?"} watched
          {/if}
        </span>
        <span class="s-bar"><span style:width={`${t ? Math.min(100, (s.watchedCount / t) * 100) : 0}%`}></span></span>
      </a>
    {/each}
  </nav>
{/if}

<style>
  .seasons {
    display: flex;
    gap: 12px;
    margin-top: 30px;
    padding: 6px 6px 12px 4px;
    overflow-x: auto;
    scroll-snap-type: x proximity;
  }
  .season {
    position: relative;
    flex: 0 0 auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 150px;
    max-width: 250px;
    padding: 10px 14px 14px;
    border-radius: var(--r-md);
    border: none;
    background: var(--surface);
    color: var(--text);
    scroll-snap-align: start;
    overflow: hidden;
    box-shadow: var(--shadow-sm);
    transition: transform var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
  }
  .season:hover {
    transform: translateY(-2px);
    background: var(--surface-2);
  }
  .season.active {
    background: color-mix(in srgb, var(--neon-violet) 16%, var(--surface));
    box-shadow:
      inset 0 0 0 1px color-mix(in srgb, var(--neon-violet) 45%, transparent),
      var(--neon-glow);
    color: var(--text);
  }
  .s-label :global(.s-ja) {
    margin-right: 6px;
    font-size: 13px;
    color: var(--text-2);
  }
  .s-label {
    font-family: var(--font-display);
    font-size: 15.5px;
    font-weight: 600;
    line-height: 1.25;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .s-meta, .s-progress {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-3);
    white-space: nowrap;
  }
  .s-progress {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-top: 2px;
  }
  .season.done .s-progress { color: var(--ok); }
  .season.active .s-meta, .season.active .s-progress { color: var(--text-2); }
  .s-bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 3px;
    background: rgba(255, 255, 255, 0.1);
  }
  .s-bar span {
    display: block;
    height: 100%;
    background: var(--neon);
    transition: width 600ms var(--ease);
  }
  .season.done .s-bar span { background: var(--ok); }
  @media (prefers-reduced-motion: reduce) {
    .season:hover { transform: none; }
  }
</style>
