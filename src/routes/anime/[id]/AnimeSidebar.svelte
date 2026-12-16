<script lang="ts">
  import type { MediaDetail } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { img } from "$lib/api";
  import { JA } from "$lib/ja";
  import { formatDate, formatLabel, relationLabel } from "$lib/format";

  let { d, relations }: { d: MediaDetail; relations: MediaDetail["relations"] } = $props();
</script>

<aside class="side-col">
  {#if relations.length > 0}
    <section class="card side-card">
      <h2 class="side-title">Related <Ja text={JA.rows.related} class="ja-sub" /></h2>
      <div class="relations">
        {#each relations as r (r.relatedId)}
          {@const rc = img(r.coverPath, r.coverUrl)}
          <a class="relation" class:not-owned={r.ownedCount === 0} href={`/anime/${r.relatedId}`}>
            <div class="r-cover">{#if rc}<img src={rc} alt="" loading="lazy" />{/if}</div>
            <div class="r-info">
              <span class="r-type">{relationLabel(r.relationType)}</span>
              <strong>{r.title}</strong>
              <span class="faint">{[formatLabel(r.format), r.seasonYear].filter(Boolean).join(" · ")}</span>
            </div>
            {#if r.ownedCount > 0}
              <span class="badge badge-ok">Owned</span>
            {:else}
              <span class="badge" title="View details in Kyomi">View</span>
            {/if}
          </a>
        {/each}
      </div>
    </section>
  {/if}

  <section class="card side-card">
    <h2 class="side-title">Details</h2>
    <dl>
      {#if d.titleEnglish}<dt>English</dt><dd>{d.titleEnglish}</dd>{/if}
      {#if d.titleRomaji}<dt>Romaji</dt><dd>{d.titleRomaji}</dd>{/if}
      {#if d.titleNative}<dt>Native</dt><dd class="jp">{d.titleNative}</dd>{/if}
      {#if d.synonyms.length}<dt>Also known as</dt><dd>{d.synonyms.slice(0, 5).join(" · ")}</dd>{/if}
      {#if d.startDate}
        <dt>Aired</dt>
        <dd>{formatDate(d.startDate)}{#if d.endDate && d.endDate !== d.startDate} → {formatDate(d.endDate)}{/if}</dd>
      {/if}
      {#if d.studios.length}<dt>Studio</dt><dd>{d.studios.join(", ")}</dd>{/if}
      {#if d.episodes}<dt>Episodes</dt><dd>{d.episodes}</dd>{/if}
    </dl>
    {#if d.genres.length}
      <div class="tags">{#each d.genres as g (g)}<span class="chip static">{g}</span>{/each}</div>
    {/if}
    {#if d.tags.length}
      <div class="tags small">{#each d.tags.slice(0, 12) as t (t)}<span class="badge">{t}</span>{/each}</div>
    {/if}
  </section>

  <section class="card side-card">
    <h2 class="side-title">Files</h2>
    {#each d.groups as g (g.id)}
      <div class="group">
        <Icon name="folder" size={14} />
        <span title={g.folderPath ?? g.displayName}>{g.displayName}</span>
        {#if g.manual}<span class="badge badge-ok">Manual</span>
        {:else if g.confidence !== null}<span class="badge" class:badge-warn={g.confidence < 0.8}>{Math.round(g.confidence * 100)}%</span>{/if}
      </div>
    {:else}
      <p class="faint" style="font-size: 13px; margin: 0;">No local folder yet. Click <strong>Download</strong> above to fetch via qBittorrent.</p>
    {/each}
    <p class="src faint">
      AniList #{d.anilistId}{#if d.idMal} · MAL #{d.idMal}{/if}
      {#if d.episodesSource} · episodes via {d.episodesSource.replace("anizip", "ani.zip").replace("+", " + ")}{/if}
    </p>
  </section>
</aside>

<style>
  .side-col {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .side-card {
    padding: 18px;
    border: none;
  }
  .side-title {
    font-size: 17px;
    font-weight: 600;
    margin-bottom: 14px;
  }
  .relations {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .relation {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 7px;
    border: none;
    border-radius: var(--r-md);
    background: transparent;
    text-align: left;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease);
  }
  .relation:hover { background: var(--surface-2); }
  .relation.not-owned .r-cover { filter: grayscale(0.8) brightness(0.6); }
  .relation.not-owned strong { color: var(--text-2); }
  .r-cover {
    width: 42px;
    height: 60px;
    flex: none;
    border-radius: 7px;
    overflow: hidden;
    background: var(--surface-3);
  }
  .r-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .r-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .r-type {
    font-family: var(--font-display);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--neon-violet);
  }
  .r-info strong {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .r-info .faint { font-size: 12px; }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 14px;
    margin: 0;
    font-size: 13px;
  }
  dt { color: var(--text-3); }
  dd {
    margin: 0;
    color: var(--text-2);
    word-break: break-word;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 16px;
  }
  .tags.small { margin-top: 10px; }
  .tags .badge {
    text-transform: none;
    letter-spacing: 0;
    font-weight: 500;
  }
  .chip.static {
    cursor: default;
    height: 26px;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 0;
    color: var(--text-3);
    font-size: 13px;
  }
  .group span:not(.badge) {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-2);
  }
  .src {
    margin-top: 10px;
    font-size: 11.5px;
  }
</style>
