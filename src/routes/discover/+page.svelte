<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { api, img, type PersonSearchResult, type SeasonalItem } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { displayTitle, formatLabel, seasonLabel, statusLabel, untilTime } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import PersonModal from "$lib/components/PersonModal.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA, jaFormat, jaGenre, jaSeason, jaStatus } from "$lib/ja";

  function jaSuffix(ja: string): string {
    return app.japaneseAccents && ja ? ` · ${ja}` : "";
  }

  const GENRES = [
    "Action", "Adventure", "Comedy", "Drama", "Ecchi", "Fantasy", "Horror",
    "Mahou Shoujo", "Mecha", "Music", "Mystery", "Psychological", "Romance",
    "Sci-Fi", "Slice of Life", "Sports", "Supernatural", "Thriller",
  ];

  const POPULAR_SEIYUU = [
    "Atsumi Tanezaki", "Kana Hanazawa", "Aoi Yuuki", "Saori Hayami",
    "Rie Takahashi", "Kenjiro Tsuda", "Yuichi Nakamura", "Mamoru Miyano",
    "Takahiro Sakurai", "Hiroshi Kamiya", "Megumi Ogata", "Maaya Sakamoto",
  ];

  let tab = $state<"anime" | "people">("anime");
  let search = $state("");
  let genre = $state("");
  let format = $state("");
  let status = $state("");
  let season = $state("");
  let year = $state<string>("");
  let sort = $state("TRENDING_DESC");
  let pageNum = $state(1);

  let items = $state<SeasonalItem[]>([]);
  let loading = $state(true);
  let loadingMore = $state(false);
  let hasMore = $state(true);
  let error = $state<string | null>(null);
  let heroIdx = $state(0);
  let sentinelEl = $state<HTMLDivElement | undefined>(undefined);

  let peopleQuery = $state("");
  let peopleResults = $state<PersonSearchResult[]>([]);
  let peopleLoading = $state(false);
  let selectedPerson = $state<{ id: number; name: string } | null>(null);
  let catalogReqSeq = 0;
  let peopleReqSeq = 0;

  const heroItems = $derived(items.slice(0, 6));
  const hero = $derived(heroItems[heroIdx] ?? null);

  async function fetchCatalog(reset = true) {
    if (reset) {
      loading = true;
      loadingMore = false;
      pageNum = 1;
      hasMore = true;
      heroIdx = 0;
    } else {
      if (loadingMore || !hasMore) return;
      loadingMore = true;
    }
    const seq = ++catalogReqSeq;
    const reqPage = pageNum;
    error = null;
    try {
      const res = await api.browseCatalog({
        search: search.trim() || null,
        genre: genre || null,
        format: format || null,
        status: status || null,
        season: season || null,
        year: year ? Number(year) : null,
        sort: search.trim() && sort === "TRENDING_DESC" ? "SEARCH_MATCH" : sort,
        page: reqPage,
      });
      if (seq !== catalogReqSeq) return;
      if (res.length < 18) hasMore = false;
      if (reset) {
        items = res;
      } else {
        const seen = new Set(items.map((x) => x.anilistId));
        const added = res.filter((x) => !seen.has(x.anilistId));
        if (added.length === 0) hasMore = false;
        else items = [...items, ...added];
      }
    } catch (e) {
      if (seq === catalogReqSeq) error = String(e);
    } finally {
      if (seq === catalogReqSeq) {
        loading = false;
        loadingMore = false;
      }
    }
  }

  $effect(() => {
    const el = sentinelEl;
    if (!el || tab !== "anime") return;
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries[0]?.isIntersecting && !loading && !loadingMore && hasMore && !error) {
          pageNum += 1;
          fetchCatalog(false);
        }
      },
      { rootMargin: "480px 0px" },
    );
    obs.observe(el);
    return () => obs.disconnect();
  });

  async function runPeopleSearch(q: string) {
    peopleQuery = q;
    const seq = ++peopleReqSeq;
    if (!q.trim()) {
      peopleResults = [];
      peopleLoading = false;
      return;
    }
    peopleLoading = true;
    try {
      const res = await api.searchPeople(q);
      if (seq === peopleReqSeq) peopleResults = res;
    } catch (e) {
      if (seq === peopleReqSeq) app.toast(String(e), "error", 5000);
    } finally {
      if (seq === peopleReqSeq) peopleLoading = false;
    }
  }

  function openDownloadFor(item: SeasonalItem, ev: MouseEvent) {
    ev.preventDefault();
    ev.stopPropagation();
    app.openDownloadModal({
      anilistId: item.anilistId,
      title: displayTitle(item),
      episodeNumber: null,
      epKey: null,
    });
  }

  function resetFilters() {
    search = "";
    genre = "";
    format = "";
    status = "";
    season = "";
    year = "";
    sort = "TRENDING_DESC";
    fetchCatalog(true);
  }

  onMount(() => {
    fetchCatalog(true);
  });
