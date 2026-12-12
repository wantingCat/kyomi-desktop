<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { api, events, img, type ImmersionOverview } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { displayTitle, formatDuration } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import KyomiLogo from "$lib/components/KyomiLogo.svelte";
  import { JA, jaStreak, jaDuration } from "$lib/ja";

  let overview = $state<ImmersionOverview | null>(null);
  let loading = $state(true);
  let chartDays = $state<14 | 30>(14);

  let goalModalOpen = $state(false);
  let goalInputMinutes = $state(60);
  let logModalOpen = $state(false);
  let logMinutes = $state(24);
  let logLabel = $state("");
  let logAnilistId = $state<number | null>(null);
  let logAnimeFilter = $state("");
  let submittingLog = $state(false);

  onMount(() => {
    let disposed = false;
    let unsubImmersion: (() => void) | undefined;

    void loadOverview();

    events
      .onImmersionChanged(() => {
        if (!disposed) void loadOverview(true);
      })
      .then((u) => {
        if (disposed) u();
        else unsubImmersion = u;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unsubImmersion?.();
    };
  });

  async function loadOverview(silent = false) {
    if (!silent) loading = true;
    try {
      const data = await api.getImmersionOverview();
      overview = data;
      goalInputMinutes = data.dailyGoalMinutes || 60;
    } catch (e) {
      if (!silent) app.toast(`Failed to load immersion stats: ${e}`, "error");
    } finally {
      if (!silent) loading = false;
    }
  }

  let chartPoints = $derived.by(() => {
    if (!overview) return [];
    const pts = overview.dailyActivity;
    return chartDays === 14 ? pts.slice(-14) : pts;
  });

  let maxChartSeconds = $derived.by(() => {
    const goalSec = (overview?.dailyGoalMinutes ?? 60) * 60;
    const peak = chartPoints.reduce((m, p) => Math.max(m, p.activeSeconds), 0);
    return Math.max(goalSec, peak, 1800);
  });

  let goalProgressPct = $derived.by(() => {
    if (!overview) return 0;
    const goalSec = Math.max(300, overview.dailyGoalMinutes * 60);
    return Math.min(100, Math.round((overview.todayImmersionSec / goalSec) * 100));
  });

  let logAnimeOptions = $derived.by(() => {
    const q = logAnimeFilter.trim().toLowerCase();
    const matched = q
      ? app.cards.filter((c) => {
          const t = `${c.titleEnglish ?? ""} ${c.titleRomaji ?? ""} ${c.titleNative ?? ""}`.toLowerCase();
          return t.includes(q);
        })
      : app.cards;
    const capped = matched.slice(0, 100);
    if (logAnilistId !== null && !capped.some((c) => c.anilistId === logAnilistId)) {
      const selected = app.cards.find((c) => c.anilistId === logAnilistId);
      if (selected) return [selected, ...capped];
    }
    return capped;
  });

  function formatHoursDecimal(seconds: number): string {
    return (Math.max(0, seconds) / 3600).toFixed(1);
  }

  function formatBarDuration(seconds: number): string {
    if (seconds <= 0) return "";
    if (seconds < 60) return "<1m";
    const mins = Math.round(seconds / 60);
    if (mins < 60) return `${mins}m`;
    const hrs = mins / 60;
    return Number.isInteger(hrs) ? `${hrs}h` : `${hrs.toFixed(1)}h`;
  }

  async function saveDailyGoal() {
    try {
      const saved = await api.setImmersionDailyGoal(goalInputMinutes);
      if (overview) overview.dailyGoalMinutes = saved;
      goalModalOpen = false;
      app.toast(`Daily immersion goal set to ${saved} minutes`, "info");
    } catch (e) {
      app.toast(`Failed to save goal: ${e}`, "error");
    }
  }

  async function submitManualLog() {
    if (submittingLog) return;
    submittingLog = true;
    try {
      const selectedCard = logAnilistId
        ? app.cards.find((c) => c.anilistId === logAnilistId)
        : null;
      const effectiveLabel =
        logLabel.trim() ||
        selectedCard?.titleEnglish ||
        selectedCard?.titleRomaji ||
        "Japanese Immersion";
      await api.logManualImmersion({
        minutes: logMinutes,
        label: effectiveLabel,
        anilistId: logAnilistId,
      });
      logModalOpen = false;
      logLabel = "";
      app.toast(`Logged ${logMinutes}m of immersion time`, "info");
      await loadOverview(true);
    } catch (e) {
      app.toast(`Failed to log immersion time: ${e}`, "error");
    } finally {
      submittingLog = false;
    }
  }
</script>

<svelte:head>
  <title>Stats · Kyomi</title>
</svelte:head>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape" && (goalModalOpen || logModalOpen)) {
      e.preventDefault();
      e.stopImmediatePropagation();
      goalModalOpen = false;
      logModalOpen = false;
    }
  }}
