<!--
  DetailsModal — Kyomi Tokyo Night anime quick-view modal (興味 · 東京ナイト).
-->
<script lang="ts">
  import { untrack } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { api, img, type EpisodeRow, type MediaDetail } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { changelogModal } from "$lib/changelogModal.svelte";
  import { detailsModal } from "$lib/detailsModal.svelte";
  import {
    cleanDescription,
    displayTitle,
    episodeProgressPct,
    epTitle,
    formatLabel,
    franchiseLabel,
    seasonJa,
    seasonLabel,
    statusLabel,
  } from "$lib/format";
  import {
    JA,
    jaEpisode,
    jaEpisodeCount,
    jaFormat,
    jaGenre,
    jaRemaining,
    jaSeason,
    jaStatus,
    japaneseTitle,
  } from "$lib/ja";
  import {
    computeNextUp,
    getCachedMediaDetail,
    setCachedMediaDetail,
  } from "$lib/mediaDetail.svelte";
  import Icon from "./Icon.svelte";
  import Ja from "./Ja.svelte";
  import JimakuDialog from "./JimakuDialog.svelte";

  const JA_LOCAL = {
    fullPage: "詳しく見る",
    retry: "再試行",
  } as const;

  let viewId = $state<number | null>(null);
  let d = $state<MediaDetail | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let anilistSaving = $state(false);
  let dialogEl = $state<HTMLDivElement | undefined>();
  let epRangeIdx = $state<number | null>(null);
  let showAllEpisodes = $state(false);
  let jimakuTarget = $state<{ epKey: string; epNumber: number | null; hasVideo: boolean } | null>(null);
  let reqSeq = 0;

  const EP_WINDOW_THRESHOLD = 120;
  const EP_PAGE_SIZE = 100;

  $effect(() => {
    const id = detailsModal.anilistId;
    viewId = id;
    epRangeIdx = null;
    showAllEpisodes = false;
    if (id === null) {
      d = null;
      error = null;
    }
  });

  async function load(target: number) {
    const seq = ++reqSeq;
    const cached = getCachedMediaDetail(target);
    if (cached) d = cached;
    else if (d?.anilistId !== target) d = null;
    loading = !d;
    error = null;
    try {
      const res = await api.getMediaDetail(target);
      setCachedMediaDetail(res);
      if (seq === reqSeq) d = res;
    } catch (e) {
      if (seq === reqSeq && !d) error = String(e);
    } finally {
      if (seq === reqSeq) loading = false;
    }
  }

  $effect(() => {
    void app.version;
    const id = viewId;
    if (id !== null) untrack(() => load(id));
  });

  const open = $derived(detailsModal.anilistId !== null);
  const card = $derived(viewId !== null ? (app.cards.find((c) => c.anilistId === viewId) ?? null) : null);
  const head = $derived(d ?? card);

  const regular = $derived(d?.episodeList.filter((e) => !e.isSpecial) ?? []);
  const specials = $derived(d?.episodeList.filter((e) => e.isSpecial) ?? []);
  const owned = $derived(regular.filter((e) => e.files.length > 0).length);
  const totalEps = $derived(Math.max(d?.episodes ?? 0, regular.length));
  const nextUp = $derived(computeNextUp(d, false));
  const ctaEp = $derived(nextUp ?? regular.find((e) => e.files.length > 0) ?? null);
  const rewatch = $derived(!nextUp && !!ctaEp);
  const playingKey = $derived(
    d && app.nowPlaying && app.nowPlaying.anilistId === d.anilistId ? app.nowPlaying.epKey : null,
  );
  const banner = $derived(head ? (img(head.bannerPath, head.bannerUrl) ?? img(head.coverPath, head.coverUrl)) : null);
  const bannerIsCover = $derived(!!head && !head.bannerPath && !head.bannerUrl);
  const description = $derived(cleanDescription(d?.description ?? card?.description));
  const seasons = $derived(app.groupSeasons && d && d.franchise.length > 1 ? d.franchise : []);
  const subLangs = $derived(
    [...new Set(regular.flatMap((e) => (e.subtitles ?? []).map((s) => s.lang.toUpperCase())))].sort(),
  );
  const accent = $derived(head?.coverColor || "#a78bfa");
  const mainTitle = $derived(head ? displayTitle(head) : "");
  const jaVerticalTitle = $derived(head ? japaneseTitle(head.titleNative, head.synonyms) : null);
  const eyebrowTitle = $derived.by(() => {
    if (!head) return null;
    const candidate = jaVerticalTitle ?? head.titleNative;
    if (!candidate) return null;
    return candidate.trim().toLowerCase() === mainTitle.trim().toLowerCase() ? null : candidate;
  });
  const titleId = "dm-title";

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
    if (nextUp) {
      const pos = regular.findIndex((e) => e.epKey === nextUp.epKey);
      if (pos >= 0) return Math.floor(pos / EP_PAGE_SIZE);
    }
    return 0;
  });

  const visibleRegular = $derived.by(() => {
    if (showAllEpisodes || epRanges.length === 0) return regular;
    const r = epRanges[activeEpRangeIdx] ?? epRanges[0];
    return regular.slice(r.start, r.end);
  });

  const remaining = (e: EpisodeRow) =>
    e.progressPos && e.progressDur ? Math.max(0, e.progressDur - e.progressPos) : 0;
  const pad = (n: number) => String(n).padStart(2, "0");
  const showBatchDl = $derived(d ? app.batchDownloadFor(d.anilistId) : null);
  let batchExpanding = $state(false);

  async function expandBatchFromModal(mode: "next_n" | "all_remaining", count?: number) {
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

  async function playOrDownload(e: EpisodeRow) {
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

  async function addToPlanning() {
    if (!d || anilistSaving) return;
    anilistSaving = true;
    try {
      const updated = await api.anilistUpdateEntry({ anilistId: d.anilistId, status: "PLANNING" });
      d.anilistStatus = updated.status;
      setCachedMediaDetail(d);
      app.toast(`Added ${displayTitle(d)} to your AniList Planning`, "info", 3500);
    } catch (e) {
      app.toast(String(e), "error", 6000);
    } finally {
      anilistSaving = false;
    }
  }

  const reduceMotion =
    typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const dur = (ms: number) => (reduceMotion ? 0 : ms);

  $effect(() => {
    if (!open) return;
    const main = document.getElementById("main-scroll");
    if (!main) return;
    const prev = main.style.overflowY;
    main.style.overflowY = "hidden";
    return () => {
      main.style.overflowY = prev;
    };
  });

  function onKeydown(ev: KeyboardEvent) {
    if (!open || jimakuTarget || app.downloadTarget || app.mobileTarget || app.onboardingModalOpen || changelogModal.visible) {
      return;
    }
    if (ev.key === "Escape") {
      ev.preventDefault();
      ev.stopImmediatePropagation();
      detailsModal.close();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if open}
  <div class="dm-root" style:--dm-accent={accent}>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="dm-scrim" onclick={() => detailsModal.close()} transition:fade|local={{ duration: dur(200) }}>
      <div class="dm-ambient" aria-hidden="true"></div>
    </div>

    <div
      class="dm-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      aria-busy={loading}
      tabindex="-1"
      bind:this={dialogEl}
      transition:scale|local={{ duration: dur(240), start: 0.96, opacity: 0, easing: cubicOut }}
    >
      <button class="dm-close" onclick={() => detailsModal.close()} aria-label="Close" title="Close">
        <Icon name="x" size={18} stroke={2.4} />
      </button>

      <div class="dm-scroll">
        <header class="dm-banner">
          {#if banner}
            <img src={banner} alt="" class:cover-fallback={bannerIsCover} decoding="async" />
          {:else}
            <div class="dm-banner-skel skeleton"></div>
          {/if}
          <div class="dm-banner-shade"></div>
          {#if jaVerticalTitle}
            <Ja text={jaVerticalTitle} class="tategaki dm-tategaki" />
          {/if}

          <div class="dm-hero">
            {#if head}
              {#if eyebrowTitle}<Ja text={eyebrowTitle} block class="neon-text dm-native" />{/if}
              <h2 id={titleId} class="dm-title">{mainTitle}</h2>
            {:else}
              <h2 id={titleId} class="dm-title sr-only">Loading</h2>
            {/if}

            <div class="dm-actions">
              {#if d && ctaEp}
                {@const launching = app.isLaunching(d.anilistId, ctaEp.epKey)}
                {@const playingNow = app.isPlaying(d.anilistId, ctaEp.epKey)}
                {@const isMovie = d.format === "MOVIE"}
                {@const verb = ctaEp.progressPos ? "Resume" : rewatch ? "Watch again" : "Play"}
                <button
                  class="btn btn-cta dm-cta"
                  class:launching
                  disabled={launching}
                  onclick={() => playOrDownload(ctaEp!)}
                >
                  {#if launching}
                    <span class="spinner dm-spin" aria-hidden="true"></span> Launching…
                  {:else if playingNow}
                    <span class="eq-bars" aria-hidden="true"><span class="eq-bar"></span><span class="eq-bar"></span><span class="eq-bar"></span></span>
                    Now Playing
                  {:else}
                    <Icon name="play" size={16} fill />
                    {verb}{isMovie ? "" : ` EP ${pad(ctaEp.number)}`}
                    {#if ctaEp.progressPos && remaining(ctaEp) > 0}
                      <Ja text={`· ${jaRemaining(remaining(ctaEp))}`} class="dm-cta-ja" />
                    {/if}
                  {/if}
                </button>
              {:else if d}
                <button
                  class="btn btn-cta dm-cta"
                  onclick={() =>
                    app.openDownloadModal({
                      anilistId: d!.anilistId,
                      title: displayTitle(d!),
                      episodeNumber: regular[0]?.number ?? null,
                      epKey: regular[0]?.epKey ?? null,
                      detail: d,
                    })}
                >
                  <Icon name="download" size={16} /> Download Releases
                </button>
              {/if}

              {#if d}
                <button
                  class="dm-round"
                  onclick={() =>
                    app.openDownloadModal({
                      anilistId: d!.anilistId,
                      title: displayTitle(d!),
                      episodeNumber: null,
                      epKey: null,
                      detail: d,
                    })}
                  aria-label="Search releases & batches"
                  title="Search qBittorrent / RSS / SeaDex releases"
                >
                  <Icon name="download" size={17} />
                </button>

                {#if owned > 0}
                  <button
                    class="dm-round"
                    onclick={() =>
                      (jimakuTarget = {
                        epKey: ctaEp?.epKey ?? regular[0]?.epKey ?? "1",
                        epNumber: ctaEp?.number ?? regular[0]?.number ?? null,
                        hasVideo: true,
                      })}
                    aria-label="Choose Japanese subtitles (Jimaku)"
                    title="Browse & replace Japanese .ja sidecar subtitles from Jimaku"
                  >
                    <Icon name="subtitles" size={17} />
                  </button>

                  <button
                    class="dm-round"
                    onclick={() => app.openMobileModal(d!, displayTitle(d!))}
                    aria-label="Send to Mobile"
                    title="Send episodes & synced .ja sidecars to Kyomi Mobile over Wi-Fi"
                  >
                    <Icon name="smartphone" size={17} />
                  </button>
                {/if}
              {/if}

              {#if d && app.anilist?.connected && !d.anilistStatus}
                <button
                  class="dm-round"
                  onclick={addToPlanning}
                  disabled={anilistSaving}
                  aria-label="Add to AniList Planning"
                  title="Add to AniList Planning"
                >
                  {#if anilistSaving}<span class="spinner spinner-sm"></span>{:else}<Icon name="plus" size={18} />{/if}
                </button>
              {/if}

              {#if viewId !== null}
                <a class="dm-round" href={`/anime/${viewId}`} aria-label="Open full page" title="Open full page">
                  <Icon name="external" size={17} />
                </a>
              {/if}
            </div>
          </div>
        </header>

        <div class="dm-body">
          {#if error && !d}
            <div class="dm-state" role="alert">
              <Icon name="alert" size={28} />
              <p><strong>Couldn't load this anime</strong> <Ja text={JA.states.error} class="ja-sub" /></p>
              <p class="muted small">{error}</p>
              <button class="btn btn-glass btn-pill" onclick={() => viewId !== null && load(viewId)}>
                <Icon name="refresh" size={15} /> Retry <Ja text={JA_LOCAL.retry} class="ja-sub" />
              </button>
            </div>
          {:else if !d}
            <div class="dm-loading" role="status">
              <span class="tn-label loading-label">
                <span class="spinner spinner-sm"></span>
                <span>Loading…</span>
              </span>
            </div>
          {:else}
            <div class="dm-meta">
              {#if d.averageScore}
                <span class="dm-score"><Icon name="star" size={12} fill /> {(d.averageScore / 10).toFixed(1)}</span>
              {/if}
              {#if d.season || d.seasonYear}
                <Ja text={jaSeason(d.season, d.seasonYear)} label={seasonLabel(d.season, d.seasonYear)} essential class="dm-meta-item" />
              {/if}
              {#if d.format}
                <Ja text={jaFormat(d.format)} label={formatLabel(d.format)} essential class="dm-meta-item" />
              {/if}
              {#if d.episodes && d.format !== "MOVIE"}
                <Ja text={jaEpisodeCount(d.episodes)} label={`${d.episodes} episodes`} essential class="dm-meta-item" />
              {/if}
              {#if d.studios.length}<span class="tn-label">{d.studios[0]}</span>{/if}
              {#if d.status}
                <span class="dm-status" class:airing={d.status === "RELEASING"}>{statusLabel(d.status)}</span>
              {/if}
            </div>

            <div class="dm-cols">
              <div class="dm-synopsis">
                {#if description}<p>{description}</p>{:else}<p class="muted">No synopsis available.</p>{/if}
              </div>
              <dl class="dm-facts">
                {#if d.genres.length}
                  <dt class="tn-label">Genres</dt>
                  <dd>
                    <ul class="dm-genres">
                      {#each d.genres as g (g)}
                        <li class="genre">{g}{#if jaGenre(g)}<Ja text={` · ${jaGenre(g)}`} class="genre-ja" />{/if}</li>
                      {/each}
                    </ul>
                  </dd>
                {/if}
                <dt class="tn-label">Local files</dt>
                <dd>{owned} / {totalEps || "?"} episodes</dd>
                {#if subLangs.length}
                  <dt class="tn-label">Sidecars</dt>
                  <dd>{subLangs.join(" · ")} synced</dd>
                {/if}
              </dl>
            </div>

            {#if regular.length > 0}
              <section class="dm-section" aria-labelledby="dm-eps-h">
                <div class="dm-section-head">
                  <h3 id="dm-eps-h">
                    {d.format === "MOVIE" ? "Movie" : "Episodes"}
                    <Ja text={JA.rows.episodes} class="ja-sub" />
                  </h3>
                  {#if seasons.length > 1}
                    <div class="dm-seasons no-scrollbar" role="group" aria-label="Seasons">
                      {#each seasons as s (s.anilistId)}
                        {@const current = s.anilistId === d.anilistId}
                        <button
                          class="dm-season"
                          class:active={current}
                          onclick={() => {
                            epRangeIdx = null;
                            showAllEpisodes = false;
                            viewId = s.anilistId;
                          }}
                        >
                          <Ja text={seasonJa(s, seasons)} class="dm-season-ja" />
                          <span>{franchiseLabel(s, seasons[0])}</span>
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>

                {#if epRanges.length > 0}
                  <div class="dm-ep-ranges">
                    <div class="dm-seasons no-scrollbar">
                      {#each epRanges as r (r.idx)}
                        <button
                          type="button"
                          class="dm-season"
                          class:active={!showAllEpisodes && activeEpRangeIdx === r.idx}
                          onclick={() => {
                            showAllEpisodes = false;
                            epRangeIdx = r.idx;
                          }}
                        >
                          <span>EP {r.label}</span>
                        </button>
                      {/each}
                    </div>
                  </div>
                {/if}

                {#if showBatchDl && (showBatchDl.pausedEpisodes.length > 0 || showBatchDl.nextPriorityEpisode !== null)}
                  <div class="dm-batch-banner">
                    <div class="dm-bb-info">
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
                        {#if showBatchDl.pausedEpisodes.length > 0}· {showBatchDl.pausedEpisodes.length} paused (click any episode below to grab it){/if}
                      </small>
                    </div>
                    {#if showBatchDl.pausedEpisodes.length > 0}
                      <div class="dm-bb-actions">
                        <button
                          type="button"
                          class="btn btn-sm"
                          disabled={batchExpanding}
                          onclick={() => expandBatchFromModal("next_n", 3)}
                        >
                          + Next {Math.min(3, showBatchDl.pausedEpisodes.length)}
                        </button>
                        {#if showBatchDl.pausedEpisodes.length > 3}
                          <button
                            type="button"
                            class="btn btn-sm"
                            disabled={batchExpanding}
                            onclick={() => expandBatchFromModal("next_n", 10)}
                          >
                            + Next {Math.min(10, showBatchDl.pausedEpisodes.length)}
                          </button>
                        {/if}
                        <button
                          type="button"
                          class="btn btn-primary btn-sm"
                          disabled={batchExpanding}
                          onclick={() => expandBatchFromModal("all_remaining")}
                        >
                          Download Remaining ({showBatchDl.pausedEpisodes.length})
                        </button>
                      </div>
                    {/if}
                  </div>
                {/if}

                <ol class="dm-eps">
                  {#each visibleRegular as e (e.epKey)}
                    {@const has = e.files.length > 0}
                    {@const isNext = nextUp?.epKey === e.epKey}
                    {@const thumb = img(e.thumbPath, e.thumbUrl) ?? banner}
                    {@const launchingThis = app.isLaunching(d.anilistId, e.epKey)}
                    {@const playingThis = playingKey === e.epKey}
                    {@const pct = e.watchedAt ? 100 : episodeProgressPct(e)}
                    {@const epLive = !has && !e.isSpecial ? app.episodeDownloadState(d.anilistId, e.number, e.epKey) : null}
                    {@const isPausedInBatch = !has && (epLive ? epLive.isPaused : !!showBatchDl?.pausedEpisodes?.includes(e.number))}
                    {@const isPriorityNext = !has && (epLive ? epLive.isMaxPriority : showBatchDl?.nextPriorityEpisode === e.number && showBatchDl?.anilistId === d.anilistId)}
                    <li class="dm-ep" class:next={isNext} class:missing={!has} class:watched={!!e.watchedAt}>
                      <button
                        class="dm-ep-btn"
                        onclick={() => playOrDownload(e)}
                        aria-label={has ? `Play episode ${e.number}` : `Download episode ${e.number}`}
                      >
                        <span class="dm-ep-num" aria-hidden="true">
                          <span class="tn-label">{e.isSpecial ? "SP" : "EP"} {pad(e.number)}</span>
                          <Ja text={jaEpisode(e.number)} class="dm-ep-ja" />
                        </span>
                        <span class="dm-ep-thumb">
                          {#if thumb}<img src={thumb} alt="" loading="lazy" decoding="async" />{/if}
                          <span class="dm-play" class:active={launchingThis || playingThis}>
                            {#if launchingThis}
                              <span class="spinner spinner-sm"></span>
                            {:else if playingThis}
                              <span class="eq-bars"><span class="eq-bar"></span><span class="eq-bar"></span><span class="eq-bar"></span></span>
                            {:else}
                              <span class="dm-play-dot"><Icon name={has ? "play" : "download"} size={15} fill={has} /></span>
                            {/if}
                          </span>
                          {#if e.watchedAt}<span class="dm-seen"><Icon name="check" size={11} stroke={3} /></span>{/if}
                          {#if epLive && !epLive.isPaused}
                            <span class="neon-progress dm-ep-prog"><span style:width={`${Math.round(epLive.progress * 100)}%`}></span></span>
                          {:else if pct > 0}
                            <span class="neon-progress dm-ep-prog"><span style:width={`${pct}%`}></span></span>
                          {/if}
                        </span>
                        <span class="dm-ep-body">
                          <span class="dm-ep-title-row">
                            <span class="dm-ep-title">{epTitle(e)}</span>
                            {#if e.subtitles.some((s) => s.lang === "ja" || s.lang === "jpn")}
                              <span class="ja-tag">日本語</span>
                            {/if}
                          </span>
                          {#if isPausedInBatch}
                            <span class="dm-ep-missing">Paused in batch · Click to download now</span>
                          {:else if isPriorityNext && epLive}
                            <span class="tn-label dm-upnext">Downloading next · {Math.round(epLive.progress * 100)}%</span>
                          {:else if isPriorityNext}
                            <span class="tn-label dm-upnext">Downloading next (Maximal priority)</span>
                          {:else if epLive && epLive.progress > 0.002}
                            <span class="tn-label dm-upnext">Pre-fetching · {Math.round(epLive.progress * 100)}%</span>
                          {:else if epLive}
                            <span class="dm-ep-missing">Queued in batch</span>
                          {:else if isNext}
                            <span class="tn-label dm-upnext">{e.progressPos ? "Resume" : "Up next"}</span>
                          {:else if !has}
                            <span class="dm-ep-missing">Click to find release in qBittorrent</span>
                          {/if}
                          {#if e.overview}<span class="dm-ep-ov">{e.overview}</span>{/if}
                        </span>
                      </button>
                      {#if has}
                        <button
                          type="button"
                          class="dm-ep-sub-btn"
                          onclick={() => (jimakuTarget = { epKey: e.epKey, epNumber: e.number, hasVideo: true })}
                          title="Choose or replace Japanese subtitle file from Jimaku"
                        >
                          <Icon name="subtitles" size={13} />
                          {e.subtitles.some((s) => s.lang === "ja" || s.lang === "jpn") ? "Change Sub" : "Subs"}
                        </button>
                      {/if}
                    </li>
                  {/each}
                </ol>
                {#if specials.length || d.extras.length}
                  <a class="dm-more-link" href={`/anime/${d.anilistId}`}>
                    Specials, extras &amp; sidecars on the full page <Icon name="chevron-right" size={14} />
                  </a>
                {/if}
              </section>
            {/if}

            <div class="dm-foot">
              <a class="btn btn-glass btn-pill" href={`/anime/${d.anilistId}`}>
                Open full page <Ja text={JA_LOCAL.fullPage} class="ja-sub" />
                <Icon name="chevron-right" size={14} />
              </a>
            </div>
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

{#if jimakuTarget && d}
  <JimakuDialog
    anilistId={d.anilistId}
    title={displayTitle(d)}
    episodeNumber={jimakuTarget.epNumber}
    epKey={jimakuTarget.epKey}
    hasLocalVideo={jimakuTarget.hasVideo}
    onclose={() => (jimakuTarget = null)}
    ondownloaded={() => {
      if (viewId !== null) void load(viewId);
    }}
  />
{/if}

<style>
  .dm-root { position: fixed; inset: 0; z-index: 900; display: grid; place-items: center; padding: 24px; }
  .dm-scrim { position: absolute; inset: 0; background: rgba(5, 6, 12, 0.82); }
  .dm-ambient {
    position: absolute;
    left: 50%; top: 45%;
    width: min(1150px, 120vw); height: 84vh;
    transform: translate(-50%, -50%);
    background: radial-gradient(closest-side, color-mix(in srgb, var(--dm-accent) 28%, transparent) 0%, transparent 100%);
    pointer-events: none;
  }
  .dm-modal {
    position: relative;
    width: min(880px, 94vw);
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-radius: var(--r-xl);
    background: rgba(14, 16, 26, 0.97);
    border: 1px solid var(--glass-hairline);
    box-shadow: 0 40px 120px -20px rgba(0, 0, 0, 0.85);
    outline: none;
  }
  .dm-scroll { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; }
  .dm-close {
    position: absolute;
    top: 14px; right: 22px; z-index: 5;
    width: 40px; height: 40px;
    display: grid; place-items: center;
    border-radius: 50%;
    border: 1px solid var(--glass-hairline);
    background: var(--glass-tn);
    color: var(--text);
    cursor: pointer;
  }
  .dm-banner { position: relative; height: clamp(280px, 44vh, 400px); overflow: hidden; }
  .dm-banner img {
    position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: center 25%;
    -webkit-mask-image: linear-gradient(180deg, #000 0%, #000 45%, transparent 100%);
    mask-image: linear-gradient(180deg, #000 0%, #000 45%, transparent 100%);
  }
  .dm-banner img.cover-fallback { filter: blur(10px) brightness(0.75); transform: scale(1.1); }
  .dm-banner-shade {
    position: absolute; inset: 0;
    background: linear-gradient(0deg, rgba(14, 16, 26, 0.65) 0%, transparent 80%);
    pointer-events: none;
  }
  .dm-banner :global(.dm-tategaki) {
    position: absolute; right: 24px; top: 72px;
    height: fit-content;
    max-height: calc(100% - 160px);
    overflow: hidden;
    padding: 12px 7px;
    border-radius: var(--r-pill);
    background: rgba(8, 9, 16, 0.5);
    font-size: 14px;
    line-height: 1.25;
    color: rgba(244, 242, 255, 0.82);
  }
  .dm-hero {
    position: absolute; left: 32px; right: 72px; bottom: 24px;
    display: flex; flex-direction: column; align-items: flex-start; gap: 4px;
  }
  .dm-title { font-size: clamp(26px, 3.4vw, 38px); font-weight: 800; color: #fff; }
  .dm-actions { display: flex; align-items: center; gap: 10px; margin-top: 14px; flex-wrap: wrap; }
  .dm-cta { height: 46px; padding: 0 24px; font-size: 15px; }
  .dm-round {
    width: 44px; height: 44px;
    display: grid; place-items: center;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.18);
    background: var(--glass-tn);
    color: var(--text);
    cursor: pointer;
  }
  .dm-round:hover { background: var(--surface-3); box-shadow: var(--neon-glow); }
  .dm-body { padding: 8px 32px 32px; }
  .dm-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; color: var(--text-2); font-size: 13.5px; }
  .dm-score {
    display: inline-flex; align-items: center; gap: 5px;
    height: 26px; padding: 0 10px; border-radius: var(--r-pill);
    background: rgba(251, 191, 36, 0.14); color: var(--amber); font-weight: 700;
  }
  .dm-status {
    display: inline-flex; align-items: center; height: 24px; padding: 0 10px;
    border-radius: var(--r-pill); background: var(--surface-3); color: var(--text); font-size: 12.5px; font-weight: 600;
  }
  .dm-status.airing { background: rgba(52, 211, 153, 0.16); color: var(--ok); }
  .dm-cols { display: grid; grid-template-columns: minmax(0, 1.7fr) minmax(0, 1fr); gap: 32px; margin-top: 20px; }
  .dm-synopsis p { color: var(--text); opacity: 0.88; line-height: 1.65; font-size: 14.5px; white-space: pre-line; }
  .dm-facts { display: grid; grid-template-columns: auto 1fr; gap: 10px 14px; margin: 0; font-size: 13.5px; align-content: start; }
  .dm-facts dd { margin: 0; color: var(--text); }
  .dm-genres { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: 6px 8px; }
  .dm-genres .genre { padding: 2px 10px; border-radius: var(--r-pill); background: var(--surface-2); font-size: 12.5px; }
  .dm-section { margin-top: 34px; }
  .dm-section-head { display: flex; align-items: center; justify-content: space-between; gap: 16px; flex-wrap: wrap; margin-bottom: 14px; }
  .dm-seasons { display: flex; gap: 4px; padding: 4px; border-radius: var(--r-pill); background: var(--glass-tn); overflow-x: auto; }
  .dm-season {
    flex: none; display: inline-flex; align-items: center; gap: 6px;
    height: 34px; padding: 0 14px; border: none; border-radius: var(--r-pill);
    background: transparent; color: var(--text-2); font-size: 13px; font-weight: 600; cursor: pointer;
  }
  .dm-season.active { background: rgba(167, 139, 250, 0.24); color: var(--text); }
  .dm-eps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .dm-ep { display: flex; align-items: center; gap: 8px; }
  .dm-ep-btn {
    flex: 1; min-width: 0; display: grid; grid-template-columns: 64px 176px minmax(0, 1fr);
    align-items: center; gap: 18px; padding: 12px 14px;
    border: none; border-radius: var(--r-md); background: transparent; color: inherit; text-align: left; cursor: pointer;
  }
  .dm-ep-sub-btn {
    flex: none; display: inline-flex; align-items: center; gap: 5px;
    height: 30px; padding: 0 10px; margin-right: 6px;
    border-radius: var(--r-pill); border: 1px solid var(--line);
    background: var(--surface-2); color: var(--text-2);
    font-size: 11.5px; font-weight: 700; cursor: pointer;
    opacity: 0.78; transition: opacity 140ms, border-color 140ms, color 140ms;
  }
  .dm-ep:hover .dm-ep-sub-btn, .dm-ep-sub-btn:hover { opacity: 1; border-color: var(--neon-violet); color: var(--text); }
  .dm-ep-btn:hover { background: var(--surface-2); }
  .dm-ep.next .dm-ep-btn { background: rgba(167, 139, 250, 0.12); box-shadow: inset 0 0 0 1px rgba(167, 139, 250, 0.35); }
  .dm-ep-num { display: flex; flex-direction: column; gap: 2px; }
  .dm-ep-thumb { position: relative; aspect-ratio: 16 / 9; border-radius: var(--r-sm); overflow: hidden; background: var(--surface-2); }
  .dm-ep-thumb img { width: 100%; height: 100%; object-fit: cover; }
  .dm-ep.missing .dm-ep-thumb img { filter: grayscale(0.7) brightness(0.6); }
  .dm-play { position: absolute; inset: 0; display: grid; place-items: center; background: rgba(8, 9, 16, 0.45); opacity: 0; transition: opacity 140ms; }
  .dm-play.active, .dm-ep-btn:hover .dm-play { opacity: 1; }
  .dm-play-dot { width: 38px; height: 38px; display: grid; place-items: center; border-radius: 50%; background: var(--primary); color: var(--on-primary); }
  .dm-seen { position: absolute; top: 6px; right: 6px; width: 20px; height: 20px; display: grid; place-items: center; border-radius: 50%; background: rgba(0, 0, 0, 0.6); color: var(--ok); }
  .dm-ep-prog { position: absolute; left: 0; right: 0; bottom: 0; border-radius: 0; }
  .dm-ep-body { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .dm-ep-title-row { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; }
  .dm-ep-title { font-size: 15px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ja-tag {
    flex: none; font-size: 10.5px; font-weight: 700; padding: 1px 7px; border-radius: var(--r-pill);
    background: rgba(52, 211, 153, 0.16); color: var(--ok);
  }
  .dm-upnext { color: var(--neon-pink); }
  .dm-ep-missing { font-size: 12px; color: var(--text-2); }
  .dm-ep-ov {
    font-size: 13px; color: var(--text-2);
    display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
  }
  .dm-more-link { display: inline-flex; align-items: center; gap: 4px; margin-top: 12px; font-size: 13px; font-weight: 600; color: var(--text-2); }
  .dm-batch-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 14px;
    margin-bottom: 12px;
    border-radius: var(--r-md);
    background: rgba(167, 139, 250, 0.09);
    border: 1px solid rgba(167, 139, 250, 0.3);
  }
  .dm-bb-info strong { display: block; font-size: 13px; }
  .dm-bb-info small { display: block; font-size: 11.5px; margin-top: 2px; }
  .dm-bb-actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .dm-foot { display: flex; justify-content: center; margin-top: 28px; }
  .dm-state, .dm-loading { padding: 30px 0; text-align: center; }
</style>