</script>

<svelte:head>
  <title>Discover · Kyomi</title>
</svelte:head>

<div class="page discover-page">
  <header class="disc-head">
    <Ja text={JA.pages.discover.ja} class="kanji-watermark" />
    <div class="title-block">
      <h1>Discover Anime <Ja text={JA.pages.discover.ja} class="ja-sub" /></h1>
      <p class="muted">
        Browse the entire AniList catalog, filter by genre or seiyuu, and queue SeaDex-recommended releases directly into your local folders via qBittorrent.
      </p>
    </div>
    <div class="tab-switch">
      <button class="tab-btn" class:active={tab === "anime"} onclick={() => (tab = "anime")}>
        <Icon name="library" size={15} /> Anime Catalog
      </button>
      <button
        class="tab-btn"
        class:active={tab === "people"}
        onclick={() => {
          tab = "people";
          if (!peopleQuery && peopleResults.length === 0) runPeopleSearch("Atsumi Tanezaki");
        }}
      >
        <Icon name="user" size={15} /> Voice Actors &amp; Staff
      </button>
    </div>
  </header>

  {#if tab === "anime"}
    {#if hero && !search.trim() && !genre && !format && !status && !season && !year}
      <section class="hero-card">
        {#if hero.bannerUrl || hero.coverUrl}
          <img class="hero-bg" src={hero.bannerUrl ?? hero.coverUrl} alt="" class:blur={!hero.bannerUrl} />
        {/if}
        <div class="hero-shade"></div>
        <div class="hero-content">
          <div class="hero-badges">
            <span class="badge badge-accent">#{heroIdx + 1} Trending</span>
            {#if hero.format}<span class="badge">{formatLabel(hero.format)}</span>{/if}
            {#if hero.seasonYear}<span class="badge">{seasonLabel(hero.season, hero.seasonYear)}</span>{/if}
            {#if hero.averageScore}<span class="badge"><Icon name="star" size={11} fill /> {hero.averageScore}%</span>{/if}
            {#if hero.nextAiringEpisode && hero.nextAiringAt}
              <span class="badge badge-ok">Ep {hero.nextAiringEpisode} in {untilTime(hero.nextAiringAt)}</span>
            {/if}
          </div>
          {#if hero.titleNative && hero.titleNative !== displayTitle(hero)}
            <Ja text={hero.titleNative} block class="hero-native neon-text" />
          {/if}
          <h2>{displayTitle(hero)}</h2>
          <div class="hero-actions">
            <button
              class="btn btn-cta"
              onclick={() =>
                app.openDownloadModal({
                  anilistId: hero.anilistId,
                  title: displayTitle(hero),
                  episodeNumber: null,
                  epKey: null,
                })}
            >
              <Icon name="download" size={15} /> Download Releases
            </button>
            <button class="btn btn-glass" onclick={() => goto(`/anime/${hero.anilistId}`)}>
              View Details
            </button>
          </div>
        </div>
        {#if heroItems.length > 1}
          <div class="hero-dots">
            {#each heroItems as _, i (i)}
              <button class="dot" class:active={heroIdx === i} onclick={() => (heroIdx = i)} aria-label={`Slide ${i + 1}`}></button>
            {/each}
          </div>
        {/if}
      </section>
    {/if}

    <section class="filters-bar">
      <form
        class="search-form"
        onsubmit={(e) => {
          e.preventDefault();
          fetchCatalog(true);
        }}
      >
        <div class="search-box">
          <Icon name="search" size={15} />
          <input
            class="input"
            type="search"
            placeholder={app.japaneseAccents ? JA.placeholders.discover : "Search any anime on AniList…"}
            bind:value={search}
          />
        </div>
        <button class="btn btn-primary btn-sm" type="submit">Search</button>
      </form>

      <div class="filter-row">
        <select class="input select" bind:value={sort} onchange={() => fetchCatalog(true)} aria-label="Sort by">
          <option value="TRENDING_DESC">Trending Now</option>
          <option value="POPULARITY_DESC">Most Popular</option>
          <option value="SCORE_DESC">Highest Rated</option>
          <option value="FAVOURITES_DESC">Most Favorited</option>
          <option value="START_DATE_DESC">Newest Releases</option>
        </select>

        <select class="input select" bind:value={genre} onchange={() => fetchCatalog(true)} aria-label="Genre">
          <option value="">All Genres</option>
          {#each GENRES as g (g)}
            <option value={g}>{g}{jaSuffix(jaGenre(g))}</option>
          {/each}
        </select>

        <select class="input select" bind:value={format} onchange={() => fetchCatalog(true)} aria-label="Format">
          <option value="">All Formats</option>
          <option value="TV">TV Series</option>
          <option value="MOVIE">Movie{jaSuffix(jaFormat("MOVIE"))}</option>
          <option value="ONA">ONA</option>
          <option value="OVA">OVA</option>
          <option value="SPECIAL">Special</option>
        </select>

        <select class="input select" bind:value={status} onchange={() => fetchCatalog(true)} aria-label="Airing status">
          <option value="">Any Status</option>
          <option value="RELEASING">Airing Now{jaSuffix(jaStatus("RELEASING"))}</option>
          <option value="FINISHED">Finished{jaSuffix(jaStatus("FINISHED"))}</option>
          <option value="NOT_YET_RELEASED">Upcoming{jaSuffix(jaStatus("NOT_YET_RELEASED"))}</option>
        </select>

        <select class="input select" bind:value={season} onchange={() => fetchCatalog(true)} aria-label="Season">
          <option value="">Any Season</option>
          <option value="WINTER">Winter{jaSuffix(jaSeason("WINTER"))}</option>
          <option value="SPRING">Spring{jaSuffix(jaSeason("SPRING"))}</option>
          <option value="SUMMER">Summer{jaSuffix(jaSeason("SUMMER"))}</option>
          <option value="FALL">Fall{jaSuffix(jaSeason("FALL"))}</option>
        </select>

        <input class="input year-input" type="number" min="1960" max="2030" placeholder="Year" bind:value={year} onchange={() => fetchCatalog(true)} />

        {#if search || genre || format || status || season || year || sort !== "TRENDING_DESC"}
          <button class="btn btn-ghost btn-sm" onclick={resetFilters}>
            <Icon name="x" size={13} /> Reset
          </button>
        {/if}
      </div>
    </section>

    {#if error}
      <div class="notice danger">
        <Icon name="alert" size={16} />
        <span>{error}</span>
      </div>
    {/if}

    {#if loading}
      <div class="catalog-grid">
        {#each Array(12) as _, i (i)}<div class="skeleton card-skel"></div>{/each}
      </div>
    {:else if items.length === 0}
      <div class="empty-box">
        <strong>No anime matched those filters.</strong>
        <button class="btn btn-sm" onclick={resetFilters}>Clear filters</button>
      </div>
    {:else}
      <div class="catalog-grid">
        {#each items as item (item.anilistId)}
          {@const cover = img(item.coverPath, item.coverUrl)}
          <a class="disc-card" href={`/anime/${item.anilistId}`}>
            <div class="disc-poster">
              {#if cover}<img src={cover} alt={displayTitle(item)} loading="lazy" />{/if}
              <div class="top-badges">
                {#if item.averageScore}
                  <span class="badge"><Icon name="star" size={10} fill /> {item.averageScore}%</span>
                {/if}
                {#if item.ownedCount > 0}
                  <span class="badge badge-ok">Local · {item.ownedCount}</span>
                {:else if item.inLibrary}
                  <span class="badge badge-accent">Subscribed</span>
                {/if}
              </div>
              <button
                class="quick-dl-btn"
                onclick={(e) => openDownloadFor(item, e)}
                title="Search releases & download via qBittorrent"
                aria-label={`Download ${displayTitle(item)}`}
              >
                <Icon name="download" size={14} stroke={2.4} />
              </button>
            </div>
            <div class="disc-body">
              <strong class="disc-title" title={displayTitle(item)}>{displayTitle(item)}</strong>
              {#if item.titleNative && item.titleNative !== displayTitle(item)}
                <Ja text={item.titleNative} block class="disc-native" />
              {/if}
              <span class="disc-sub faint">
                {[formatLabel(item.format), item.seasonYear, statusLabel(item.status)].filter(Boolean).join(" · ")}
              </span>
            </div>
          </a>
        {/each}
      </div>

      <div class="load-more-row" bind:this={sentinelEl}>
        {#if loadingMore}
          <span class="loading-more-pill"><span class="spinner"></span> Loading more anime…</span>
        {/if}
      </div>
    {/if}
  {:else}
    <section class="filters-bar">
      <form
        class="search-form"
        onsubmit={(e) => {
          e.preventDefault();
          runPeopleSearch(peopleQuery);
        }}
      >
        <div class="search-box">
          <Icon name="search" size={15} />
          <input
            class="input"
            type="search"
            placeholder="Search any Voice Actor (Seiyuu), Director, Composer, or Creator…"
            bind:value={peopleQuery}
          />
        </div>
        <button class="btn btn-primary btn-sm" type="submit" disabled={peopleLoading}>
          Search People
        </button>
      </form>

      <div class="seiyuu-chips">
        <span class="faint">Popular Seiyuu:</span>
        {#each POPULAR_SEIYUU as name (name)}
          <button
            class="chip"
            class:active={peopleQuery.toLowerCase() === name.toLowerCase()}
            onclick={() => runPeopleSearch(name)}
          >
            {name}
          </button>
        {/each}
      </div>
    </section>

    {#if peopleLoading}
      <div class="people-grid">
        {#each Array(8) as _, i (i)}<div class="skeleton person-skel"></div>{/each}
      </div>
    {:else}
      <div class="people-grid">
        {#each peopleResults as p (p.staffId)}
          <button class="person-card" onclick={() => (selectedPerson = { id: p.staffId, name: p.nameFull })}>
            <div class="person-avatar">
              {#if p.imageUrl}<img src={p.imageUrl} alt={p.nameFull} loading="lazy" />{/if}
            </div>
            <div class="person-info">
              <strong>{p.nameFull}</strong>
              {#if p.nameNative}<span class="jp person-native" lang="ja">{p.nameNative}</span>{/if}
              {#if p.occupations.length > 0}
                <div class="occ-badges">
                  {#each p.occupations.slice(0, 2) as occ (occ)}
                    <span class="badge">{occ}</span>
                  {/each}
                </div>
              {/if}
            </div>
          </button>
        {/each}
      </div>
    {/if}
  {/if}
</div>

{#if selectedPerson}
  <PersonModal
    staffId={selectedPerson.id}
    initialName={selectedPerson.name}
    onclose={() => (selectedPerson = null)}
  />
{/if}

<style>
  .discover-page { display: flex; flex-direction: column; gap: 20px; padding-bottom: 48px; padding-top: calc(var(--nav-h) + var(--nav-inset) + 24px); }
  .disc-head { position: relative; overflow: visible; isolation: isolate; padding: 14px 0 12px; min-height: 100px; display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; flex-wrap: wrap; }
  .title-block, .tab-switch { position: relative; z-index: 1; }
  .title-block h1 { font-size: 34px; font-weight: 700; }
  .tab-switch { display: inline-flex; gap: 4px; padding: 4px; background: var(--surface); border-radius: var(--r-pill); }
  .tab-btn { display: inline-flex; align-items: center; gap: 7px; padding: 7px 14px; border-radius: var(--r-pill); border: 0; background: transparent; color: var(--text-2); font-size: 13.5px; font-weight: 600; cursor: pointer; }
  .tab-btn.active { background: var(--primary); color: var(--on-primary); }
  .hero-card { position: relative; min-height: 280px; border-radius: var(--r-xl); overflow: hidden; display: flex; align-items: flex-end; padding: 26px; background: var(--surface); box-shadow: var(--sticker-lg); }
  .hero-bg { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: center 25%; }
  .hero-bg.blur { filter: blur(22px) brightness(0.7); transform: scale(1.15); }
  .hero-shade { position: absolute; inset: 0; background: linear-gradient(90deg, rgba(11, 13, 20, 0.92) 0%, rgba(11, 13, 20, 0.4) 100%); }
  .hero-content { position: relative; z-index: 2; max-width: 620px; display: flex; flex-direction: column; gap: 10px; }
  .hero-badges { display: flex; flex-wrap: wrap; gap: 6px; }
  .hero-content h2 { font-size: 30px; font-weight: 800; line-height: 1.1; }
  .hero-actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 4px; }
  .hero-dots { position: absolute; z-index: 2; right: 22px; bottom: 22px; display: flex; gap: 6px; }
  .dot { width: 10px; height: 10px; border-radius: 999px; border: 0; background: rgba(255, 255, 255, 0.28); cursor: pointer; }
  .dot.active { width: 24px; background: var(--neon); }
  .filters-bar { display: flex; flex-direction: column; gap: 12px; padding: 14px; border-radius: var(--r-md); background: var(--surface); }
  .search-form { display: flex; gap: 10px; }
  .search-box { flex: 1; display: flex; align-items: center; gap: 8px; padding: 0 14px; border-radius: var(--r-pill); background: var(--surface-2); color: var(--text-2); }
  .search-box .input { border: 0; background: transparent; padding: 0; width: 100%; box-shadow: none; }
  .filter-row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .year-input { width: 96px; }
  .seiyuu-chips { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .catalog-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(168px, 1fr)); gap: 22px 16px; }
  .card-skel { aspect-ratio: 2/3; border-radius: var(--r-md); }
  .disc-card { display: flex; flex-direction: column; gap: 8px; min-width: 0; }
  .disc-poster { position: relative; aspect-ratio: 2/3; border-radius: var(--r-md); overflow: hidden; background: var(--surface-2); box-shadow: var(--shadow-sm); transition: transform 180ms; }
  .disc-card:hover .disc-poster { transform: translateY(-4px); }
  .disc-poster img { width: 100%; height: 100%; object-fit: cover; }
  .top-badges { position: absolute; top: 8px; left: 8px; right: 8px; display: flex; flex-wrap: wrap; gap: 5px; }
  .quick-dl-btn {
    position: absolute; right: 8px; bottom: 8px;
    width: 32px; height: 32px; border-radius: 50%; border: 1px solid var(--glass-hairline);
    background: rgba(18, 20, 31, 0.88); color: var(--text);
    display: grid; place-items: center; cursor: pointer;
  }
  .quick-dl-btn:hover { background: var(--coral); color: var(--on-coral); }
  .disc-body { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .disc-title { font-size: 13.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .disc-body :global(.disc-native) { font-size: 11.5px; color: var(--text-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .disc-sub { font-size: 12px; }
  .load-more-row { display: flex; justify-content: center; padding: 20px 0; }
  .loading-more-pill { display: inline-flex; align-items: center; gap: 8px; font-size: 13px; color: var(--text-2); }
  .empty-box { padding: 40px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 10px; }
  .people-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 12px; }
  .person-skel { height: 84px; border-radius: var(--r-md); }
  .person-card { display: flex; align-items: center; gap: 12px; padding: 12px; border-radius: var(--r-md); background: var(--surface); border: 1px solid var(--line); cursor: pointer; text-align: left; }
  .person-avatar { width: 56px; height: 56px; border-radius: 50%; overflow: hidden; background: var(--surface-2); flex-shrink: 0; }
  .person-avatar img { width: 100%; height: 100%; object-fit: cover; }
  .person-info { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .person-native { font-size: 12px; color: var(--text-2); }
  .occ-badges { display: flex; gap: 4px; flex-wrap: wrap; }
</style>