/>

<div class="stats-page">
  <header class="st-header">
    <Ja text={JA.pages.stats.ja} class="kanji-watermark" />
    <div class="st-title-group">
      <div class="st-eyebrow">
        <Icon name="clock" size={14} />
        <span>興味 · IMMERSION ANALYTICS</span>
      </div>
      <h1>Immersion Stats <Ja text={JA.pages.stats.ja} class="ja-sub" /></h1>
      <p class="st-subtitle">
        Track active anime watch hours, daily streaks, and immersion velocity across your library.
      </p>
    </div>

    <div class="st-header-actions">
      <button
        type="button"
        class="st-btn"
        onclick={() => goto("/study")}
      >
        <Icon name="book-open" size={15} />
        <span>Open Study Hub</span>
        {#if overview && overview.dueWordsCount > 0}
          <span class="due-chip">{overview.dueWordsCount} due</span>
        {/if}
      </button>

      <button
        type="button"
        class="st-btn"
        onclick={() => (goalModalOpen = true)}
        title="Set your daily immersion target"
      >
        <Icon name="clock" size={15} />
        <span>Goal: {overview?.dailyGoalMinutes ?? 60}m/day</span>
      </button>

      <button
        type="button"
        class="st-btn primary"
        onclick={() => (logModalOpen = true)}
      >
        <Icon name="plus" size={15} />
        <span>Log Immersion Time</span>
      </button>
    </div>
  </header>

  {#if loading && !overview}
    <div class="st-loading">
      <KyomiLogo size={48} mode="loading" />
      <span>Loading immersion analytics…</span>
    </div>
  {:else if overview}
    <section class="st-metrics-grid">
      <div class="st-metric-card goal-card">
        <div class="goal-ring-wrap">
          <svg class="goal-ring" viewBox="0 0 80 80">
            <circle class="ring-bg" cx="40" cy="40" r="33" />
            <circle
              class="ring-fg"
              cx="40"
              cy="40"
              r="33"
              stroke-dasharray={2 * Math.PI * 33}
              stroke-dashoffset={2 * Math.PI * 33 * (1 - goalProgressPct / 100)}
            />
          </svg>
          <div class="ring-pct">{goalProgressPct}%</div>
        </div>
        <div class="metric-info">
          <span class="metric-label">TODAY'S IMMERSION <Ja text={JA.stats.today} class="metric-ja" /></span>
          <div class="metric-val">{formatDuration(overview.todayImmersionSec)}</div>
          {#if overview.todayImmersionSec > 0}<Ja text={jaDuration(overview.todayImmersionSec)} block class="metric-dur" />{/if}
          <div class="metric-sub">
            Daily target: <strong>{overview.dailyGoalMinutes}m</strong>
            <button type="button" class="inline-link" onclick={() => (goalModalOpen = true)}>Edit</button>
          </div>
        </div>
      </div>

      <div class="st-metric-card">
        <div class="metric-info">
          <span class="metric-label">IMMERSION VELOCITY <Ja text={JA.stats.week} class="metric-ja" /></span>
          <div class="metric-val">{formatDuration(overview.weekImmersionSec)} <small>this week</small></div>
          <div class="metric-sub">
            Last 30 days <Ja text={JA.stats.month} class="metric-ja" />: <strong>{formatDuration(overview.monthImmersionSec)}</strong>
          </div>
        </div>
      </div>

      <div class="st-metric-card">
        <div class="metric-info">
          <span class="metric-label">ALL-TIME IMMERSION <Ja text={JA.stats.total} class="metric-ja" /></span>
          <div class="metric-val">
            {formatHoursDecimal(overview.totalImmersionSec)} <small>hrs</small>
          </div>
          <div class="metric-sub">
            <span class="streak-pill" class:lit={overview.currentStreakDays > 0}>
              <Icon name="flame" size={12} /> {overview.currentStreakDays}d streak
              <Ja text={jaStreak(overview.currentStreakDays)} class="streak-ja" />
            </span>
            <span>· {overview.totalEpisodesCompleted} eps</span>
            <button
              type="button"
              class="inline-link"
              onclick={() => {
                try {
                  localStorage.setItem("kyomi.settings.category", "integrations");
                } catch {}
                goto("/settings");
              }}
              title="Choose which AniList custom/private list counts toward your Japanese Immersion hours"
            >
              {overview.anilistImmersionList
                ? `List: ${overview.anilistImmersionList}`
                : "Link AniList List"}
            </button>
          </div>
        </div>
      </div>

      <button type="button" class="st-metric-card clickable" onclick={() => goto("/study")}>
        <div class="metric-info">
          <span class="metric-label">STUDY &amp; VOCABULARY <Ja text={JA.pages.study.ja} class="metric-ja" /></span>
          <div class="metric-val">
            {overview.totalLookups} <small>lookups <Ja text={JA.stats.lookups} class="metric-ja" /></small>
          </div>
          <div class="metric-sub vocab-pills">
            <span class="v-dot learning">● {overview.learningWordsCount} Tracked</span>
            <span class="v-dot known">✓ {overview.knownWordsCount} Known</span>
            {#if overview.ankiMinedCount > 0}
              <span class="v-dot anki">★ {overview.ankiMinedCount} Anki</span>
            {/if}
          </div>
        </div>
      </button>
    </section>

    <section class="st-analytics-row">
      <div class="st-panel chart-panel">
        <div class="panel-head">
          <div>
            <h2>Daily Immersion Activity <Ja text={JA.stats.hours} class="ja-sub" /></h2>
            <p class="panel-sub">Active watch time per day · hover a bar for dictionary lookups</p>
          </div>
          <div class="seg-toggle">
            <button
              type="button"
              class:active={chartDays === 14}
              onclick={() => (chartDays = 14)}
            >14 Days</button>
            <button
              type="button"
              class:active={chartDays === 30}
              onclick={() => (chartDays = 30)}
            >30 Days</button>
          </div>
        </div>

        <div class="bar-chart-wrap">
          <div class="bars-plot">
            {#if overview.dailyGoalMinutes * 60 <= maxChartSeconds}
              {@const goalBottomPct = Math.min(96, ((overview.dailyGoalMinutes * 60) / maxChartSeconds) * 100)}
              <div class="goal-line" style="bottom: {goalBottomPct}%;">
                <span>Goal ({overview.dailyGoalMinutes}m)</span>
              </div>
            {/if}

            <div class="bars-grid" class:dense={chartDays === 30}>
              {#each chartPoints as pt (pt.dayKey)}
                {@const hPct = pt.activeSeconds > 0 ? Math.max(4, Math.min(100, (pt.activeSeconds / maxChartSeconds) * 100)) : 0}
                {@const metGoal = pt.activeSeconds >= overview.dailyGoalMinutes * 60}
                {@const durLabel = formatBarDuration(pt.activeSeconds)}
                <div
                  class="bar-col"
                  title={`${pt.label}: ${formatDuration(pt.activeSeconds)} immersed · ${pt.lookupCount} lookup${pt.lookupCount === 1 ? "" : "s"}`}
                >
                  <div class="bar-track">
                    {#if durLabel && chartDays === 14}
                      <span class="bar-val-label" class:met-goal={metGoal}>{durLabel}</span>
                    {/if}
                    <div
                      class="bar-fill"
                      class:met-goal={metGoal}
                      style="height: {hPct}%;"
                    ></div>
                  </div>
                </div>
              {/each}
            </div>
          </div>

          <div class="bars-dates" class:dense={chartDays === 30}>
            {#each chartPoints as pt (pt.dayKey)}
              <span class="bar-date">{pt.label.split(" ")[1]}</span>
            {/each}
          </div>
        </div>
      </div>

      <div class="st-panel anime-panel">
        <div class="panel-head">
          <div>
            <h2>Immersion by Anime <Ja text="作品別" class="ja-sub" /></h2>
            <p class="panel-sub">Time spent &amp; words looked up per series</p>
          </div>
        </div>

        {#if overview.topAnime.length === 0}
          <div class="panel-empty">
            Watch any episode in Kyomi Player or click <strong>Log Immersion Time</strong> to start tracking time per anime.
          </div>
        {:else}
          <div class="top-anime-list">
            {#each overview.topAnime.slice(0, 8) as show}
              {@const cover = img(show.coverPath, show.coverUrl)}
              <button
                type="button"
                class="top-anime-row"
                onclick={() => show.anilistId > 0 && goto(`/anime/${show.anilistId}`)}
              >
                <div class="ta-cover">
                  {#if cover}
                    <img src={cover} alt="" loading="lazy" />
                  {:else}
                    <div class="ta-fallback"><Icon name="film" size={14} /></div>
                  {/if}
                </div>
                <div class="ta-info">
                  <div class="ta-title">{show.title}</div>
                  <div class="ta-meta">
                    <span>{show.episodesWatched} ep{show.episodesWatched === 1 ? "" : "s"}</span>
                    {#if show.wordsLookedUp > 0}
                      <span>· {show.wordsLookedUp} word{show.wordsLookedUp === 1 ? "" : "s"} looked up</span>
                    {/if}
                  </div>
                </div>
                <div class="ta-time">{formatDuration(show.activeSeconds)}</div>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    </section>

    {#if overview.recentSessions.length > 0}
      <section class="st-panel recent-panel">
        <div class="panel-head">
          <div>
            <h2>Recent Watch Sessions <Ja text="最近の記録" class="ja-sub" /></h2>
            <p class="panel-sub">Latest active Japanese playback &amp; manual immersion logs</p>
          </div>
          <div class="best-streak-chip">
            <Icon name="flame" size={13} /> Best streak: <strong>{overview.bestStreakDays}d</strong>
          </div>
        </div>

        <div class="recent-grid">
          {#each overview.recentSessions.slice(0, 8) as sess (sess.id)}
            {@const cover = img(sess.coverPath, sess.coverUrl)}
            <button
              type="button"
              class="recent-card"
              onclick={() => sess.anilistId > 0 && goto(`/anime/${sess.anilistId}`)}
            >
              <div class="rc-cover">
                {#if cover}
                  <img src={cover} alt="" loading="lazy" />
                {:else}
                  <div class="ta-fallback"><Icon name="film" size={14} /></div>
                {/if}
              </div>
              <div class="rc-info">
                <div class="rc-title">{sess.sourceLabel}</div>
                <div class="rc-meta">
                  <span>{sess.dayKey}</span>
                  {#if sess.epKey && !sess.epKey.startsWith("manual:")}
                    <span>· Ep {sess.epKey}</span>
                  {/if}
                </div>
              </div>
              <div class="rc-time">{formatDuration(sess.activeSeconds)}</div>
            </button>
          {/each}
        </div>
      </section>
    {/if}
  {/if}
</div>

{#if goalModalOpen}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="st-modal-backdrop" onclick={() => (goalModalOpen = false)}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="st-modal" onclick={(e) => e.stopPropagation()}>
      <h3>Daily Immersion Goal</h3>
      <p>Set how many minutes of active Japanese immersion you aim for each day.</p>
      <div class="preset-chips">
        {#each [30, 45, 60, 90, 120, 180] as mins}
          <button
            type="button"
            class="preset-chip"
            class:active={goalInputMinutes === mins}
            onclick={() => (goalInputMinutes = mins)}
          >
            {mins}m
          </button>
        {/each}
      </div>
      <label class="modal-field">
        <span>Minutes per day</span>
        <input type="number" min="5" max="720" bind:value={goalInputMinutes} />
      </label>
      <div class="modal-actions">
        <button type="button" class="st-btn" onclick={() => (goalModalOpen = false)}>Cancel</button>
        <button type="button" class="st-btn primary" onclick={saveDailyGoal}>Save Goal</button>
      </div>
    </div>
  </div>
{/if}

{#if logModalOpen}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="st-modal-backdrop" onclick={() => (logModalOpen = false)}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="st-modal" onclick={(e) => e.stopPropagation()}>
      <h3>Log Immersion Time</h3>
      <p>
        Active playback in Kyomi is tracked automatically, or you can manually log additional Japanese immersion (e.g. mobile watching, manga, or light novels).
      </p>
      <div class="preset-chips">
        {#each [15, 24, 45, 60, 90] as mins}
          <button
            type="button"
            class="preset-chip"
            class:active={logMinutes === mins}
            onclick={() => (logMinutes = mins)}
          >
            +{mins}m
          </button>
        {/each}
      </div>
      <label class="modal-field">
        <span>Duration (minutes)</span>
        <input type="number" min="1" max="720" bind:value={logMinutes} />
      </label>
      <label class="modal-field">
        <span>Link to Anime in Library (optional)</span>
        {#if app.cards.length > 50}
          <input
            type="search"
            placeholder="Filter library anime…"
            bind:value={logAnimeFilter}
          />
        {/if}
        <select bind:value={logAnilistId}>
          <option value={null}>— General / External Immersion —</option>
          {#each logAnimeOptions as card (card.anilistId)}
            <option value={card.anilistId}>
              {displayTitle(card)}
            </option>
          {/each}
        </select>
      </label>
      <label class="modal-field">
        <span>Label / Note (optional)</span>
        <input
          type="text"
          placeholder="e.g. Kyomi Mobile session, Visual Novel, Reading..."
          bind:value={logLabel}
        />
      </label>
      <div class="modal-actions">
        <button type="button" class="st-btn" onclick={() => (logModalOpen = false)}>Cancel</button>
        <button type="button" class="st-btn primary" onclick={submitManualLog} disabled={submittingLog}>
          {submittingLog ? "Logging..." : `Log +${logMinutes}m`}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .stats-page {
    --fg: var(--text);
    --fg-muted: var(--text-2);
    --fg-subtle: var(--text-2);
    --bg-card: var(--surface);
    padding: calc(var(--nav-h) + var(--nav-inset) + 24px) 34px 64px;
    max-width: 1480px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 22px;
  }
  .st-header {
    position: relative;
    overflow: visible;
    isolation: isolate;
    padding: 14px 0 12px;
    min-height: 100px;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 20px;
    flex-wrap: wrap;
  }
  .st-eyebrow {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--font-label);
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.12em;
    color: var(--text-2);
    margin-bottom: 4px;
  }
  .st-title-group,
  .st-header-actions {
    position: relative;
    z-index: 1;
  }
  .st-title-group h1 {
    font-size: 34px;
    font-weight: 800;
    letter-spacing: -0.02em;
    margin: 0;
    color: var(--fg);
  }
  .st-subtitle {
    margin: 4px 0 0;
    font-size: 13.5px;
    color: var(--fg-muted);
  }
  .st-header-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .st-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 8px 14px;
    border-radius: var(--r-pill);
    border: 1px solid transparent;
    background: var(--surface);
    color: var(--fg);
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    transition: all 130ms ease;
  }
  .st-btn:hover { background: var(--surface-2); }
  .st-btn.primary {
    background: var(--cta);
    background-origin: border-box;
    background-clip: border-box;
    border-color: transparent;
    color: var(--on-cta);
  }
  .st-btn.primary:hover {
    background: var(--cta-hover);
    background-origin: border-box;
    background-clip: border-box;
    box-shadow: var(--neon-glow);
  }
  .due-chip {
    padding: 1px 7px;
    border-radius: 99px;
    background: rgba(167, 139, 250, 0.24);
    color: #e9d5ff;
    font-size: 11px;
    font-weight: 800;
  }
  .st-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 80px 20px;
    color: var(--fg-muted);
    font-size: 14px;
  }

  .st-metrics-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 14px;
  }
  @media (max-width: 1120px) {
    .st-metrics-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
  .st-metric-card {
    background: var(--bg-card);
    border: 1px solid transparent;
    border-radius: var(--r-md);
    box-shadow: var(--shadow-sm);
    padding: 16px 18px;
    display: flex;
    align-items: center;
    gap: 14px;
    text-align: left;
    color: inherit;
    font: inherit;
  }
  .st-metric-card.clickable {
    cursor: pointer;
    transition: background var(--t-fast) var(--ease), border-color var(--t-fast) var(--ease);
  }
  .st-metric-card.clickable:hover {
    background: var(--surface-2);
    border-color: rgba(167, 139, 250, 0.35);
  }
  .goal-ring-wrap {
    position: relative;
    width: 64px;
    height: 64px;
    flex-shrink: 0;
  }
  .goal-ring {
    width: 64px;
    height: 64px;
    transform: rotate(-90deg);
  }
  .ring-bg { fill: none; stroke: var(--border-strong); stroke-width: 6.5; }
  .ring-fg {
    fill: none;
    stroke: var(--neon-pink);
    filter: drop-shadow(0 0 4px rgba(244, 114, 182, 0.6));
    stroke-width: 6.5;
    stroke-linecap: round;
    transition: stroke-dashoffset 300ms ease;
  }
  .ring-pct {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font-size: 12px;
    font-weight: 800;
    color: var(--fg);
  }
  .metric-info { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .metric-label {
    font-family: var(--font-label);
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.12em;
    color: var(--fg-subtle);
  }
  .metric-label :global(.metric-ja),
  .metric-val :global(.metric-ja),
  .metric-sub :global(.metric-ja) {
    margin-left: 4px;
    font-size: 11px;
    letter-spacing: 0.04em;
    color: var(--text-2);
    font-weight: 500;
  }
  .metric-info :global(.metric-dur) { font-size: 11.5px; color: var(--text-2); }
  .metric-val {
    font-size: 24px;
    font-weight: 800;
    color: var(--fg);
    line-height: 1.2;
    font-variant-numeric: tabular-nums;
  }
  .metric-val small { font-size: 13px; font-weight: 600; color: var(--fg-muted); }
  .metric-sub {
    font-size: 12px;
    color: var(--fg-muted);
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .inline-link {
    background: none;
    border: none;
    padding: 0;
    color: var(--accent);
    font-size: 11.5px;
    font-weight: 700;
    cursor: pointer;
    text-decoration: underline;
  }
  .streak-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-weight: 700;
    color: var(--fg-muted);
  }
  .streak-pill.lit { color: var(--neon-pink); }
  .streak-pill :global(.streak-ja) { font-size: 11px; font-weight: 500; opacity: 0.85; }
  .vocab-pills { gap: 10px; }
  .v-dot.learning { color: var(--neon-pink); font-weight: 700; }
  .v-dot.known { color: #34d399; font-weight: 700; }
  .v-dot.anki { color: #93c5fd; font-weight: 700; }

  .st-analytics-row {
    display: grid;
    grid-template-columns: minmax(0, 1.65fr) minmax(0, 1fr);
    gap: 16px;
  }
  @media (max-width: 1024px) {
    .st-analytics-row { grid-template-columns: minmax(0, 1fr); }
  }
  .st-panel {
    min-width: 0;
    background: var(--bg-card);
    border-radius: var(--r-md);
    box-shadow: var(--shadow-sm);
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .panel-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }
  .panel-head h2 { margin: 0; font-size: 16px; font-weight: 800; color: var(--fg); }
  .panel-sub { margin: 2px 0 0; font-size: 12px; color: var(--fg-muted); }
  .seg-toggle {
    display: inline-flex;
    background: var(--surface-2);
    border-radius: var(--r-pill);
    padding: 2px;
  }
  .seg-toggle button {
    background: transparent;
    border: none;
    color: var(--fg-muted);
    font-size: 11.5px;
    font-weight: 700;
    padding: 4px 10px;
    border-radius: var(--r-pill);
    cursor: pointer;
  }
  .seg-toggle button.active { background: var(--primary); color: var(--on-primary); }

  .bar-chart-wrap {
    flex: 1;
    min-height: 240px;
    padding-top: 22px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .bars-plot {
    position: relative;
    flex: 1;
    min-height: 190px;
    display: flex;
    align-items: stretch;
  }
  .goal-line {
    position: absolute;
    left: 0;
    right: 0;
    border-top: 1px dashed rgba(244, 114, 182, 0.45);
    pointer-events: none;
    z-index: 2;
  }
  .goal-line span {
    position: absolute;
    right: 0;
    top: -18px;
    font-size: 10px;
    font-weight: 700;
    color: var(--neon-pink);
    background: var(--bg-card);
    padding: 1px 5px;
    border-radius: 4px;
  }
  .bars-grid,
  .bars-dates {
    width: 100%;
    display: grid;
    grid-template-columns: repeat(14, minmax(0, 1fr));
    gap: 8px;
  }
  .bars-grid { align-items: stretch; }
  .bars-grid.dense,
  .bars-dates.dense {
    grid-template-columns: repeat(30, minmax(0, 1fr));
    gap: 4px;
  }
  .bar-col {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
  }
  .bar-track {
    width: 100%;
    max-width: 26px;
    height: 100%;
    background: rgba(255, 255, 255, 0.035);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: center;
    position: relative;
  }
  .bar-fill {
    width: 100%;
    border-radius: 5px;
    background: linear-gradient(180deg, rgba(244, 114, 182, 0.6), rgba(139, 92, 246, 0.5));
    transition: height 220ms ease;
  }
  .bar-fill.met-goal {
    background: linear-gradient(180deg, var(--neon-pink), var(--neon-violet));
    box-shadow: 0 0 12px rgba(244, 114, 182, 0.45);
  }
  .bar-val-label {
    font-size: 9.5px;
    font-weight: 700;
    color: var(--fg-muted);
    margin-bottom: 4px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .bar-val-label.met-goal { color: var(--neon-pink); }
  .bar-date {
    text-align: center;
    font-size: 10px;
    font-weight: 600;
    color: var(--fg-subtle);
    font-variant-numeric: tabular-nums;
  }

  .top-anime-list { display: flex; flex-direction: column; gap: 8px; }
  .top-anime-row {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 7px 10px;
    border-radius: 10px;
    background: var(--surface-2);
    border: none;
    color: var(--fg);
    text-align: left;
    cursor: pointer;
    transition: background var(--t-med) var(--ease), box-shadow var(--t-med) var(--ease);
  }
  .top-anime-row:hover { background: var(--surface-3); box-shadow: var(--neon-glow); }
  .ta-cover {
    width: 34px;
    height: 46px;
    border-radius: 6px;
    overflow: hidden;
    flex-shrink: 0;
    background: var(--bg-card);
  }
  .ta-cover img { width: 100%; height: 100%; object-fit: cover; }
  .ta-fallback {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--fg-subtle);
  }
  .ta-info { flex: 1; min-width: 0; }
  .ta-title {
    font-size: 13px;
    font-weight: 700;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ta-meta { font-size: 11.5px; color: #b4b7d4; margin-top: 2px; }
  .ta-time {
    font-size: 13px;
    font-weight: 800;
    color: var(--accent);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }
  .panel-empty {
    font-size: 12.5px;
    color: var(--fg-muted);
    padding: 28px 12px;
    text-align: center;
    line-height: 1.5;
  }

  .best-streak-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 99px;
    background: var(--surface-2);
    color: var(--fg-muted);
    font-size: 12px;
  }
  .best-streak-chip strong { color: var(--neon-pink); }
  .recent-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
  }
  @media (max-width: 1120px) {
    .recent-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
  .recent-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 11px;
    border-radius: 10px;
    background: var(--surface-2);
    border: 0;
    color: var(--fg);
    text-align: left;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease);
  }
  .recent-card:hover { background: var(--surface-3); }
  .rc-cover {
    width: 30px;
    height: 40px;
    border-radius: 5px;
    overflow: hidden;
    flex-shrink: 0;
    background: var(--bg-card);
  }
  .rc-cover img { width: 100%; height: 100%; object-fit: cover; }
  .rc-info { flex: 1; min-width: 0; }
  .rc-title {
    font-size: 12.5px;
    font-weight: 700;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rc-meta { font-size: 11px; color: #b4b7d4; margin-top: 2px; }
  .rc-time {
    font-size: 12px;
    font-weight: 800;
    color: var(--accent);
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .st-modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(5, 7, 15, 0.72);
    backdrop-filter: blur(8px);
    display: grid;
    place-items: center;
    z-index: 950;
    padding: 20px;
  }
  .st-modal {
    width: min(460px, 100%);
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: 16px;
    padding: 22px 24px;
    box-shadow: var(--shadow-lg);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .st-modal h3 { margin: 0; font-size: 18px; font-weight: 800; }
  .st-modal p { margin: 0; font-size: 13px; color: var(--fg-muted); line-height: 1.5; }
  .preset-chips { display: flex; gap: 7px; flex-wrap: wrap; }
  .preset-chip {
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    color: var(--fg);
    font-size: 12px;
    font-weight: 700;
    padding: 6px 11px;
    border-radius: 8px;
    cursor: pointer;
  }
  .preset-chip.active {
    background: var(--cta);
    border-color: transparent;
    color: var(--on-cta);
  }
  .modal-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12.5px;
    font-weight: 700;
    color: var(--fg-muted);
  }
  .modal-field input,
  .modal-field select {
    background: var(--bg);
    border: 1px solid var(--border-strong);
    color: var(--fg);
    border-radius: 9px;
    padding: 9px 11px;
    font-size: 13px;
    font-family: inherit;
  }
  .modal-actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 4px; }
</style>
