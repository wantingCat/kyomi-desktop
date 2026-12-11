<script lang="ts">
  import { untrack } from "svelte";
  import { page } from "$app/state";
  import type { MediaCard } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { displayTitle, groupCards, norm, searchHaystack, type LibraryItem } from "$lib/format";
  import { JA, jaWatchStatus } from "$lib/ja";
  import HomePanels from "$lib/components/HomePanels.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import LibraryFilterPanel from "$lib/components/LibraryFilterPanel.svelte";
  import OnboardingWizard from "$lib/components/OnboardingWizard.svelte";
  import PosterCard from "$lib/components/PosterCard.svelte";
  import {
    AIRING,
    filters,
    SORTS,
    WATCH_TABS,
    watchBucket,
    type FormatFilter,
    type SortKey,
    type WatchFilter,
  } from "$lib/libraryFilters.svelte";

  const libId = $derived(page.url.searchParams.get("lib"));
  const library = $derived(libId ? app.libraries.find((l) => String(l.id) === libId) : null);

  const formatParam = $derived(page.url.searchParams.get("format"));
  const watchParam = $derived(page.url.searchParams.get("watch"));
  const SERIES_FORMATS = ["TV", "TV_SHORT", "ONA", "OVA", "SPECIAL"];
  const urlFormatOk = (c: MediaCard) =>
    formatParam === "series"
      ? SERIES_FORMATS.includes(c.format ?? "")
      : formatParam === "movie"
        ? c.format === "MOVIE"
        : true;
  const modeHead = $derived(
    formatParam === "series"
      ? JA.pages.series
      : formatParam === "movie"
        ? JA.pages.movies
        : watchParam === "planning"
          ? JA.pages.myList
          : null,
  );

  $effect(() => {
    if (watchParam === "planning") untrack(() => filters.setWatch("planning"));
  });

  const scoped = $derived(
    (library ? app.cards.filter((c) => c.libraryIds.includes(library.id)) : app.cards).filter(urlFormatOk),
  );

  const haystacks = $derived(new Map(scoped.map((c) => [c.anilistId, searchHaystack(c)])));

  const total = (c: MediaCard) => c.episodes ?? (c.format === "MOVIE" ? 1 : null);
  const progressRatio = (c: MediaCard) => {
    const denom = total(c) ?? c.ownedCount;
    return denom > 0 ? Math.min(1, c.watchedCount / denom) : 0;
  };

  const formatOk = (c: MediaCard, f: FormatFilter) => {
    if (f === "tv") return ["TV", "TV_SHORT", "ONA"].includes(c.format ?? "");
    if (f === "movie") return c.format === "MOVIE";
    if (f === "extra") return ["OVA", "SPECIAL", "ONA"].includes(c.format ?? "");
    return true;
  };
  const present = (list: MediaCard[]) => groupCards(list, app.groupSeasons);

  function countGrouped(list: MediaCard[], group: boolean): number {
    if (!group || list.length <= 1) return list.length;
    const seen = new Set<number>();
    for (let i = 0; i < list.length; i++) seen.add(list[i].franchiseId);
    return seen.size;
  }

  const baseEntries = $derived.by(() => {
    const q = norm(app.query);
    const terms = q ? q.split(" ") : [];
    return scoped.filter((c) => {
      if (terms.length) {
        const h = haystacks.get(c.anilistId) ?? "";
        if (!terms.every((t) => h.includes(t))) return false;
      }
      if (!formatOk(c, filters.format)) return false;
      return filters.matches(c);
    });
  });

  const watchCounts = $derived.by(() => {
    const group = app.groupSeasons;
    if (!group) {
      const out = { watching: 0, planning: 0, completed: 0, paused: 0, dropped: 0, all: baseEntries.length };
      for (const c of baseEntries) out[watchBucket(c)]++;
      return out;
    }
    const allIds = new Set<number>();
    const byBucket: Record<Exclude<WatchFilter, "all">, Set<number>> = {
      watching: new Set<number>(),
      planning: new Set<number>(),
      completed: new Set<number>(),
      paused: new Set<number>(),
      dropped: new Set<number>(),
    };
    for (const c of baseEntries) {
      allIds.add(c.franchiseId);
      byBucket[watchBucket(c)].add(c.franchiseId);
    }
    return {
      watching: byBucket.watching.size,
      planning: byBucket.planning.size,
      completed: byBucket.completed.size,
      paused: byBucket.paused.size,
      dropped: byBucket.dropped.size,
      all: allIds.size,
    };
  });

  $effect(() => {
    if (!filters.userPickedWatch && scoped.length > 0 && watchCounts[filters.watch] === 0) {
      if (watchCounts.watching > 0) filters.watch = "watching";
      else if (watchCounts.planning > 0) filters.watch = "planning";
      else if (watchCounts.completed > 0) filters.watch = "completed";
      else filters.watch = "all";
    }
  });

  const groupedActive = $derived.by(() =>
    present(
      filters.watch === "all"
        ? baseEntries
        : baseEntries.filter((c) => watchBucket(c) === filters.watch),
    ),
  );

  const filtered = $derived.by(() => {
    const list = [...groupedActive];
    const dir = filters.desc ? -1 : 1;
    const tie = (a: LibraryItem, b: LibraryItem) => displayTitle(a).localeCompare(displayTitle(b));
    const by: Record<SortKey, (a: LibraryItem, b: LibraryItem) => number> = {
      added: (a, b) => dir * (a.addedAt - b.addedAt) || tie(a, b),
      title: (a, b) => dir * tie(a, b),
      year: (a, b) => dir * ((a.yearEnd ?? a.seasonYear ?? 0) - (b.yearEnd ?? b.seasonYear ?? 0)) || tie(a, b),
      watched: (a, b) => dir * ((a.lastWatchedAt ?? 0) - (b.lastWatchedAt ?? 0)) || tie(a, b),
      score: (a, b) => dir * ((a.averageScore ?? 0) - (b.averageScore ?? 0)) || tie(a, b),
      progress: (a, b) => dir * (progressRatio(a) - progressRatio(b)) || tie(a, b),
    };
    return list.sort(by[filters.sort]);
  });

  const GRID_INITIAL_LIMIT = 180;
  const GRID_STEP = 120;
  let gridLimit = $state(GRID_INITIAL_LIMIT);

  $effect(() => {
    void libId;
    void formatParam;
    void app.query;
    void filters.watch;
    void filters.format;
    void filters.airing;
    void filters.sort;
    void filters.desc;
    void filters.advancedCount;
    gridLimit = GRID_INITIAL_LIMIT;
  });

  const visibleGrid = $derived(
    filtered.length > gridLimit ? filtered.slice(0, gridLimit) : filtered,
  );

  function infiniteReveal(node: HTMLElement) {
    if (typeof IntersectionObserver === "undefined") return;
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && gridLimit < filtered.length) {
          gridLimit = Math.min(filtered.length, gridLimit + GRID_STEP);
        }
      },
      { rootMargin: "420px" },
    );
    obs.observe(node);
    return {
      destroy() {
        obs.disconnect();
      },
    };
  }

  const browsing = $derived(!app.query && !filters.active && (filters.watch === "watching" || filters.watch === "all"));
  const showHome = $derived(browsing && !modeHead);

  const counts = $derived.by(() => {
    const group = app.groupSeasons;
    const panelScoped = scoped.filter(
      (c) => filters.matches(c) && (filters.watch === "all" || watchBucket(c) === filters.watch),
    );
    return {
      all: countGrouped(panelScoped, group),
      tv: countGrouped(panelScoped.filter((c) => formatOk(c, "tv")), group),
      movie: countGrouped(panelScoped.filter((c) => formatOk(c, "movie")), group),
      extra: countGrouped(panelScoped.filter((c) => formatOk(c, "extra")), group),
    };
  });

  const activeWatchLabel = $derived(
    WATCH_TABS.find((t) => t.key === filters.watch)?.label ?? "Library",
  );
  const airingLabel = $derived(AIRING.find((a) => a.key === filters.airing)?.label ?? "");
