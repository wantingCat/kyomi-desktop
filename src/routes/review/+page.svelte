<script lang="ts">
  import { img } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { displayTitle, formatLabel } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import FixMatchDialog from "$lib/components/FixMatchDialog.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA } from "$lib/ja";

  const JA_REVIEW = { unmatched: "未照合", lowConfidence: "要確認", allClear: "完了" } as const;

  let fixing = $state<{ query: string; groupId?: number; fromAnilistId?: number; subtitle: string } | null>(null);
  const uncertain = $derived(app.cards.filter((c) => c.needsReview));
</script>

<svelte:head><title>Needs review · Kyomi</title></svelte:head>

<div class="page review-page">
  <header class="head">
    <Ja text={JA.pages.review.ja} class="kanji-watermark" />
    <h1>Needs review <Ja text={JA.pages.review.ja} class="ja-sub" /></h1>
    <p class="muted">Folders Kyomi couldn't identify automatically, and matches it isn't sure about. Fix them once and Kyomi keeps your choice.</p>
  </header>

  {#if app.unmatched.length === 0 && uncertain.length === 0}
    <div class="empty">
      <h2>All clear <Ja text={JA_REVIEW.allClear} class="ja-sub" /></h2>
      <p class="muted">Every folder has been matched.</p>
    </div>
  {/if}

  {#if app.unmatched.length > 0}
    <section class="block">
      <h2 class="section-title">Unmatched <Ja text={JA_REVIEW.unmatched} class="ja-sub" /> <span class="count">{app.unmatched.length}</span></h2>
      <div class="list">
        {#each app.unmatched as g, i (g.id)}
          <div class="item" style:--i={i}>
            <div class="icon warn"><Icon name="folder" size={20} /></div>
            <div class="info">
              <strong>{g.displayName}</strong>
              <span class="faint">
                {g.fileCount} file{g.fileCount === 1 ? "" : "s"} · searched as “{g.titleGuess}”
              </span>
              <div class="samples">
                {#each g.sampleFiles as f (f)}<code>{f}</code>{/each}
              </div>
            </div>
            <button
              class="btn btn-primary"
              onclick={() => (fixing = { query: g.titleGuess, groupId: g.id, subtitle: g.folderPath ?? g.displayName })}
            >
              <Icon name="search" size={15} /> Find match
            </button>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  {#if uncertain.length > 0}
    <section class="block">
      <h2 class="section-title">Low confidence <Ja text={JA_REVIEW.lowConfidence} class="ja-sub" /> <span class="count">{uncertain.length}</span></h2>
      <div class="list">
        {#each uncertain as m, i (m.anilistId)}
          {@const cover = img(m.coverPath, m.coverUrl)}
          <div class="item" style:--i={i}>
            <a class="cover" href={`/anime/${m.anilistId}`} aria-label={displayTitle(m)}>{#if cover}<img src={cover} alt="" loading="lazy" />{/if}</a>
            <div class="info">
              <a href={`/anime/${m.anilistId}`}><strong>{displayTitle(m)}</strong></a>
              {#if m.titleNative && m.titleNative !== displayTitle(m)}
                <Ja text={m.titleNative} block class="native" />
              {/if}
              <span class="faint">{[formatLabel(m.format), m.seasonYear, `${m.ownedCount} files`].filter(Boolean).join(" · ")}</span>
            </div>
            <button
              class="btn"
              onclick={() =>
                (fixing = {
                  query: m.titleRomaji ?? displayTitle(m),
                  fromAnilistId: m.anilistId,
                  subtitle: `Currently matched to “${displayTitle(m)}”`,
                })}
            >
              <Icon name="link" size={15} /> Change
            </button>
          </div>
        {/each}
      </div>
    </section>
  {/if}
</div>

{#if fixing}
  <FixMatchDialog
    initialQuery={fixing.query}
    groupId={fixing.groupId}
    fromAnilistId={fixing.fromAnilistId}
    subtitle={fixing.subtitle}
    onclose={() => (fixing = null)}
  />
{/if}

<style>
  .review-page { padding-top: calc(var(--nav-h) + var(--nav-inset) + 24px); }
  .head { position: relative; overflow: visible; isolation: isolate; margin: 0 0 28px; padding: 14px 0 12px; min-height: 100px; }
  .head h1 { font-size: 34px; font-weight: 700; position: relative; z-index: 1; }
  .head p { margin-top: 6px; max-width: 640px; position: relative; z-index: 1; }
  .block { margin-bottom: 36px; }
  .list { display: flex; flex-direction: column; gap: 10px; }
  .item { display: flex; align-items: center; gap: 16px; padding: 14px 16px; border-radius: var(--r-md); background: var(--surface); box-shadow: var(--shadow-sm); }
  .icon { width: 44px; height: 44px; flex: none; display: grid; place-items: center; border-radius: var(--r-md); background: rgba(251, 191, 36, 0.16); color: var(--amber); }
  .cover { width: 44px; height: 64px; flex: none; border-radius: 8px; overflow: hidden; background: var(--surface-2); }
  .cover img { width: 100%; height: 100%; object-fit: cover; }
  .info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .samples { display: flex; flex-direction: column; gap: 2px; margin-top: 6px; }
  code { font-family: var(--font-mono); font-size: 11.5px; color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .empty { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 60px 20px 80px; text-align: center; }
</style>
