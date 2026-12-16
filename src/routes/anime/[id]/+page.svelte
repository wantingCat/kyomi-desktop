<script lang="ts">
  import AnimeSidebar from "./AnimeSidebar.svelte";
  import AnimeExtras from "./AnimeExtras.svelte";
  import AnimeCredits from "./AnimeCredits.svelte";
  import SeasonTabs from "./SeasonTabs.svelte";
  import AniListTracker from "./AniListTracker.svelte";
  import { untrack } from "svelte";
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import {
    api,
    img,
    type DeleteScope,
    type EpisodeRow,
    type LinkedSubtitle,
    type MediaDetail,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import {
    cleanDescription,
    clock,
    displayTitle,
    episodeProgressPct,
    epTitle,
    formatBytes,
    formatDate,
    formatLabel,
    formatSpeed,
    seasonLabel,
    statusLabel,
    untilTime,
  } from "$lib/format";
  import {
    computeNextUp,
    getCachedMediaDetail,
    setCachedMediaDetail,
  } from "$lib/mediaDetail.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import FixMatchDialog from "$lib/components/FixMatchDialog.svelte";
  import TrackPrefsDialog from "$lib/components/TrackPrefsDialog.svelte";
  import JimakuDialog from "$lib/components/JimakuDialog.svelte";
  import SubtitleMatcherDialog from "$lib/components/SubtitleMatcherDialog.svelte";
  import PersonModal from "$lib/components/PersonModal.svelte";
  import ShowStorageModal from "$lib/components/ShowStorageModal.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import KyomiLogo from "$lib/components/KyomiLogo.svelte";
  import { JA, jaEpisode, jaFormat, jaSeason, jaStatus, japaneseTitle } from "$lib/ja";

  const JA_SYNOPSIS = "あらすじ";
  const JA_SPECIALS = "特別編";

  const id = $derived(Number(page.params.id));
  let d = $state<MediaDetail | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let showFix = $state(false);
  let moreOpen = $state(false);
  let storageModal = $state<{ scope?: DeleteScope | null; label?: string | null } | null>(null);
  let showProtected = $state(false);

  // Episodes that have Japanese subtitles on Jimaku (cached by backend for 10 min).
  let jimakuEps = $state<Set<number>>(new Set());
  let jimakuPack = $state(false);
  let jimakuFor = 0;
  $effect(() => {
    const aid = d?.anilistId;
    if (!aid || !app.jimakuApiKey || jimakuFor === aid) return;
    jimakuFor = aid;
    jimakuEps = new Set();
    jimakuPack = false;
    api
      .jimakuSearch(aid, null)
      .then((res) => {
        if (jimakuFor !== aid || !res.configured) return;
        const eps = new Set<number>();
        let pack = false;
        for (const f of res.files) {
          if (f.isRar) continue;
          if (f.detectedEpisode != null) eps.add(f.detectedEpisode);
          else if (f.isArchive) pack = true;
        }
        jimakuEps = eps;
        jimakuPack = pack;
      })
      .catch(() => {});
  });

  let showTracks = $state(false);
  let showMatcher = $state(false);
  let jimakuTarget = $state<{ epKey: string | null; epNumber: number | null } | null>(null);
  let selectedPerson = $state<{ id: number; name: string } | null>(null);
  let retimingSubId = $state<number | null>(null);
  let showAllChars = $state(false);
  let synopsisOpen = $state(false);
  let refreshing = $state(false);
  let expanded = $state<Set<string>>(new Set());
  let epRangeIdx = $state<number | null>(null);
  let showAllEpisodes = $state(false);
  let reqSeq = 0;

  const EP_WINDOW_THRESHOLD = 120;
  const EP_PAGE_SIZE = 100;

  function buildOptimisticDetail(target: number): MediaDetail | null {
    const cached = getCachedMediaDetail(target);
    if (cached) return cached;
    const card = app.cards.find((c) => c.anilistId === target);
    if (!card) return null;
    const rawCount = Math.max(card.episodes ?? (card.format === "MOVIE" ? 1 : 12), card.watchedCount ?? 0);
    const epCount = Math.min(rawCount, 24);
    const episodeList: EpisodeRow[] = [];
    for (let n = 1; n <= epCount; n++) {
      episodeList.push({
        epKey: String(n),
        number: n,
        isSpecial: false,
        titleEn: null,
        titleJa: null,
        titleRomaji: null,
        overview: null,
        airDate: null,
        runtime: null,
        thumbUrl: null,
        thumbPath: null,
        filler: false,
        recap: false,
        files: [],
        watchedAt: n <= card.watchedCount ? 1 : null,
        subtitles: [],
        progressPos: null,
        progressDur: null,
      });
    }
    return {
      anilistId: card.anilistId,
      idMal: null,
      titleRomaji: card.titleRomaji,
      titleEnglish: card.titleEnglish,
      titleNative: card.titleNative,
      synonyms: card.synonyms,
      format: card.format,
      status: card.status,
      episodes: card.episodes,
      duration: null,
      season: card.season,
      seasonYear: card.seasonYear,
      startDate: null,
      endDate: null,
      description: card.description,
      genres: card.genres,
      tags: card.tags,
      studios: card.studios,
      coverUrl: card.coverUrl,
      coverPath: card.coverPath,
      coverColor: card.coverColor,
      bannerUrl: card.bannerUrl,
      bannerPath: card.bannerPath,
      logoUrl: card.logoUrl,
      logoPath: card.logoPath,
      averageScore: card.averageScore,
      nextAiringEpisode: null,
      nextAiringAt: null,
      episodesSource: null,
      episodeList,
      relations: [],
      extras: [],
      otherFiles: [],
      groups: [],
      franchise: [],
      trackPref: null,
      anilistStatus: card.anilistStatus,
      anilistProgress: card.watchedCount || null,
      anilistScore: null,
      characters: [],
      staff: [],
      rssSubscription: null,
    };
  }

  async function load(target: number) {
    const seq = ++reqSeq;
    if (!d || d.anilistId !== target) {
      const optimistic = buildOptimisticDetail(target);
      if (optimistic) {
        d = optimistic;
        loading = false;
        error = null;
      } else {
        loading = true;
        error = null;
      }
    }
    try {
      const res = await api.getMediaDetail(target);
      setCachedMediaDetail(res);
      if (seq === reqSeq && target === id) {
        d = res;
        error = null;
        void api
          .getShowStorage(target)
          .then((st) => {
            if (seq === reqSeq && target === id) showProtected = st.protected;
          })
          .catch(() => {});
      }
    } catch (e) {
      if (seq === reqSeq && target === id && !d) {
        error = String(e);
      }
    } finally {
      if (seq === reqSeq && target === id) {
        loading = false;
      }
    }
  }

  $effect(() => {
    void app.version;
    const targetId = id;
    untrack(() => {
      void load(targetId);
    });
  });

  let logoFailed = $state(false);

  $effect(() => {
    void id;
    synopsisOpen = false;
    showAllChars = false;
    expanded = new Set();
    epRangeIdx = null;
    showAllEpisodes = false;
    logoFailed = false;
  });

  const regular = $derived(d?.episodeList.filter((e) => !e.isSpecial) ?? []);
  const specials = $derived(d?.episodeList.filter((e) => e.isSpecial) ?? []);
  const owned = $derived(regular.filter((e) => e.files.length > 0).length);
  const localTotalBytes = $derived.by(() => {
    if (!d) return 0;
    let total = 0;
    for (const e of d.episodeList) {
      for (const f of e.files) total += f.size;
    }
    for (const ex of d.extras) total += ex.size;
    for (const ofile of d.otherFiles) total += ofile.size;
    return total;
  });
  const hasLocalFiles = $derived(
    owned > 0 ||
      specials.some((s) => s.files.length > 0) ||
      (d?.extras.length ?? 0) > 0 ||
      (d?.otherFiles.length ?? 0) > 0,
  );
  const watched = $derived(regular.filter((e) => e.watchedAt).length);
  const totalEps = $derived(Math.max(d?.episodes ?? 0, regular.length));
  const nextUp = $derived(computeNextUp(d, false));
  const nextMissing = $derived(
    regular.find((e) => !e.watchedAt && e.files.length === 0) ??
      regular.find((e) => e.files.length === 0) ??
      null,
  );
  const showActiveDownload = $derived(d ? app.activeDownloadFor(d.anilistId) : null);
  const playingKey = $derived(
    d && app.nowPlaying && app.nowPlaying.anilistId === d.anilistId ? app.nowPlaying.epKey : null,
  );

  const epRanges = $derived.by(() => {
    if (regular.length <= EP_WINDOW_THRESHOLD) return [];
    const ranges: { idx: number; start: number; end: number; label: string }[] = [];
    for (let start = 0, idx = 0; start < regular.length; start += EP_PAGE_SIZE, idx++) {
      const end = Math.min(regular.length, start + EP_PAGE_SIZE);
      ranges.push({
        idx,
        start,
        end,
        label: `${regular[start].number}–${regular[end - 1].number}`,
      });
    }
    return ranges;
  });

  const activeEpRangeIdx = $derived.by(() => {
    if (epRanges.length === 0) return 0;
    if (epRangeIdx !== null && epRangeIdx < epRanges.length) return epRangeIdx;
    const anchor = nextUp ?? nextMissing;
    if (anchor) {
      const pos = regular.findIndex((e) => e.epKey === anchor.epKey);
      if (pos >= 0) return Math.floor(pos / EP_PAGE_SIZE);
    }
    return 0;
  });

  const visibleRegular = $derived.by(() => {
    if (showAllEpisodes || epRanges.length === 0) return regular;
    const r = epRanges[activeEpRangeIdx] ?? epRanges[0];
    return regular.slice(r.start, r.end);
  });

  let lastNextUpKey: string | null = null;
  $effect(() => {
    const key = nextUp?.epKey ?? null;
    if (key !== lastNextUpKey) {
      lastNextUpKey = key;
      epRangeIdx = null;
    }
  });

  $effect(() => {
    const hash = page.url.hash;
    if (!hash || !hash.startsWith("#ep-") || regular.length <= EP_WINDOW_THRESHOLD) return;
    const targetKey = decodeURIComponent(hash.slice(4));
    const idx = regular.findIndex((e) => e.epKey === targetKey);
    if (idx >= 0) {
      const targetRange = Math.floor(idx / EP_PAGE_SIZE);
      if (epRangeIdx !== targetRange) {
        epRangeIdx = targetRange;
      }
    }
  });

  const banner = $derived(d ? (img(d.bannerPath, d.bannerUrl) ?? img(d.coverPath, d.coverUrl)) : null);
  const cover = $derived(d ? img(d.coverPath, d.coverUrl) : null);
  const logo = $derived(d && !logoFailed ? img(d.logoPath, d.logoUrl) : null);
  const description = $derived(cleanDescription(d?.description));
  const lowConfidence = $derived(d?.groups.some((g) => !g.manual && (g.confidence ?? 1) < 0.8) ?? false);
  const effectiveWatched = $derived(
    d?.anilistStatus === "REPEATING" ? (d.anilistProgress ?? 0) : Math.max(watched, d?.anilistProgress ?? 0),
  );
  const pct = $derived(totalEps ? Math.round((effectiveWatched / totalEps) * 100) : 0);
  const seasons = $derived(app.groupSeasons && d && d.franchise.length > 1 ? d.franchise : []);
  const inTabs = $derived(new Set(seasons.map((s) => s.anilistId)));
  const relations = $derived(d?.relations.filter((r) => !inTabs.has(r.relatedId)) ?? []);

  let anilistSaving = $state(false);

  async function updateAnilist(opts: { status?: string | null; progress?: number | null; score?: number | null }) {
    if (!d || anilistSaving) return;
    anilistSaving = true;
    try {
      const updated = await api.anilistUpdateEntry({
        anilistId: d.anilistId,
        status: opts.status,
        progress: opts.progress,
        score: opts.score,
      });
      d.anilistStatus = updated.status;
      d.anilistProgress = updated.progress;
      d.anilistScore = updated.score;
      setCachedMediaDetail(d);
    } catch (e) {
      app.toast(String(e), "error", 6000);
    } finally {
      anilistSaving = false;
    }
  }

  async function toggleWatched(e: EpisodeRow) {
    if (!d) return;
    await api.setWatched(d.anilistId, [e.epKey], !e.watchedAt);
  }

  async function watchedUpTo(e: EpisodeRow) {
    if (!d) return;
    const keys = regular.filter((x) => x.number <= e.number && !x.watchedAt).map((x) => x.epKey);
    if (keys.length) {
      await api.setWatched(d.anilistId, keys, true);
      epRangeIdx = null;
    }
  }

  const showBatchDl = $derived(d ? app.batchDownloadFor(d.anilistId) : null);
  let batchExpanding = $state(false);

  async function expandBatchOnPage(mode: "next_n" | "all_remaining", count?: number) {
    if (!d || !showBatchDl || batchExpanding) return;
    batchExpanding = true;
    try {
      const rep = await api.qbitExpandBatch({
        anilistId: d.anilistId,
        infoHash: showBatchDl.infoHash,
        mode,
        count: count ?? null,
      });
      app.qbitDownloads = await api.qbitListDownloads().catch(() => app.qbitDownloads);
      const n = rep.unpausedEpisodes.length;
      app.toast(
        mode === "all_remaining"
          ? `Unpaused all ${n} remaining episode(s) in qBittorrent!`
          : `Queued next ${n} episode(s) in qBittorrent (Ep ${rep.prioritizedEpisode ?? ""} first)!`,
        "info",
        4500,
        d.anilistId,
      );
    } catch (err) {
      app.toast(String(err), "error", 6000);
    } finally {
      batchExpanding = false;
    }
  }

  async function play(e: EpisodeRow) {
    if (!d) return;
    if (app.isLaunching(d.anilistId, e.epKey)) return;
    const f = e.files[0];
    if (f) {
      await app.play(d.anilistId, e.epKey, f.path);
    } else {
      await app.requestOrDownloadEpisode({
        anilistId: d.anilistId,
        title: displayTitle(d),
        episodeNumber: e.number,
        epKey: e.epKey,
        detail: d,
      });
    }
  }

  function openShowDownload(ep?: EpisodeRow | null) {
    if (!d) return;
    app.openDownloadModal({
      anilistId: d.anilistId,
      title: displayTitle(d),
      episodeNumber: ep?.number ?? nextMissing?.number ?? null,
      epKey: ep?.epKey ?? nextMissing?.epKey ?? null,
      detail: d,
    });
  }

  async function refresh() {
    if (!d) return;
    refreshing = true;
    try {
      await api.refreshMedia(d.anilistId);
      await load(d.anilistId);
    } catch (e) {
      error = `Refresh failed (offline?): ${e}`;
    } finally {
      refreshing = false;
    }
  }

  function toggleExpand(key: string) {
    const s = new Set(expanded);
    s.has(key) ? s.delete(key) : s.add(key);
    expanded = s;
  }

  async function retimeSub(sub: LinkedSubtitle) {
    if (!d || retimingSubId !== null) return;
    retimingSubId = sub.id;
    try {
      const report = await api.retimeEpisodeSubtitle({
        anilistId: d.anilistId,
        epKey: sub.epKey,
        subtitlePath: sub.path,
      });
      const sec = (report.offsetMs >= 0 ? "+" : "") + (report.offsetMs / 1000).toFixed(2) + "s";
      app.toast(`Retimed sidecar subtitle (${sec} across ${report.matchedCues} cues)`, "info", 5000);
      await load(d.anilistId);
    } catch (e) {
      app.toast(`Retime failed: ${e}`, "error", 6000);
    } finally {
      retimingSubId = null;
    }
  }

  async function unlinkSub(subId: number) {
    if (!d) return;
    try {
      await api.removeLinkedSubtitle(subId);
      await load(d.anilistId);
    } catch (e) {
      app.toast(String(e), "error", 5000);
    }
  }

  function formatOffsetMs(ms: number | null) {
    if (ms === null || ms === undefined) return "";
    const s = (ms / 1000).toFixed(1);
    return ms >= 0 ? `+${s}s` : `${s}s`;
  }
</script>

<svelte:head>
  <title>{d ? `${displayTitle(d)} · Kyomi` : "Kyomi"}</title>
</svelte:head>

{#if error && (!d || d.anilistId !== id)}
  <div class="page center">
    <Icon name="alert" size={32} />
    <h2>Couldn't load this entry</h2>
    <p class="muted">{error}</p>
    <a class="btn" href="/">Back to library</a>
  </div>
{:else if !d || d.anilistId !== id || loading}
  <div class="detail loading-detail">
    <section class="banner skeleton">
      <button class="btn btn-ghost back" onclick={() => history.back()} id="detail-back-loading">
        <Icon name="arrow-left" size={16} /> Back
      </button>
      <div class="loading-banner-pill">
        <KyomiLogo size={24} mode="loading" />
        <span>Loading anime details…</span>
        <Ja text={JA.states.loading} class="ja-sub" />
      </div>
    </section>
    <div class="page body">
      <header class="head">
        <div class="poster skeleton-box"></div>
        <div class="head-info skeleton-info">
          <div class="skeleton-line w-30"></div>
          <div class="skeleton-line w-70 h-lg"></div>
          <div class="skeleton-line w-45"></div>
          <div class="skeleton-line w-90 h-md"></div>
        </div>
      </header>
    </div>
  </div>
{:else}
  {@const showMainTitle = displayTitle(d)}
  {@const showJaTitle = japaneseTitle(d.titleNative, d.synonyms)}
  {@const showEyebrow =
    showJaTitle ??
    (d.titleNative && d.titleNative.trim().toLowerCase() !== showMainTitle.trim().toLowerCase()
      ? d.titleNative
      : null)}
  {#key d.anilistId}
    <div class="detail" style:--cover-accent={d.coverColor || "var(--neon-violet)"}>
      <section class="banner">
        {#if banner}<img src={banner} alt="" class:blur={!d.bannerUrl && !d.bannerPath} />{/if}
        <div class="banner-shade"></div>
        <div class="banner-glow" aria-hidden="true"></div>
        {#if showJaTitle}<Ja text={showJaTitle} class="tategaki banner-tategaki" />{/if}
        <button class="back" onclick={() => history.back()} id="detail-back" title="Back" aria-label="Back">
          <Icon name="arrow-left" size={18} />
        </button>
      </section>

      <div class="page body">
        <header class="head">
          <div class="poster">
            {#if cover}<img src={cover} alt={`${showMainTitle} poster`} />{/if}
          </div>
          <div class="head-info">
            {#if showEyebrow}<Ja text={showEyebrow} block class="neon-text native-title" />{/if}
            {#if logo}
              <img class="title-logo" src={logo} alt={displayTitle(d)} onerror={() => (logoFailed = true)} />
              <h1 class="sr-only">{displayTitle(d)}</h1>
            {:else}
              <h1>{displayTitle(d)}</h1>
            {/if}
            {#if d.titleRomaji && d.titleRomaji !== displayTitle(d)}<p class="alt">{d.titleRomaji}</p>{/if}
            <div class="badges">
              {#if d.format}
                <span class="badge">
                  {formatLabel(d.format)}
                  {#if jaFormat(d.format) !== formatLabel(d.format)}<Ja text={jaFormat(d.format)} class="badge-ja" />{/if}
                </span>
              {/if}
              {#if d.status}
                <span class="badge" class:badge-ok={d.status === "RELEASING"}>
                  {statusLabel(d.status)}<Ja text={jaStatus(d.status)} class="badge-ja" />
                </span>
              {/if}
              {#if d.seasonYear}
                <span class="badge">{seasonLabel(d.season, d.seasonYear)}<Ja text={jaSeason(d.season)} class="badge-ja" /></span>
              {/if}
              {#if d.averageScore}
                <span class="badge"><Icon name="star" size={11} fill /> {d.averageScore}%</span>
              {/if}
              {#if d.anilistStatus}
                <span class="badge badge-ok" title="Synced with your AniList account">
                  AniList · {d.anilistStatus === "CURRENT" ? "Watching" : d.anilistStatus.charAt(0) + d.anilistStatus.slice(1).toLowerCase()}{#if d.anilistProgress} ({d.anilistProgress}){/if}
                </span>
              {/if}
              {#if d.rssSubscription?.enabled}
                <button
                  type="button"
                  class="badge badge-rss"
                  onclick={() => openShowDownload()}
                  title="Airing RSS auto-download active — click to configure"
                >
                  <Icon name="rss" size={11} /> RSS Auto · {d.rssSubscription.resolution}
                </button>
              {/if}
            </div>

            <div class="stats">
              {#if d.format !== "MOVIE"}
                <div class="stat">
                  <strong>{effectiveWatched}<span>/{totalEps || "?"}</span></strong>
                  <small>watched</small>
                </div>
                <div class="stat">
                  <strong class:warn={totalEps > 0 && owned < totalEps && d.status === "FINISHED"}>
                    {owned}<span>/{totalEps || "?"}</span>
                  </strong>
                  <small>in library</small>
                </div>
              {/if}
              {#if d.studios.length}
                <div class="stat"><strong class="sm">{d.studios[0]}</strong><small>studio</small></div>
              {/if}
              {#if d.duration}
                <div class="stat"><strong class="sm">{d.duration} min</strong><small>per episode</small></div>
              {/if}
              {#if d.nextAiringEpisode && d.nextAiringAt}
                <div class="stat">
                  <strong class="sm airing">Ep {d.nextAiringEpisode} in {untilTime(d.nextAiringAt)}</strong>
                  <small>next episode</small>
                </div>
              {/if}
            </div>
            {#if totalEps > 0 && d.format !== "MOVIE"}
              <div class="progress neon-progress" title={`${pct}% watched`}><span style:width={`${pct}%`}></span></div>
            {/if}

            {#if showActiveDownload}
              <div class="active-dl-bar">
                <div class="active-dl-top">
                  <span class="dl-title">
                    <Icon name="download" size={13} />
                    Downloading via qBittorrent · <strong>{Math.round(showActiveDownload.progress * 100)}%</strong>
                  </span>
                  <span class="dl-speed">
                    {formatSpeed(showActiveDownload.dlspeed)} · {showActiveDownload.numSeeds} seeds
                  </span>
                </div>
                <div class="progress neon-progress dl-prog">
                  <span style:width={`${Math.round(showActiveDownload.progress * 100)}%`}></span>
                </div>
              </div>
            {/if}

            <div class="actions">
              {#if nextUp}
                {@const isLaunchingNext = app.isLaunching(d.anilistId, nextUp.epKey)}
                {@const isPlayingNext = app.isPlaying(d.anilistId, nextUp.epKey)}
                <button
                  class="btn btn-cta"
                  class:launching={isLaunchingNext}
                  disabled={isLaunchingNext}
                  onclick={() => play(nextUp!)}
                  id="detail-play-next"
                >
                  {#if isLaunchingNext}
                    <span class="spinner"></span> Launching player…
                  {:else if isPlayingNext}
                    <span class="eq-bars"><span class="eq-bar"></span><span class="eq-bar"></span><span class="eq-bar"></span></span>
                    Now Playing · {d.format === "MOVIE" ? "Movie" : `Ep ${nextUp.number}`}
                  {:else}
                    <Icon name="play" size={15} fill />
                    {#if nextUp.progressPos}
                      Resume · {d.format === "MOVIE" ? "" : `Ep ${nextUp.number} · `}{clock(nextUp.progressPos)}
                    {:else}
                      {d.format === "MOVIE" ? "Play · Movie" : `${effectiveWatched > 0 ? "Continue" : "Start"} · Ep ${nextUp.number}`}
                    {/if}
                  {/if}
                </button>
              {/if}

              <button
                class="btn"
                class:btn-cta={!nextUp}
                class:btn-glass={!!nextUp}
                onclick={() => openShowDownload()}
                id="detail-download"
                title="Search RSS/Torznab indexers and download episodes or season batches via qBittorrent"
              >
                <Icon name="download" size={15} />
                {#if owned === 0}
                  Download{d.format === "MOVIE" ? "" : nextMissing ? ` · Ep ${nextMissing.number} / Batch` : ""}
                {:else if nextMissing}
                  Download Ep {nextMissing.number}
                {:else}
                  Releases &amp; RSS
                {/if}
              </button>

              {#if owned > 0}
                <button
                  class="btn btn-glass"
                  onclick={() =>
                    (jimakuTarget = {
                      epKey: nextUp?.epKey ?? regular[0]?.epKey ?? null,
                      epNumber: nextUp?.number ?? regular[0]?.number ?? null,
                    })}
                  id="detail-jimaku-top"
                  title="Browse & choose Japanese subtitle files or season packs on Jimaku"
                >
                  <Icon name="subtitles" size={15} /> Jimaku Subs
                </button>
                <button
                  class="btn btn-glass"
                  onclick={() => app.openMobileModal(d!, displayTitle(d!))}
                  id="detail-send-mobile"
                  title="Send episodes + portable .ja sidecar subtitles over Wi-Fi to Kyomi Mobile"
                >
                  <Icon name="smartphone" size={15} /> Send to Mobile
                </button>
              {/if}

              {#if hasLocalFiles}
                <button
                  class="btn btn-glass"
                  class:storage-protected={showProtected}
                  onclick={() => (storageModal = {})}
                  id="detail-storage"
                  title="Manage local storage, delete watched episodes, or protect this show from auto-delete"
                >
                  <Icon name={showProtected ? "shield" : "hard-drive"} size={15} />
                  Storage · {formatBytes(localTotalBytes)}
                </button>
              {/if}

              <div class="more-wrap">
                <button
                  class="btn btn-glass btn-icon more-btn"
                  class:open={moreOpen}
                  onclick={() => (moreOpen = !moreOpen)}
                  title="More actions"
                  aria-label="More actions"
                  aria-expanded={moreOpen}
                  id="detail-more"
                >
                  <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><circle cx="5" cy="12" r="1.8" /><circle cx="12" cy="12" r="1.8" /><circle cx="19" cy="12" r="1.8" /></svg>
                  {#if d.trackPref}<span class="more-dot"></span>{/if}
                </button>
                {#if moreOpen}
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <div class="more-backdrop" onclick={() => (moreOpen = false)}></div>
                  <div class="more-menu" role="menu">
                    {#if owned > 0 || d.groups.length > 0}
                      <button role="menuitem" onclick={() => { moreOpen = false; showTracks = true; }} id="detail-track-prefs">
                        <Icon name="subtitles" size={15} /> Audio &amp; subtitles
                        {#if d.trackPref}<span class="custom-track-badge">Custom</span>{/if}
                      </button>
                      <button
                        role="menuitem"
                        onclick={() => {
                          moreOpen = false;
                          jimakuTarget = { epKey: nextUp?.epKey ?? regular[0]?.epKey ?? null, epNumber: nextUp?.number ?? regular[0]?.number ?? null };
                        }}
                        id="detail-jimaku-subs"
                      >
                        <Icon name="download" size={15} /> Japanese subtitles (Jimaku)
                      </button>
                      <button role="menuitem" onclick={() => { moreOpen = false; showMatcher = true; }} id="detail-match-subs">
                        <Icon name="languages" size={15} /> Match subtitle files
                      </button>
                      <button role="menuitem" onclick={() => { moreOpen = false; showFix = true; }} id="detail-fix-match">
                        <Icon name="link" size={15} /> Fix match
                      </button>
                      {#if hasLocalFiles}
                        <button role="menuitem" onclick={() => { moreOpen = false; storageModal = {}; }} id="detail-manage-storage">
                          <Icon name="hard-drive" size={15} /> Manage storage &amp; delete files
                        </button>
                      {/if}
                      <div class="menu-sep"></div>
                    {/if}
                    <button role="menuitem" onclick={() => { moreOpen = false; void refresh(); }} disabled={refreshing} id="detail-refresh">
                      <Icon name="refresh" size={15} /> {refreshing ? "Refreshing…" : "Refresh metadata"}
                    </button>
                    <button
                      role="menuitem"
                      onclick={() => { moreOpen = false; openUrl(`https://anilist.co/anime/${d!.anilistId}`); }}
                      id="detail-anilist"
                    >
                      <Icon name="external" size={15} /> Open on AniList
                    </button>
                  </div>
                {/if}
              </div>
            </div>

            <AniListTracker {d} {anilistSaving} {effectiveWatched} {totalEps} {updateAnilist} />
          </div>
        </header>

        <SeasonTabs {d} {seasons} />

        {#if lowConfidence}
          <div class="notice">
            <Icon name="alert" size={16} />
            <span>Kyomi isn't fully sure this is the right anime. If it's wrong, use <strong>Fix match</strong>.</span>
          </div>
        {/if}
        {#if error}
          <div class="notice danger"><Icon name="alert" size={16} /><span>{error}</span></div>
        {/if}

        <div class="columns">
          <div class="main-col">
            {#if description}
              <section class="block">
                <h2 class="section-title">Synopsis <Ja text={JA_SYNOPSIS} class="ja-sub" /></h2>
                <p class="synopsis" class:open={synopsisOpen}>{description}</p>
                {#if description.length > 420}
                  <button class="more" onclick={() => (synopsisOpen = !synopsisOpen)}>
                    {synopsisOpen ? "Show less" : "Read more"}
                  </button>
                {/if}
              </section>
            {/if}

            {#if showBatchDl && (showBatchDl.pausedEpisodes.length > 0 || showBatchDl.nextPriorityEpisode !== null)}
              <div class="batch-expand-card">
                <div class="bec-info">
                  <strong>
                    {#if showBatchDl.nextPriorityEpisode !== null && !showBatchDl.completed}
                      Smart Download · Ep {showBatchDl.nextPriorityEpisode} prioritized next ({Math.round(showBatchDl.progress * 100)}%)
                    {:else}
                      Partial Batch in qBittorrent
                    {/if}
                  </strong>
                  <small class="muted">
                    {showBatchDl.completedEpisodesCount}/{showBatchDl.totalEpisodesInTorrent || "?"} ready
                    {#if showBatchDl.activeEpisodes.length > 0}· {showBatchDl.activeEpisodes.length} downloading{/if}
                    {#if showBatchDl.pausedEpisodes.length > 0}· {showBatchDl.pausedEpisodes.length} paused (click any unowned episode below to grab it){/if}
                  </small>
                </div>
                {#if showBatchDl.pausedEpisodes.length > 0}
                  <div class="bec-actions">
                    <button
                      type="button"
                      class="btn btn-sm"
                      disabled={batchExpanding}
                      onclick={() => expandBatchOnPage("next_n", 3)}
                    >
                      + Next {Math.min(3, showBatchDl.pausedEpisodes.length)}
                    </button>
                    {#if showBatchDl.pausedEpisodes.length > 3}
                      <button
                        type="button"
                        class="btn btn-sm"
                        disabled={batchExpanding}
                        onclick={() => expandBatchOnPage("next_n", 10)}
                      >
                        + Next {Math.min(10, showBatchDl.pausedEpisodes.length)}
                      </button>
                    {/if}
                    <button
                      type="button"
                      class="btn btn-primary btn-sm"
                      disabled={batchExpanding}
                      onclick={() => expandBatchOnPage("all_remaining")}
                    >
                      Download Remaining ({showBatchDl.pausedEpisodes.length})
                    </button>
                  </div>
                {/if}
              </div>
            {/if}

            {#snippet episodeList(list: EpisodeRow[])}
              <ol class="episodes">
                {#each list as e, i (e.epKey)}
                  {@const has = e.files.length > 0}
                  {@const isNext = nextUp?.epKey === e.epKey}
                  {@const thumb = img(e.thumbPath, e.thumbUrl) ?? (d ? img(d.bannerPath, d.bannerUrl) : null)}
                  {@const isLaunchingThis = app.isLaunching(d?.anilistId, e.epKey)}
                  {@const isPlayingThis = playingKey === e.epKey}
                  {@const epLive = !has && d && !e.isSpecial ? app.episodeDownloadState(d.anilistId, e.number, e.epKey) : null}
                  {@const isPausedInBatch = !has && (epLive ? epLive.isPaused : !!showBatchDl?.pausedEpisodes?.includes(e.number))}
                  {@const isPriorityNext = !has && (epLive ? epLive.isMaxPriority : showBatchDl?.nextPriorityEpisode === e.number && showBatchDl?.anilistId === d?.anilistId)}
                  <li
                    class="ep"
                    class:missing={!has}
                    class:watched={!!e.watchedAt}
                    class:next={isNext}
                    style:--i={Math.min(i, 30)}
                    id={`ep-${e.epKey}`}
                  >
                    <button
                      class="ep-thumb"
                      onclick={() => play(e)}
                      disabled={isLaunchingThis}
                      aria-label={has ? `Play ${epTitle(e)}` : `Download ${epTitle(e)}`}
                    >
                      {#if thumb}<img src={thumb} alt="" loading="lazy" class:fallback={!e.thumbUrl} />{/if}
                      {#if isLaunchingThis}
                        <span class="play-ov active"><span class="spinner spinner-sm"></span></span>
                      {:else if isPlayingThis}
                        <span class="play-ov active"><span class="eq-bars"><span class="eq-bar"></span><span class="eq-bar"></span><span class="eq-bar"></span></span></span>
                      {:else if has}
                        <span class="play-ov"><Icon name="play" size={20} fill /></span>
                      {:else}
                        <span class="play-ov"><Icon name="download" size={20} /></span>
                      {/if}
                      {#if e.watchedAt}<span class="seen"><Icon name="check" size={12} stroke={3} /></span>{/if}
                      {#if epLive && !epLive.isPaused}
                        <span class="ep-prog neon-progress"><span style:width={`${Math.round(epLive.progress * 100)}%`}></span></span>
                      {:else if !e.watchedAt && episodeProgressPct(e) > 0}
                        <span class="ep-prog neon-progress"><span style:width={`${episodeProgressPct(e)}%`}></span></span>
                      {/if}
                    </button>

                    <div class="ep-body">
                      <span class="ep-label">
                        <span class="tn-label">{e.isSpecial ? "SP" : "EP"} {e.epKey.includes(".") ? e.epKey : String(e.number).padStart(2, "0")}</span>
                        {#if !e.isSpecial}<Ja text={jaEpisode(e.number)} class="ep-label-ja" />{/if}
                      </span>
                      <div class="ep-title-row">
                        <h3 title={epTitle(e)}>{epTitle(e)}</h3>
                        {#if isLaunchingThis}
                          <span class="badge badge-accent launching-badge">
                            <span class="spinner spinner-xs"></span> Launching…
                          </span>
                        {:else if isPlayingThis}
                          <span class="badge badge-ok playing-badge">
                            <span class="eq-bars"><span class="eq-bar"></span><span class="eq-bar"></span><span class="eq-bar"></span></span>
                            Playing
                          </span>
                        {:else if isPausedInBatch}
                          <span class="badge">Paused in batch · Click to grab</span>
                        {:else if isPriorityNext && epLive}
                          <span class="badge badge-accent">
                            Downloading · {Math.round(epLive.progress * 100)}% · {formatSpeed(epLive.dlspeed)}
                          </span>
                        {:else if isPriorityNext}
                          <span class="badge badge-accent">Downloading next · {formatSpeed(showBatchDl?.dlspeed ?? 0)}</span>
                        {:else if epLive && epLive.progress > 0.002}
                          <span class="badge badge-accent">
                            Pre-fetching · {Math.round(epLive.progress * 100)}%
                          </span>
                        {:else if epLive}
                          <span class="badge">Queued in batch</span>
                        {:else if isNext}
                          <span class="badge badge-accent">Up next</span>
                        {/if}
                        {#if e.filler}<span class="badge">Filler</span>{/if}
                        {#if e.recap}<span class="badge">Recap</span>{/if}
                        {#if !e.isSpecial && !e.subtitles?.some((s) => s.lang === "ja") && (jimakuEps.has(e.number) || jimakuPack)}
                          <button
                            class="jp-sub-badge"
                            class:pack={!jimakuEps.has(e.number)}
                            onclick={() => (jimakuTarget = { epKey: e.epKey, epNumber: e.number })}
                            title={jimakuEps.has(e.number)
                              ? "Japanese subtitles available on Jimaku — click to download portable .ja sidecar"
                              : "A Japanese subtitle pack on Jimaku may include this episode"}
                          >
                            日本語
                          </button>
                        {/if}
                      </div>
                      {#if e.titleJa && e.titleJa !== epTitle(e)}<p class="ep-jp jp">{e.titleJa}</p>{/if}
                      {#if e.overview}
                        <button class="ep-overview" class:open={expanded.has(e.epKey)} onclick={() => toggleExpand(e.epKey)}>
                          {e.overview}
                        </button>
                      {/if}
                      <div class="ep-meta">
                        {#if e.airDate}<span>{formatDate(e.airDate)}</span>{/if}
                        {#if e.runtime}<span><Icon name="clock" size={12} /> {e.runtime}m</span>{/if}
                        {#if !e.watchedAt && e.progressPos && has}
                          <span class="resume-at">Resume from {clock(e.progressPos)}</span>
                        {/if}
                        {#if has}
                          <button class="file-chip" onclick={() => api.revealFile(e.files[0].path)} title={e.files[0].path}>
                            <Icon name="file" size={12} />
                            {formatBytes(e.files[0].size)}
                            {#if e.files.length > 1}· {e.files.length} files{/if}
                          </button>
                        {:else}
                          <span class="no-file"><Icon name="file-missing" size={12} /> Not in library</span>
                        {/if}
                      </div>
                      {#if e.subtitles && e.subtitles.length > 0}
                        <div class="ep-subs">
                          {#each e.subtitles as sub (sub.id)}
                            <span class="sub-pill" title={sub.path}>
                              <Icon name="subtitles" size={11} />
                              <strong>{sub.lang.toUpperCase()}</strong>
                              {#if sub.cc}<span class="sub-tag">CC</span>{/if}
                              <span class="sub-ext">.{sub.fileName.split(".").pop()?.toLowerCase() ?? "srt"}</span>
                              {#if sub.offsetMs !== null}
                                <span class="sub-offset" title="Auto-retimed Alass sidecar offset">{formatOffsetMs(sub.offsetMs)}</span>
                              {/if}
                              {#if has}
                                <button
                                  class="sub-act"
                                  disabled={retimingSubId === sub.id}
                                  onclick={() => retimeSub(sub)}
                                  title="Auto-retime this sidecar subtitle against the episode video"
                                >
                                  {retimingSubId === sub.id ? "…" : "Retime"}
                                </button>
                              {/if}
                              <button
                                class="sub-act danger"
                                onclick={() => unlinkSub(sub.id)}
                                title="Unlink subtitle"
                                aria-label="Unlink subtitle"
                              >
                                ×
                              </button>
                            </span>
                          {/each}
                        </div>
                      {/if}
                    </div>

                    <div class="ep-actions">
                      {#if !has}
                        <button
                          class="btn btn-ghost btn-sm upto"
                          onclick={() => openShowDownload(e)}
                          title="Search indexers & download this episode via qBittorrent"
                        >
                          <Icon name="download" size={13} /> Download
                        </button>
                      {:else}
                        <button
                          class="btn btn-ghost btn-sm upto"
                          onclick={() => (jimakuTarget = { epKey: e.epKey, epNumber: e.number })}
                          title="Choose or replace Japanese sidecar subtitles from Jimaku"
                        >
                          <Icon name="subtitles" size={13} />
                          {e.subtitles?.some((s) => s.lang === "ja" || s.lang === "jpn") ? "Change Sub" : "Subs"}
                        </button>
                        <button
                          class="btn btn-ghost btn-sm btn-icon ep-del-btn"
                          onclick={() =>
                            (storageModal = {
                              scope: { kind: "files", fileIds: e.files.map((f) => f.id) },
                              label: e.isSpecial ? `Special ${e.number}` : `Episode ${e.number}`,
                            })}
                          title="Delete episode file from disk"
                          aria-label="Delete episode file from disk"
                          id={`ep-del-${e.epKey}`}
                        >
                          <Icon name="trash" size={13} />
                        </button>
                      {/if}
                      {#if !e.isSpecial && !e.watchedAt && e.number > 1}
                        <button class="btn btn-ghost btn-sm upto" onclick={() => watchedUpTo(e)} title="Mark all episodes up to here as watched">
                          Up to here
                        </button>
                      {/if}
                      <button
                        class="watch-toggle"
                        class:on={!!e.watchedAt}
                        onclick={() => toggleWatched(e)}
                        aria-label={e.watchedAt ? "Mark as unwatched" : "Mark as watched"}
                        title={e.watchedAt ? "Watched — click to unmark" : "Mark as watched"}
                        id={`ep-toggle-${e.epKey}`}
                      >
                        <Icon name="check" size={15} stroke={3} />
                      </button>
                    </div>
                  </li>
                {/each}
              </ol>
            {/snippet}

            {#if regular.length > 0}
              <section class="block">
                <h2 class="section-title">
                  {d.format === "MOVIE" ? "Movie" : "Episodes"}
                  <Ja text={d.format === "MOVIE" ? jaFormat("MOVIE") : JA.rows.episodes} class="ja-sub" />
                  <span class="count">{owned} of {totalEps || regular.length} in library · {effectiveWatched} watched</span>
                </h2>
                {#if epRanges.length > 0}
                  <div class="ep-range-bar">
                    <div class="ep-range-pills" role="group" aria-label="Episode ranges">
                      {#each epRanges as r (r.idx)}
                        <button
                          type="button"
                          class="chip"
                          class:active={!showAllEpisodes && activeEpRangeIdx === r.idx}
                          onclick={() => {
                            showAllEpisodes = false;
                            epRangeIdx = r.idx;
                          }}
                        >
                          EP {r.label}
                        </button>
                      {/each}
                    </div>
                    <button
                      type="button"
                      class="more ep-all-toggle"
                      onclick={() => (showAllEpisodes = !showAllEpisodes)}
                    >
                      {showAllEpisodes ? "Show 100-ep window" : `Show all ${regular.length} episodes`}
                    </button>
                  </div>
                {/if}
                {@render episodeList(visibleRegular)}
              </section>
            {/if}

            {#if specials.length > 0}
              <section class="block">
                <h2 class="section-title">
                  Specials <Ja text={JA_SPECIALS} class="ja-sub" /> <span class="count">{specials.filter((s) => s.files.length).length} of {specials.length} in library</span>
                </h2>
                <p class="hint faint">Extra episodes listed by the metadata provider. Not all of these are required viewing.</p>
                {@render episodeList(specials)}
              </section>
            {/if}

            <AnimeExtras {d} bind:storageModal />

            <AnimeCredits {d} bind:selectedPerson bind:showAllChars />
          </div>

          <AnimeSidebar {d} {relations} />
        </div>
      </div>
    </div>

    {#if showFix}
      <FixMatchDialog
        initialQuery={d.groups[0]?.displayName ?? d.titleRomaji ?? ""}
        fromAnilistId={d.anilistId}
        subtitle={`Currently matched to “${displayTitle(d)}”`}
        onclose={() => (showFix = false)}
        ondone={(newId) => goto(`/anime/${newId}`)}
      />
    {/if}

    {#if showTracks}
      <TrackPrefsDialog
        anilistId={d.anilistId}
        title={displayTitle(d)}
        initialPref={d.trackPref}
        onclose={() => (showTracks = false)}
        onsave={(saved) => {
          if (d) d.trackPref = saved;
        }}
      />
    {/if}

    {#if showMatcher}
      <SubtitleMatcherDialog
        anilistId={d.anilistId}
        title={displayTitle(d)}
        onclose={() => (showMatcher = false)}
        onapplied={() => load(d!.anilistId)}
      />
    {/if}

    {#if jimakuTarget}
      <JimakuDialog
        anilistId={d.anilistId}
        title={displayTitle(d)}
        epKey={jimakuTarget.epKey ?? "1"}
        episodeNumber={jimakuTarget.epNumber}
        hasLocalVideo={owned > 0}
        onclose={() => (jimakuTarget = null)}
        ondownloaded={() => load(d!.anilistId)}
      />
    {/if}

    {#if selectedPerson !== null}
      <PersonModal
        staffId={selectedPerson.id}
        initialName={selectedPerson.name}
        onclose={() => (selectedPerson = null)}
      />
    {/if}

    {#if storageModal !== null}
      <ShowStorageModal
        anilistId={d.anilistId}
        title={displayTitle(d)}
        initialScope={storageModal.scope ?? null}
        initialLabel={storageModal.label ?? null}
        onclose={() => (storageModal = null)}
        ondeleted={() => void load(d!.anilistId)}
        onprotectedchange={(p) => (showProtected = p)}
      />
    {/if}
  {/key}
{/if}

<style>
  .center {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding-top: 120px;
    text-align: center;
    color: var(--text-3);
  }
  .center h2 {
    color: var(--text);
  }
  .detail {
    position: relative;
  }
  .banner {
    position: relative;
    height: clamp(360px, 52vh, 500px);
    margin: 0;
    background: var(--surface);
    overflow: hidden;
    isolation: isolate;
  }
  .banner.skeleton {
    background: linear-gradient(110deg, var(--surface) 25%, var(--surface-2) 37%, var(--surface) 63%);
    background-size: 200% 100%;
    animation: shimmer 1.4s ease infinite;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .loading-banner-pill {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    padding: 10px 18px;
    border-radius: 999px;
    background: var(--glass);
    border: 1px solid var(--glass-border);
    backdrop-filter: var(--blur);
    font-weight: 600;
    font-size: 14px;
    color: var(--text);
  }
  .skeleton-box {
    background: linear-gradient(110deg, var(--surface) 25%, var(--surface-2) 37%, var(--surface) 63%);
    background-size: 200% 100%;
    animation: shimmer 1.4s ease infinite;
  }
  .skeleton-info {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding-top: 8px;
  }
  .skeleton-line {
    height: 16px;
    border-radius: 8px;
    background: linear-gradient(110deg, var(--surface) 25%, var(--surface-2) 37%, var(--surface) 63%);
    background-size: 200% 100%;
    animation: shimmer 1.4s ease infinite;
  }
  .skeleton-line.h-lg { height: 38px; }
  .skeleton-line.h-md { height: 64px; }
  .skeleton-line.w-30 { width: 30%; }
  .skeleton-line.w-45 { width: 45%; }
  .skeleton-line.w-70 { width: 70%; }
  .skeleton-line.w-90 { width: 90%; }
  @keyframes shimmer {
    0% { background-position: 100% 50%; }
    100% { background-position: 0% 50%; }
  }
  .banner img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 25%;
    animation: hero-in 400ms var(--ease) both;
  }
  .banner img.blur {
    filter: blur(14px) brightness(0.72);
    transform: scale(1.08);
  }
  @keyframes hero-in {
    from { opacity: 0; }
  }
  .banner-shade {
    position: absolute;
    inset: 0;
    background:
      linear-gradient(
        0deg,
        var(--bg) 0%,
        color-mix(in srgb, var(--bg) 82%, transparent) 38%,
        color-mix(in srgb, var(--bg) 30%, transparent) 75%,
        color-mix(in srgb, var(--bg) 55%, transparent) 100%
      ),
      linear-gradient(90deg, color-mix(in srgb, var(--bg) 60%, transparent) 0%, transparent 60%);
    pointer-events: none;
  }
  .banner-glow {
    position: absolute;
    left: -10%;
    bottom: -45%;
    width: 75%;
    height: 90%;
    background: radial-gradient(
      closest-side,
      color-mix(in srgb, var(--cover-accent) 32%, transparent),
      transparent
    );
    filter: blur(40px);
    pointer-events: none;
    z-index: 1;
  }
  .banner :global(.banner-tategaki) {
    position: absolute;
    z-index: 2;
    right: var(--page-x);
    top: calc(var(--nav-h) + var(--nav-inset) + 24px);
    height: fit-content;
    max-height: 55%;
    overflow: hidden;
    padding: 12px 7px;
    border-radius: var(--r-pill);
    background: rgba(8, 9, 16, 0.5);
    font-size: 15px;
    line-height: 1.25;
    font-weight: 500;
    color: rgba(244, 242, 255, 0.82);
    text-shadow: 0 1px 8px rgba(0, 0, 0, 0.8);
    pointer-events: none;
  }
  @media (max-width: 900px) {
    .banner :global(.banner-tategaki) { display: none; }
  }
  .back {
    position: absolute;
    z-index: 3;
    top: calc(var(--nav-h) + var(--nav-inset) + 16px);
    left: var(--page-x);
    width: 44px;
    height: 44px;
    padding: 0;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--glass-tn);
    backdrop-filter: var(--blur-tn);
    -webkit-backdrop-filter: var(--blur-tn);
    border: 1px solid var(--glass-hairline);
    color: var(--text);
    cursor: pointer;
    transition: background var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease);
  }
  .back:hover {
    background: var(--surface-3);
    box-shadow: var(--neon-glow);
  }
  .body {
    position: relative;
    z-index: 2;
    margin-top: -250px;
  }
  .detail .page.body {
    padding-top: 32px;
  }
  .head-info :global(.native-title) {
    margin: 0 0 6px;
    font-size: 16px;
    font-weight: 700;
    letter-spacing: 0.04em;
    filter: drop-shadow(0 2px 10px rgba(0, 0, 0, 0.45));
  }
  .badges :global(.badge-ja) {
    margin-left: 6px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-2);
  }
  .head {
    position: relative;
    z-index: 20;
    display: flex;
    gap: 34px;
    align-items: flex-end;
    animation: fade-up 420ms var(--ease) both;
  }
  .poster {
    width: 200px;
    flex: none;
    aspect-ratio: 2/3;
    border-radius: var(--r-lg);
    overflow: hidden;
    background: var(--surface-2);
    box-shadow: 0 28px 60px -16px rgba(0, 0, 0, 0.9);
    align-self: flex-start;
  }
  .poster img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .head-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
  }
  .title-logo {
    max-width: min(440px, 100%);
    max-height: 120px;
    object-fit: contain;
    object-position: left bottom;
    margin: 4px 0 6px;
    filter: drop-shadow(0 6px 22px rgba(0, 0, 0, 0.6));
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  h1 {
    font-size: clamp(30px, 3vw, 42px);
    font-weight: 800;
    letter-spacing: -0.03em;
    line-height: 1.08;
    overflow-wrap: anywhere;
    color: #fff;
    text-shadow: 0 4px 24px rgba(0, 0, 0, 0.5);
  }
  .alt {
    margin-top: 4px;
    color: var(--text-2);
    font-size: 14px;
    overflow-wrap: anywhere;
  }
  .badges {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-top: 14px;
  }
  .badges .badge {
    height: 26px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0;
    text-transform: none;
    background: var(--glass);
    border: 1px solid var(--glass-border);
    backdrop-filter: var(--blur);
    -webkit-backdrop-filter: var(--blur);
    color: var(--text);
  }
  .badges .badge-ok {
    color: var(--ok);
  }
  .badge-rss {
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--neon-violet) !important;
    border-color: color-mix(in srgb, var(--neon-violet) 45%, transparent) !important;
  }
  .stats {
    display: flex;
    gap: 28px;
    margin-top: 18px;
    flex-wrap: wrap;
  }
  .stat strong {
    display: block;
    font-family: var(--font-display);
    font-size: 20px;
    font-weight: 700;
    line-height: 1.1;
    font-variant-numeric: tabular-nums;
  }
  .stat strong span {
    color: var(--text-3);
    font-weight: 500;
    font-size: 14px;
  }
  .stat strong.sm {
    font-size: 15px;
    padding-top: 4px;
  }
  .stat strong.warn span {
    color: var(--amber);
  }
  .stat strong.airing {
    color: var(--ok);
  }
  .stat small {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-3);
  }
  .progress {
    margin-top: 14px;
    height: 4px;
    width: min(460px, 100%);
  }
  .progress span {
    transition: width 600ms var(--ease);
  }
  .active-dl-bar {
    margin-top: 14px;
    padding: 10px 14px;
    border-radius: var(--r-md);
    background: color-mix(in srgb, var(--neon-violet) 12%, var(--surface));
    border: 1px solid color-mix(in srgb, var(--neon-violet) 32%, transparent);
    width: min(460px, 100%);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .active-dl-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: 12.5px;
    color: var(--text);
  }
  .dl-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .dl-speed {
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
    font-size: 12px;
  }
  .dl-prog {
    margin-top: 0;
    width: 100%;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 22px;
    flex-wrap: wrap;
  }
  .actions .btn {
    height: 44px;
    border-radius: var(--r-pill);
  }
  .actions .btn-cta {
    padding: 0 24px;
    font-size: 14.5px;
  }
  .actions .btn-cta.launching {
    opacity: 0.85;
    cursor: wait;
  }
  .actions .btn-cta .spinner {
    border-color: rgba(255, 255, 255, 0.3);
    border-top-color: #fff;
  }
  .actions .btn-icon {
    width: 44px;
  }
  .more-wrap { position: relative; z-index: 35; }
  .more-btn { position: relative; }
  .more-btn.open { background: rgba(255, 255, 255, 0.16); }
  .more-dot {
    position: absolute;
    top: 9px;
    right: 9px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--coral);
  }
  .more-backdrop {
    position: fixed;
    inset: 0;
    z-index: 30;
  }
  .more-menu {
    position: absolute;
    z-index: 36;
    top: calc(100% + 8px);
    right: 0;
    left: auto;
    min-width: 274px;
    padding: 6px;
    border-radius: var(--r-lg);
    background: var(--glass-tn-strong);
    backdrop-filter: var(--blur-tn);
    -webkit-backdrop-filter: var(--blur-tn);
    border: 1px solid var(--glass-hairline);
    box-shadow: var(--sticker-lg), var(--neon-glow);
    animation: fade-up 160ms var(--ease) both;
  }
  .more-menu button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 11px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--text);
    font-size: 13.5px;
    font-weight: 500;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
  }
  .more-menu button :global(svg) { color: var(--text-3); }
  .more-menu button:hover:not(:disabled) { background: var(--glass); }
  .more-menu button:disabled { opacity: 0.5; cursor: default; }
  .menu-sep {
    height: 1px;
    margin: 5px 8px;
    background: var(--border);
  }


  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 28px;
    padding: 11px 16px;
    border-radius: var(--r-md);
    background: color-mix(in srgb, var(--amber) 8%, var(--surface));
    border: none;
    box-shadow: inset 3px 0 0 var(--amber);
    color: var(--amber);
    font-size: 13.5px;
  }
  .notice span { color: var(--text-2); }
  .notice.danger {
    background: color-mix(in srgb, var(--danger) 8%, var(--surface));
    box-shadow: inset 3px 0 0 var(--danger);
    color: var(--danger);
  }

  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 340px;
    gap: 36px;
    margin-top: 36px;
  }
  @media (max-width: 1180px) {
    .columns { grid-template-columns: 1fr; }
  }
  .block { margin-bottom: 38px; }
  .synopsis {
    color: var(--text-2);
    white-space: pre-line;
    line-height: 1.7;
    max-width: 820px;
    display: -webkit-box;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .synopsis.open { display: block; }
  .more {
    margin-top: 8px;
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font-weight: 600;
    cursor: pointer;
  }
  .hint {
    margin: -6px 0 14px;
    font-size: 13px;
  }

  .ep-range-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-bottom: 14px;
  }
  .ep-range-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .ep-all-toggle {
    margin-top: 0;
    font-size: 13px;
    white-space: nowrap;
  }
  .episodes {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .ep {
    display: flex;
    gap: 20px;
    align-items: flex-start;
    padding: 14px;
    border-radius: var(--r-md);
    content-visibility: auto;
    contain-intrinsic-size: auto 138px;
    transition: background var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease);
  }
  .ep:hover { background: var(--surface); }
  .ep.next {
    background: color-mix(in srgb, var(--neon-violet) 12%, var(--surface));
    box-shadow:
      inset 0 0 0 1px color-mix(in srgb, var(--neon-violet) 28%, transparent),
      0 0 28px -8px rgba(139, 92, 246, 0.4);
  }
  .ep-label {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin-bottom: 3px;
  }
  .ep.next .ep-label .tn-label { color: var(--neon-pink); }
  .ep-label :global(.ep-label-ja) {
    font-size: 11px;
    color: var(--text-2);
  }
  .ep-thumb {
    position: relative;
    width: 210px;
    flex: none;
    aspect-ratio: 16/9;
    border-radius: var(--r-md);
    overflow: hidden;
    border: none;
    padding: 0;
    background: var(--surface-2);
    cursor: pointer;
  }
  .ep-thumb:disabled { cursor: default; }
  .ep-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: transform 500ms var(--ease);
  }
  .ep-thumb img.fallback { opacity: 0.45; }
  .ep:hover .ep-thumb:not(:disabled) img { transform: scale(1.05); }
  .ep.missing .ep-thumb img { filter: grayscale(1) brightness(0.45); }
  .jp-sub-badge {
    flex: none;
    height: 20px;
    padding: 0 7px;
    border-radius: 5px;
    border: 1px solid color-mix(in srgb, var(--coral) 45%, transparent);
    background: color-mix(in srgb, var(--coral) 14%, transparent);
    color: var(--coral-hi);
    font-family: var(--font-jp);
    font-size: 11px;
    font-weight: 700;
    line-height: 1;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease);
  }
  .jp-sub-badge:hover {
    background: color-mix(in srgb, var(--coral) 26%, transparent);
  }
  .jp-sub-badge.pack {
    border-style: dashed;
    background: transparent;
    color: var(--text-3);
    border-color: var(--border-strong);
  }
  .play-ov {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg) 45%, transparent);
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease);
  }
  .play-ov.active {
    opacity: 1;
    background: color-mix(in srgb, var(--bg) 60%, transparent);
  }
  .play-ov .spinner {
    width: 26px;
    height: 26px;
    border-width: 2.5px;
    border-color: rgba(255, 255, 255, 0.3);
    border-top-color: var(--coral);
  }
  .play-ov .eq-bars {
    background: var(--cta);
    color: var(--on-cta);
    padding: 7px 9px;
    border-radius: 12px;
    box-shadow: var(--neon-glow);
    height: 12px;
    gap: 2.5px;
  }
  .launching-badge, .playing-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .play-ov :global(svg) {
    width: 44px;
    height: 44px;
    padding: 12px;
    border-radius: 50%;
    background: var(--primary);
    color: var(--on-primary);
    box-shadow: var(--sticker);
    transform: scale(0.85);
    transition: transform var(--t-med) var(--bounce);
  }
  .ep-thumb:hover .play-ov,
  .ep-thumb:focus-visible .play-ov {
    opacity: 1;
  }
  .ep-thumb:hover .play-ov :global(svg) {
    transform: scale(1);
  }
  .seen {
    position: absolute;
    top: 7px;
    right: 7px;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgba(0, 0, 0, 0.62);
    color: var(--ok);
  }
  .ep-prog {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 3px;
    border-radius: 0;
  }
  .resume-at {
    color: var(--neon-pink);
    font-weight: 700;
  }
  .ep-body {
    flex: 1;
    min-width: 0;
    padding-top: 2px;
  }
  .ep-title-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    min-width: 0;
  }
  .ep-title-row > :global(.badge) {
    flex-shrink: 0;
    white-space: nowrap;
    margin-top: 2px;
  }
  .ep h3 {
    font-family: var(--font-display);
    font-size: 16px;
    font-weight: 500;
    line-height: 1.3;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    min-width: 0;
    flex: 0 1 auto;
  }
  .ep.watched h3 { color: var(--text-2); }
  .ep.missing h3 { color: var(--text-3); }
  .ep-jp {
    margin-top: 1px;
    font-size: 12.5px;
    color: var(--text-3);
    overflow-wrap: anywhere;
  }
  .ep-overview {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    margin-top: 6px;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
    font-size: 13px;
    line-height: 1.55;
    color: var(--text-2);
    cursor: pointer;
  }
  .ep-overview.open { display: block; }
  .ep.missing .ep-overview { color: var(--text-3); }
  .ep-meta {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 8px;
    font-size: 12px;
    color: var(--text-3);
  }
  .ep-meta span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .file-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 8px;
    border-radius: 7px;
    border: none;
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
    font-size: 11.5px;
    font-weight: 700;
    cursor: pointer;
  }
  .file-chip:hover {
    background: color-mix(in srgb, var(--ok) 24%, transparent);
  }
  .no-file { color: var(--text-3); }
  .ep-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    align-self: center;
  }
  .upto {
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease);
  }
  .ep:hover .upto { opacity: 1; }
  .watch-toggle {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    border: var(--bw) solid var(--border-strong);
    background: transparent;
    color: transparent;
    cursor: pointer;
    transition: all var(--t-fast) var(--ease);
  }
  .watch-toggle:hover {
    border-color: var(--ok);
    color: var(--ok);
  }
  .watch-toggle.on {
    background: var(--ok);
    border-color: var(--ok);
    color: #0b0b0f;
  }

  .ep-del-btn {
    color: var(--text-3);
    opacity: 0.72;
    transition: color 140ms, opacity 140ms, background 140ms;
  }
  .ep-del-btn:hover {
    color: var(--danger);
    opacity: 1;
    background: rgba(244, 63, 94, 0.12);
  }
  .storage-protected {
    border-color: rgba(16, 185, 129, 0.45);
  }
  .storage-protected :global(svg) {
    color: #34d399;
  }

  .custom-track-badge {
    padding: 1px 6px;
    border-radius: 99px;
    background: var(--coral);
    color: var(--on-coral);
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    margin-left: 2px;
  }


  .ep-subs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
  }
  .sub-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 7px;
    border-radius: 6px;
    background: var(--surface-2);
    border: 1.5px solid var(--border-strong);
    font-size: 11px;
    color: var(--text-2);
  }
  .sub-pill strong {
    color: var(--text);
    font-weight: 800;
  }
  .sub-tag {
    padding: 0 4px;
    border-radius: 4px;
    background: var(--bg-elev);
    font-size: 10px;
    font-weight: 700;
    color: var(--amber);
  }
  .sub-ext {
    color: var(--text-3);
    font-family: var(--font-mono);
  }
  .sub-offset {
    padding: 0 4px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--mint) 18%, transparent);
    color: var(--mint);
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 700;
  }
  .sub-act {
    background: var(--bg-elev);
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    padding: 1px 5px;
    font-size: 10.5px;
    font-weight: 700;
    color: var(--text-2);
    cursor: pointer;
    transition: all var(--t-fast) var(--ease);
  }
  .sub-act:hover:not(:disabled) {
    background: var(--coral);
    color: var(--on-coral);
    border-color: var(--line);
  }
  .sub-act.danger:hover {
    background: var(--danger);
    color: #fff;
  }

  .batch-expand-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 12px 16px;
    margin-bottom: 16px;
    border-radius: var(--r-md);
    background: rgba(167, 139, 250, 0.09);
    border: 1px solid rgba(167, 139, 250, 0.3);
  }
  .bec-info strong { display: block; font-size: 13.5px; }
  .bec-info small { display: block; font-size: 12px; margin-top: 2px; }
  .bec-actions { display: flex; gap: 8px; flex-wrap: wrap; }
  @media (max-width: 900px) {
    .head { gap: 20px; padding: 0 12px; }
    .poster { width: 155px; margin-top: -100px; }
    h1 { font-size: 28px; }
    .ep-thumb { width: 150px; }
  }
</style>