</script>

<svelte:head>
  <title>{library ? `${library.name} · Kyomi` : "Kyomi · 興味"}</title>
</svelte:head>

{#if !app.loaded}
  <div class="page top-pad">
    <div class="skeleton hero-skel"></div>
    <div class="grid">
      {#each Array(12) as _, i (i)}<div class="skeleton poster-skel"></div>{/each}
    </div>
  </div>
{:else if app.libraries.length === 0 || !app.onboardingDone}
  <OnboardingWizard />
{:else}
  {#if showHome}
    <HomePanels {scoped} />
  {/if}

  <div class="page" class:after-hero={showHome} class:top-pad={!showHome}>
    {#if modeHead}
      <header class="page-head">
        <Ja text={modeHead.ja} class="kanji-watermark" />
        <h1>{library ? `${modeHead.en} · ${library.name}` : modeHead.en}</h1>
      </header>
    {:else}
      <h1 class="sr-only">{library?.name ?? "Your anime library"}</h1>
    {/if}

    {#if app.libraries.length > 1}
      <nav class="libs" aria-label="Libraries">
        <a class="chip" class:active={!library} href="/" id="lib-all">All libraries</a>
        {#each app.libraries as lib (lib.id)}
          <a class="chip" class:active={library?.id === lib.id} href={`/?lib=${lib.id}`} id={`lib-${lib.id}`}>
            {lib.name}<span class="chip-count">{lib.mediaCount}</span>
          </a>
        {/each}
      </nav>
    {/if}

    {#if app.reviewCount > 0 && browsing}
      <a class="review-banner" href="/review" id="review-banner">
        <Icon name="alert" size={18} />
        <span>
          <strong>{app.reviewCount} folder{app.reviewCount === 1 ? "" : "s"}</strong> need match review.
        </span>
        <span class="link">Review <Icon name="chevron-right" size={14} /></span>
      </a>
    {/if}

    <section class="row" aria-labelledby={modeHead ? undefined : "library-heading"}>
      {#if !modeHead}
        <h2 class="lib-heading" id="library-heading">Your Library<Ja text={JA.rows.library} class="ja-sub" /></h2>
      {/if}
      <nav class="status-tabs" aria-label="Watch status">
        {#each WATCH_TABS as tab (tab.key)}
          {@const cnt = watchCounts[tab.key]}
          {#if tab.key === "watching" || tab.key === "planning" || tab.key === "completed" || tab.key === "all" || cnt > 0 || filters.watch === tab.key}
            <button
              class="status-tab"
              class:active={filters.watch === tab.key}
              aria-pressed={filters.watch === tab.key}
              onclick={() => filters.setWatch(tab.key as WatchFilter)}
              id={`tab-watch-${tab.key}`}
            >
              <span>{tab.label}</span>
              <Ja text={jaWatchStatus(tab.key)} class="tab-ja" />
              <span class="tab-badge">{cnt}</span>
            </button>
          {/if}
        {/each}
      </nav>

      <div class="toolbar">
        <h3 class="section-title">
          {#if app.query}
            Results for “{app.query}” · {activeWatchLabel} <span class="count">{filtered.length}</span>
          {:else}
            {library ? `${library.name} · ${activeWatchLabel}` : activeWatchLabel} <span class="count">{filtered.length}</span>
          {/if}
        </h3>
        <div class="right">
          <button
            class="btn btn-sm filter-btn"
            class:active={filters.panelOpen || filters.advancedCount > 0}
            aria-expanded={filters.panelOpen}
            onclick={() => (filters.panelOpen = !filters.panelOpen)}
            id="toggle-filters"
          >
            <Icon name="filter" size={14} />
            Filters
            {#if filters.advancedCount > 0}
              <span class="filter-badge">{filters.advancedCount}</span>
            {/if}
          </button>
          <div class="sort-group">
            <select
              class="input select"
              value={filters.sort}
              onchange={(e) => filters.setSort((e.currentTarget as HTMLSelectElement).value as SortKey)}
              id="sort-select"
              aria-label="Sort"
            >
              {#each SORTS as s (s.key)}
                <option value={s.key}>{s.label}</option>
              {/each}
            </select>
            <button
              class="btn btn-sm btn-icon sort-dir"
              onclick={() => filters.flipDirection()}
              aria-label={filters.desc ? "Sort descending" : "Sort ascending"}
              id="sort-direction"
            >
              <Icon name={filters.desc ? "arrow-down" : "arrow-up"} size={14} />
            </button>
          </div>
        </div>
      </div>

      {#if !formatParam}
        <div class="chips">
          {#each [["all", "All"], ["tv", "Series"], ["movie", "Movies"], ["extra", "OVA & Specials"]] as [k, label] (k)}
            <button
              class="chip"
              class:active={filters.format === k}
              onclick={() => (filters.format = k as FormatFilter)}
              id={`filter-format-${k}`}
            >
              {label}<span class="chip-count">{counts[k as FormatFilter]}</span>
            </button>
          {/each}
        </div>
      {/if}

      {#if filters.panelOpen}
        <LibraryFilterPanel entries={scoped} />
      {/if}

      {#if filters.advancedCount > 0}
        <div class="active-filters" aria-label="Active filters">
          {#if filters.airing !== "all"}
            <button class="active-pill" onclick={() => (filters.airing = "all")}>
              <span class="k">Status:</span> {airingLabel} <Icon name="x" size={12} />
            </button>
          {/if}
          {#each filters.genres as g (g)}
            <button class="active-pill" onclick={() => filters.toggle("genres", g)}>
              <span class="k">Genre:</span> {g} <Icon name="x" size={12} />
            </button>
          {/each}
          {#each filters.studios as s (s)}
            <button class="active-pill" onclick={() => filters.toggle("studios", s)}>
              <span class="k">Studio:</span> {s} <Icon name="x" size={12} />
            </button>
          {/each}
          {#each filters.tags as t (t)}
            <button class="active-pill" onclick={() => filters.toggle("tags", t)}>
              <span class="k">Tag:</span> {t} <Icon name="x" size={12} />
            </button>
          {/each}
          <button class="clear-link" onclick={() => filters.clearAll()}>Clear all</button>
        </div>
      {/if}

      {#if filtered.length > 0}
        <div class="grid">
          {#each visibleGrid as m, i (m.anilistId)}<PosterCard {m} index={i} />{/each}
        </div>
        {#if visibleGrid.length < filtered.length}
          <div class="grid-more" use:infiniteReveal>
            <button
              type="button"
              class="btn btn-glass btn-pill"
              onclick={() => (gridLimit = Math.min(filtered.length, gridLimit + GRID_STEP))}
            >
              Show more ({filtered.length - visibleGrid.length} remaining)
            </button>
          </div>
        {/if}
      {:else if scoped.length === 0 && app.scanning}
        <div class="empty">
          <h3>Building your library…</h3>
          <p class="muted">{app.progress?.message ?? "Scanning your folders"}</p>
        </div>
      {:else if scoped.length === 0}
        <div class="empty">
          <h3>No anime found yet</h3>
          <p class="muted">Scan your folders or browse Discover to download releases via qBittorrent.</p>
          <div class="empty-actions">
            <a class="btn" href="/discover"><Icon name="sparkles" size={15} /> Discover Anime</a>
            <button class="btn btn-primary" onclick={() => app.scan()} id="empty-rescan">
              <Icon name="refresh" size={15} /> Rescan
            </button>
          </div>
        </div>
      {:else}
        <div class="empty">
          <h3>Nothing matches</h3>
          <p class="muted">Try a different title, or clear the filters.</p>
          {#if app.query || filters.active}
            <div class="empty-actions">
              {#if app.query}
                <button class="btn" onclick={() => (app.query = "")}>Clear search</button>
              {/if}
              {#if filters.active}
                <button class="btn btn-primary" onclick={() => filters.clearAll()}>Clear filters</button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
    </section>
  </div>
{/if}

<style>
  .libs { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 18px; }
  .status-tabs { display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 18px; }
  .status-tab {
    display: inline-flex; align-items: center; gap: 7px;
    height: 34px; padding: 0 14px; border-radius: 99px; border: none;
    background: rgba(255, 255, 255, 0.04); color: var(--text-2);
    font-size: 13.5px; font-weight: 600; cursor: pointer;
  }
  .status-tab.active { background: var(--primary); color: var(--on-primary); }
  .tab-badge { font-size: 12px; font-weight: 600; color: var(--text-3); }
  .status-tab.active .tab-badge { color: color-mix(in srgb, var(--on-primary) 60%, transparent); }
  .toolbar { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-bottom: 12px; flex-wrap: wrap; }
  .toolbar .section-title { margin: 0; }
  .chips, .right { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
  .chips { margin-bottom: 18px; }
  .chip-count { font-size: 11px; font-weight: 700; color: var(--text-3); }
  .filter-btn { height: 34px; padding: 0 12px; font-size: 13px; }
  .filter-btn.active { border-color: var(--coral); color: var(--coral); }
  .filter-badge {
    display: inline-flex; align-items: center; justify-content: center;
    min-width: 18px; height: 18px; padding: 0 5px; border-radius: 999px;
    background: var(--coral); color: var(--on-coral); font-size: 11px; font-weight: 800;
  }
  .sort-group { display: inline-flex; align-items: center; gap: 4px; }
  .sort-dir { width: 34px; height: 34px; padding: 0; }
  .select { height: 34px; padding: 0 28px 0 12px; font-size: 13px; font-weight: 600; cursor: pointer; }
  .active-filters { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 20px; }
  .active-pill {
    display: inline-flex; align-items: center; gap: 6px; padding: 4px 10px;
    border-radius: 999px; border: 1.5px solid var(--coral); background: var(--coral-soft);
    color: var(--text); font-size: 12px; font-weight: 700; cursor: pointer;
  }
  .clear-link { padding: 4px 8px; border: 0; background: none; color: var(--coral); font-size: 12.5px; font-weight: 700; cursor: pointer; }
  .review-banner {
    display: flex; align-items: center; gap: 12px; padding: 12px 16px; margin-bottom: 28px;
    border-radius: var(--r-md); background: var(--surface); border: 1px solid var(--border);
    border-left: 4px solid var(--amber); color: var(--amber);
  }
  .review-banner span { color: var(--text-2); }
  .review-banner strong { color: var(--text); }
  .review-banner .link { margin-left: auto; display: inline-flex; align-items: center; gap: 2px; color: var(--amber); font-weight: 600; }
  .row { margin-bottom: 36px; }
  .page { padding-left: var(--gutter); padding-right: var(--gutter); max-width: none; }
  .page.after-hero { padding-top: 28px; }
  .page.top-pad { padding-top: calc(var(--nav-h) + var(--nav-inset) + 28px); }
  .page-head { position: relative; overflow: visible; isolation: isolate; padding: 28px 0 22px; min-height: 108px; margin-bottom: 8px; }
  .page-head h1 { position: relative; z-index: 1; font-size: clamp(32px, 3.4vw, 48px); font-weight: 800; }
  .lib-heading { font-size: 20px; font-weight: 700; margin-bottom: 14px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(158px, 1fr)); gap: 28px 18px; }
  .grid-more { display: flex; justify-content: center; padding: 28px 0 8px; }
  .empty { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 50px 20px 70px; text-align: center; color: var(--text-3); }
  .empty h3 { color: var(--text); font-size: 22px; margin-top: 6px; }
  .empty-actions { display: flex; gap: 10px; margin-top: 10px; }
  .hero-skel { height: 300px; border-radius: var(--r-xl); margin-bottom: 32px; }
  .poster-skel { aspect-ratio: 2/3; border-radius: var(--r-md); }
</style>
