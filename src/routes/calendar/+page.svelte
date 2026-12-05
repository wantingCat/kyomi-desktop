<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api, img, type SeasonalCalendar, type SeasonalItem } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { displayTitle, formatLabel, untilTime } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA, jaWeekday, jaWeekdayLong, enWeekdayShort, jaDate, jaTime, jaStatus, jaSeason } from "$lib/ja";

  const SEASONS = [
    { key: "WINTER", label: "Winter" },
    { key: "SPRING", label: "Spring" },
    { key: "SUMMER", label: "Summer" },
    { key: "FALL", label: "Fall" },
  ] as const;

  const DAYS = [
    { idx: 1, short: "Mon", name: "Monday" },
    { idx: 2, short: "Tue", name: "Tuesday" },
    { idx: 3, short: "Wed", name: "Wednesday" },
    { idx: 4, short: "Thu", name: "Thursday" },
    { idx: 5, short: "Fri", name: "Friday" },
    { idx: 6, short: "Sat", name: "Saturday" },
    { idx: 0, short: "Sun", name: "Sunday" },
  ];

  function currentSeasonYear(): { season: string; year: number } {
    const d = new Date();
    const m = d.getMonth() + 1;
    const season = m <= 3 ? "WINTER" : m <= 6 ? "SPRING" : m <= 9 ? "SUMMER" : "FALL";
    return { season, year: d.getFullYear() };
  }

  const cur = currentSeasonYear();
  let season = $state(cur.season);
  let year = $state(cur.year);
  let cal = $state<SeasonalCalendar | null>(null);
  let loading = $state(true);
  let refreshing = $state(false);
  let error = $state<string | null>(null);
  let scope = $state<"all" | "library" | "tracked">("all");
  let query = $state("");
  let nowSec = $state(Math.floor(Date.now() / 1000));
  let reqSeq = 0;

  async function load(force = false, silent = false) {
    const seq = ++reqSeq;
    if (force) refreshing = true;
    else if (!silent) loading = true;
    error = null;
    try {
      const res = await api.getSeasonalCalendar({ season, year, refresh: force });
      if (seq === reqSeq) cal = res;
    } catch (e) {
      if (seq === reqSeq) error = String(e);
    } finally {
      if (seq === reqSeq) {
        loading = false;
        refreshing = false;
      }
    }
  }

  function stepSeason(delta: number) {
    const idx = SEASONS.findIndex((s) => s.key === season);
    const next = idx + delta;
    if (next < 0) {
      season = "FALL";
      year -= 1;
    } else if (next >= SEASONS.length) {
      season = "WINTER";
      year += 1;
    } else {
      season = SEASONS[next].key;
    }
    load(false);
  }

  let prevAppVersion = app.version;
  onMount(() => {
    load(false);
    const t = setInterval(() => {
      nowSec = Math.floor(Date.now() / 1000);
    }, 30_000);
    return () => clearInterval(t);
  });

  $effect(() => {
    const v = app.version;
    if (v !== prevAppVersion) {
      prevAppVersion = v;
      untrack(() => {
        if (cal) load(false, true);
      });
    }
  });

  const filteredItems = $derived.by(() => {
    const list = cal?.items ?? [];
    const q = query.trim().toLowerCase();
    return list.filter((item) => {
      if (scope === "library" && !item.inLibrary) return false;
      if (scope === "tracked" && !item.inLibrary && item.anilistStatus !== "CURRENT" && item.anilistStatus !== "PLANNING") {
        return false;
      }
      if (q) {
        const hay = [item.titleEnglish, item.titleRomaji, item.titleNative, ...item.studios, ...item.genres]
          .filter(Boolean)
          .join(" ")
          .toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  });

  function localMinuteOfDay(unixSec: number): number {
    const d = new Date(unixSec * 1000);
    return d.getHours() * 60 + d.getMinutes();
  }

  function startOfLocalDay(d: Date): Date {
    const x = new Date(d);
    x.setHours(0, 0, 0, 0);
    return x;
  }

  const columns = $derived.by(() => {
    void nowSec;
    const t0 = startOfLocalDay(new Date());
    return Array.from({ length: 7 }, (_, k) => {
      const date = new Date(t0);
      date.setDate(t0.getDate() + k);
      const day = DAYS.find((d) => d.idx === date.getDay()) ?? DAYS[0];
      return { ...day, date, offset: k };
    });
  });

  function enShortDate(d: Date): string {
    return d.toLocaleDateString([], { month: "short", day: "numeric" });
  }

  function itemDayOfWeek(item: SeasonalItem): number | null {
    if (item.nextAiringAt) return new Date(item.nextAiringAt * 1000).getDay();
    if (item.startDate && /^\d{4}-\d{2}-\d{2}$/.test(item.startDate) && item.format !== "MOVIE") {
      const d = new Date(`${item.startDate}T12:00:00`);
      if (!isNaN(d.getTime())) return d.getDay();
    }
    return null;
  }

  const byDay = $derived.by(() => {
    const map = new Map<number, SeasonalItem[]>();
    for (const d of DAYS) map.set(d.idx, []);
    for (const item of filteredItems) {
      const day = itemDayOfWeek(item);
      if (day !== null) map.get(day)?.push(item);
    }
    for (const list of map.values()) {
      list.sort((a, b) => {
        if (a.nextAiringAt && b.nextAiringAt) {
          return localMinuteOfDay(a.nextAiringAt) - localMinuteOfDay(b.nextAiringAt);
        }
        return Number(b.inLibrary) - Number(a.inLibrary);
      });
    }
    return map;
  });

  const inLibraryCount = $derived((cal?.items ?? []).filter((i) => i.inLibrary).length);
  const trackedCount = $derived(
    (cal?.items ?? []).filter((i) => i.inLibrary || i.anilistStatus === "CURRENT" || i.anilistStatus === "PLANNING").length,
  );
  const timezoneName = Intl.DateTimeFormat().resolvedOptions().timeZone || "Local time";
</script>

<svelte:head>
  <title>Seasonal Calendar · Kyomi</title>
</svelte:head>

<div class="page cal-page">
  <header class="cal-head">
    <Ja text={JA.pages.calendar.ja} class="kanji-watermark" />
    <div class="title-block">
      <div class="kicker-row">
        <span class="badge badge-accent"><Icon name="calendar" size={11} /> Broadcast Schedule</span>
        <span class="tz tn-label">{timezoneName}</span>
      </div>
      <h1>Seasonal Airing Calendar <Ja text={JA.pages.calendar.ja} class="ja-sub" /></h1>
      <p class="muted">Weekly broadcast schedule in your local timezone, with live countdowns and 1-click RSS subscription setup.</p>
    </div>

    <div class="controls">
      <div class="season-picker">
        <button class="btn btn-ghost btn-sm btn-icon" onclick={() => stepSeason(-1)} aria-label="Previous season">
          <Icon name="arrow-left" size={15} />
        </button>
        <div class="season-tabs">
          {#each SEASONS as s (s.key)}
            <button class="s-tab" class:active={season === s.key} onclick={() => { season = s.key; load(false); }}>
              {s.label}<Ja text={jaSeason(s.key)} class="s-tab-ja" />
            </button>
          {/each}
        </div>
        <span class="year-label">{year}</span>
        <button class="btn btn-ghost btn-sm btn-icon" onclick={() => stepSeason(1)} aria-label="Next season">
          <Icon name="chevron-right" size={16} />
        </button>
      </div>
      <button class="btn btn-sm" onclick={() => load(true)} disabled={refreshing || loading}>
        <Icon name="refresh" size={14} /> Refresh
      </button>
    </div>
  </header>

  <div class="subbar">
    <div class="chips">
      <button class="chip" class:active={scope === "all"} onclick={() => (scope = "all")}>
        All seasonal <span class="chip-count">{cal?.items.length ?? 0}</span>
      </button>
      <button class="chip" class:active={scope === "library"} onclick={() => (scope = "library")}>
        In my library <span class="chip-count">{inLibraryCount}</span>
      </button>
      <button class="chip" class:active={scope === "tracked"} onclick={() => (scope = "tracked")}>
        Library &amp; AniList <span class="chip-count">{trackedCount}</span>
      </button>
    </div>

    <label class="cal-search">
      <Icon name="search" size={14} />
      <input class="input" bind:value={query} placeholder={app.japaneseAccents ? JA.placeholders.calendarFilter : "Filter calendar…"} />
    </label>
  </div>

  {#if error}
    <div class="notice danger"><Icon name="alert" size={16} /> <span>{error}</span></div>
  {/if}

  {#if loading}
    <div class="week-grid">
      {#each columns as d (d.idx)}
        <div class="day-col"><div class="skeleton item-skel"></div><div class="skeleton item-skel"></div></div>
      {/each}
    </div>
  {:else}
    <section class="week-grid">
      {#each columns as d (d.idx)}
        {@const items = byDay.get(d.idx) ?? []}
        {@const isToday = d.offset === 0}
        <div class="day-col" class:today={isToday}>
          <header class="day-head">
            <h3 class="day-mark" title={`${jaWeekdayLong(d.idx)} · ${d.name}`}>
              <Ja text={jaWeekday(d.idx)} label={d.name} essential class="day-kanji" />
              <span class="tn-label day-en ja-deco" aria-hidden="true">{enWeekdayShort(d.idx)}</span>
            </h3>
            <div class="day-meta">
              <Ja text={jaDate(d.date)} label={enShortDate(d.date)} essential class="day-date" />
            </div>
            {#if isToday}
              <span class="today-chip"><Ja text={JA.states.today} label="Today" essential /></span>
            {:else}
              <span class="day-count">{items.length}</span>
            {/if}
          </header>

          <div class="day-list">
            {#each items as item (item.anilistId)}
              {@const cover = img(item.coverPath, item.coverUrl)}
              {@const countdown = item.nextAiringAt ? untilTime(item.nextAiringAt) : null}
              <a class="cal-item" class:owned={item.inLibrary} href={`/anime/${item.linkId}`}>
                <div class="thumb">
                  {#if cover}<img src={cover} alt="" loading="lazy" />{/if}
                  {#if item.nextAiringAt}
                    <span class="time-pill">{jaTime(new Date(item.nextAiringAt * 1000))}</span>
                  {/if}
                </div>
                <div class="body">
                  <div class="top-badges">
                    {#if item.inLibrary}<span class="badge badge-ok">Library</span>{/if}
                    {#if item.nextAiringEpisode && countdown}
                      <span class="countdown">Ep {item.nextAiringEpisode} in {countdown}</span>
                    {/if}
                  </div>
                  <h4 title={displayTitle(item)}>{displayTitle(item)}</h4>
                  <p class="sub faint">
                    {[formatLabel(item.format), item.studios[0]].filter(Boolean).join(" · ")}
                  </p>
                </div>
              </a>
            {:else}
              <p class="no-airing faint">No broadcasts</p>
            {/each}
          </div>
        </div>
      {/each}
    </section>
  {/if}
</div>

<style>
  .cal-page { padding-top: calc(var(--nav-h) + var(--nav-inset) + 24px); }
  .cal-head { position: relative; overflow: hidden; isolation: isolate; display: flex; align-items: flex-end; justify-content: space-between; gap: 20px; flex-wrap: wrap; margin: 0 0 26px; padding-top: 12px; }
  .title-block, .controls { position: relative; z-index: 1; }
  .kicker-row { display: flex; align-items: center; gap: 10px; margin-bottom: 8px; }
  .cal-head h1 { font-size: 34px; font-weight: 700; }
  .controls { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .season-picker { display: inline-flex; align-items: center; gap: 6px; padding: 4px 6px; border-radius: var(--r-pill); background: var(--surface); }
  .season-tabs { display: inline-flex; gap: 3px; }
  .s-tab { display: inline-flex; align-items: baseline; gap: 5px; padding: 5px 12px; border-radius: var(--r-pill); border: 0; background: transparent; color: var(--text-2); font-size: 13px; font-weight: 600; cursor: pointer; }
  .s-tab.active { background: var(--primary); color: var(--on-primary); }
  .year-label { font-size: 14px; font-weight: 700; padding: 0 6px; }
  .subbar { display: flex; align-items: center; justify-content: space-between; gap: 14px; flex-wrap: wrap; margin-bottom: 22px; }
  .chips { display: flex; gap: 8px; flex-wrap: wrap; }
  .cal-search { position: relative; display: flex; align-items: center; width: min(320px, 100%); }
  .cal-search > :global(svg) { position: absolute; left: 12px; color: var(--text-2); }
  .cal-search .input { width: 100%; height: 36px; padding-left: 34px; border: 0; border-radius: var(--r-pill); background: var(--surface); }
  .week-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px; align-items: start; }
  @media (min-width: 1280px) { .week-grid { grid-template-columns: repeat(7, minmax(0, 1fr)); } }
  .day-col { padding: 12px; display: flex; flex-direction: column; gap: 10px; border-radius: var(--r-md); background: var(--surface); }
  .day-col.today { background: color-mix(in srgb, var(--neon-violet) 8%, var(--surface)); box-shadow: 0 0 0 1px rgba(167, 139, 250, 0.45), var(--neon-glow); }
  .day-head { display: flex; align-items: center; gap: 10px; padding-bottom: 10px; border-bottom: 1px solid var(--line); }
  .day-mark { display: flex; flex-direction: column; align-items: center; min-width: 36px; margin: 0; }
  .day-mark :global(.day-kanji) { font-size: 26px; font-weight: 700; }
  .day-en { font-size: 9.5px; }
  .day-meta { flex: 1; font-size: 12.5px; color: var(--text-2); }
  .today-chip { padding: 2px 8px; border-radius: var(--r-pill); background: var(--coral); color: var(--on-coral); font-size: 11px; font-weight: 800; }
  .day-count { font-size: 12px; color: var(--text-3); font-weight: 700; }
  .day-list { display: flex; flex-direction: column; gap: 8px; }
  .cal-item { display: flex; gap: 8px; padding: 7px; border-radius: var(--r-sm); background: var(--surface-2); transition: background 140ms; }
  .cal-item:hover { background: var(--surface-3); }
  .cal-item.owned { border-left: 2px solid var(--ok); }
  .thumb { position: relative; width: 44px; height: 64px; border-radius: 6px; overflow: hidden; background: var(--surface-3); flex-shrink: 0; }
  .thumb img { width: 100%; height: 100%; object-fit: cover; }
  .time-pill { position: absolute; bottom: 2px; left: 2px; right: 2px; font-size: 9px; font-weight: 800; text-align: center; background: rgba(8, 9, 16, 0.85); border-radius: 3px; }
  .body { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .top-badges { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
  .countdown { font-size: 10.5px; color: var(--coral-hi); font-weight: 700; }
  h4 { font-size: 12.5px; font-weight: 600; line-height: 1.25; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .sub { font-size: 11px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .item-skel { height: 74px; border-radius: var(--r-sm); }
  .no-airing { font-size: 12px; text-align: center; padding: 14px 0; }
</style>
