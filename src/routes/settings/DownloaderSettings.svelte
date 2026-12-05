<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import {
    api,
    type IndexerRow,
    type QbitStatus,
    type RssSubscriptionRow,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { displayTitle, relativeTime } from "$lib/format";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";

  let qbit = $state<QbitStatus | null>(null);
  let qbitBusy = $state(false);
  let showManualGuide = $state(false);
  let qbitLastError = $state<string | null>(null);
  let qbitUrlDraft = $state(app.qbitUrl);
  let qbitUserDraft = $state("");
  let qbitPassDraft = $state("");

  // Indexers CRUD
  let showAddIndexer = $state(false);
  let idxName = $state("");
  let idxKind = $state<"rss" | "torznab">("rss");
  let idxSearchUrl = $state("");
  let idxLatestUrl = $state("");
  let idxApiKey = $state("");
  let savingIdx = $state(false);
  let testingIdxId = $state<number | null>(null);

  // Airing RSS Subscriptions
  let subs = $state<RssSubscriptionRow[]>([]);
  let pollingSubs = $state(false);

  $effect(() => {
    qbitUrlDraft = app.qbitUrl;
  });

  onMount(() => {
    void refreshAll();
  });

  async function refreshAll() {
    try {
      const [status, prefs, subList] = await Promise.all([
        api.qbitStatus(),
        api.getPrefs(),
        api.listRssSubscriptions(),
      ]);
      qbit = status;
      qbitUserDraft = prefs.qbit_username ?? "";
      await app.refreshIndexers();
      subs = subList;
    } catch {
      // keep defaults
    }
  }

  async function autoConfigureQbit() {
    if (qbitBusy) return;
    qbitBusy = true;
    qbitLastError = null;
    try {
      qbit = await api.qbitAutoConfigure();
      await app.loadPrefs();
      const prefs = await api.getPrefs();
      qbitUserDraft = prefs.qbit_username ?? qbitUserDraft;
      app.toast(
        qbit.reachable
          ? `qBittorrent ${qbit.version ?? ""} connected on ${qbit.webuiUrl}!`
          : "Enabled localhost WebUI in qBittorrent.ini — ready to launch!",
        "info",
        5000,
      );
    } catch (e) {
      const msg = String(e);
      qbitLastError = msg;
      showManualGuide = true;
      qbit = await api.qbitStatus().catch(() => qbit);
      app.toast(msg, "error", 7500);
    } finally {
      qbitBusy = false;
    }
  }

  async function launchQbit() {
    if (qbitBusy) return;
    qbitBusy = true;
    try {
      qbit = await api.qbitLaunch();
      app.toast(
        qbit.reachable
          ? `qBittorrent running on ${qbit.webuiUrl}`
          : "Launched qBittorrent minimized — waiting for WebUI…",
        "info",
        4000,
      );
    } catch (e) {
      app.toast(String(e), "error", 7000);
    } finally {
      qbitBusy = false;
    }
  }

  async function locateQbitExe() {
    const isWin = navigator.userAgent.includes("Windows");
    const picked = await open({
      multiple: false,
      directory: false,
      title: "Locate qbittorrent.exe",
      filters: isWin ? [{ name: "qBittorrent", extensions: ["exe"] }] : undefined,
    });
    if (typeof picked === "string" && picked) {
      await api.setPref("qbit_exe_path", picked);
      qbit = await api.qbitStatus().catch(() => qbit);
      app.toast(`Set qBittorrent binary: ${picked}`, "info", 4500);
    }
  }

  async function saveQbitCreds() {
    await app.setQbitUrl(qbitUrlDraft);
    await api.setPref("qbit_username", qbitUserDraft.trim());
    if (qbitPassDraft) {
      await api.setPref("qbit_password", qbitPassDraft);
      qbitPassDraft = "";
    }
    const status = await api.qbitStatus().catch(() => qbit);
    qbit = status;
    if (status?.reachable && !status.authRequired) {
      qbitLastError = null;
      app.toast(`Connected to qBittorrent ${status.version ?? ""} at ${status.webuiUrl}!`, "info", 4500);
    } else if (status?.reachable && status.authRequired) {
      app.toast("WebUI responded at that URL, but rejected the username/password (HTTP 403). Check your WebUI credentials.", "warn", 6000);
    } else {
      app.toast("Saved settings — WebUI is not responding at that URL yet.", "warn", 5000);
    }
  }

  async function createIndexer() {
    if (!idxName.trim() || !idxSearchUrl.trim() || savingIdx) return;
    savingIdx = true;
    try {
      await api.saveIndexer({
        name: idxName.trim(),
        kind: idxKind,
        searchUrl: idxSearchUrl.trim(),
        rssLatestUrl: idxLatestUrl.trim() || null,
        apiKey: idxApiKey.trim() || null,
        enabled: true,
      });
      await app.refreshIndexers();
      idxName = "";
      idxSearchUrl = "";
      idxLatestUrl = "";
      idxApiKey = "";
      showAddIndexer = false;
      app.toast("Added indexer.", "info", 3500);
    } catch (e) {
      app.toast(String(e), "error", 7000);
    } finally {
      savingIdx = false;
    }
  }

  async function toggleIndexer(idx: IndexerRow) {
    try {
      await api.toggleIndexer(idx.id, !idx.enabled);
      await app.refreshIndexers();
    } catch (e) {
      app.toast(String(e), "error", 5000);
    }
  }

  async function removeIndexer(idx: IndexerRow) {
    try {
      await api.deleteIndexer(idx.id);
      await app.refreshIndexers();
      app.toast(`Removed "${idx.name}"`, "info", 3500);
    } catch (e) {
      app.toast(String(e), "error", 5000);
    }
  }

  async function testIndexer(idx: IndexerRow) {
    if (testingIdxId !== null) return;
    testingIdxId = idx.id;
    try {
      const count = await api.testIndexer(idx.id);
      app.toast(`"${idx.name}" OK — parsed ${count} feed items!`, "info", 4500);
    } catch (e) {
      app.toast(`Test failed for "${idx.name}": ${e}`, "error", 7000);
    } finally {
      testingIdxId = null;
    }
  }

  async function pollSubscriptionsNow() {
    if (pollingSubs) return;
    pollingSubs = true;
    try {
      const queued = await api.pollRssSubscriptionsNow();
      subs = await api.listRssSubscriptions();
      app.toast(
        queued > 0
          ? `Queued ${queued} new airing episode(s) in qBittorrent!`
          : "Checked all airing RSS subscriptions — no newer episodes yet.",
        "info",
        4500,
      );
    } catch (e) {
      app.toast(String(e), "error", 6000);
    } finally {
      pollingSubs = false;
    }
  }

  async function deleteSub(anilistId: number) {
    try {
      await api.deleteRssSubscription(anilistId);
      subs = await api.listRssSubscriptions();
      app.toast("Removed airing RSS subscription.", "info", 3500);
    } catch (e) {
      app.toast(String(e), "error", 5000);
    }
  }

  function showTitleFor(anilistId: number, fallback: string): string {
    const card = app.cards.find((c) => c.anilistId === anilistId);
    return card ? displayTitle(card) : fallback;
  }
</script>

<section class="block" id="set-qbit">
  <h2 class="section-title">qBittorrent Integration <Ja text="ダウンロード" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="qbit-status-banner" class:ok={!!qbit?.reachable} class:warn={!!qbit?.installed && !qbit?.reachable}>
      <div class="qs-info">
        <div class="qs-title-row">
          <strong>
            {#if qbit?.reachable}
              qBittorrent Connected {qbit.version ? `(${qbit.version})` : ""}
            {:else if qbit?.installed}
              qBittorrent Installed (WebUI Not Running)
            {:else}
              qBittorrent Not Detected
            {/if}
          </strong>
          <span class="badge" class:badge-ok={!!qbit?.reachable} class:badge-warn={!qbit?.reachable}>
            {qbit?.reachable ? "Online" : qbit?.installed ? "Standby" : "Missing"}
          </span>
        </div>
        <small class="faint">
          {#if qbit?.exePath}
            Binary: <code>{qbit.exePath}</code>
          {:else}
            Install standard qBittorrent on Windows — Kyomi delegates all BitTorrent transfers to qBittorrent and respects 100% of your seeding/ratio rules.
          {/if}
        </small>
      </div>

      <div class="qs-actions">
        <button class="btn btn-primary btn-sm" onclick={autoConfigureQbit} disabled={qbitBusy} id="btn-qbit-autoconfig">
          {#if qbitBusy}<span class="spinner"></span>{:else}<Icon name="sparkles" size={14} />{/if}
          {qbitBusy ? "Configuring…" : "1-Click Auto-Configure"}
        </button>
        {#if qbit?.installed && !qbit?.reachable}
          <button class="btn btn-sm" onclick={launchQbit} disabled={qbitBusy} id="btn-qbit-launch">
            <Icon name="play" size={13} fill /> Launch Minimized
          </button>
        {/if}
        <button class="btn btn-ghost btn-sm" onclick={locateQbitExe} disabled={qbitBusy} title="Locate qbittorrent.exe manually">
          <Icon name="folder" size={14} /> Locate EXE
        </button>
        <button
          class="btn btn-ghost btn-sm"
          onclick={() => (showManualGuide = !showManualGuide)}
          title="Step-by-step manual WebUI setup instructions"
        >
          <Icon name="info" size={14} /> {showManualGuide ? "Hide Guide" : "Set Up Manually"}
        </button>
        <button class="btn btn-ghost btn-sm" onclick={refreshAll} disabled={qbitBusy} title="Refresh status">
          <Icon name="refresh" size={14} />
        </button>
      </div>
    </div>

    {#if qbitLastError}
      <div class="manual-guide warn-border">
        <strong><Icon name="alert" size={14} /> Auto-configuration note:</strong>
        <span>{qbitLastError}</span>
      </div>
    {/if}

    {#if showManualGuide}
      <div class="manual-guide">
        <div class="mg-head">
          <strong>Manual qBittorrent WebUI Setup (30 seconds)</strong>
          <button class="btn btn-ghost btn-sm" onclick={() => (showManualGuide = false)}>Close</button>
        </div>
        <ol class="mg-steps">
          <li>Open <strong>qBittorrent</strong> and go to <strong>Tools → Options…</strong> (<code>Alt + O</code>), then open the <strong>Web UI</strong> tab.</li>
          <li>Check <strong>Web User Interface (Remote control)</strong>, set <strong>IP address</strong> to <code>127.0.0.1</code>, and set <strong>Port</strong> to <code>8080</code> (or any free port).</li>
          <li>Under <strong>Authentication</strong>, enter a <strong>Username</strong> (e.g. <code>admin</code>) and a <strong>Password</strong> (required by qBittorrent 4.6+), and check <strong>Bypass authentication for clients on localhost</strong>.</li>
          <li>Click <strong>Apply</strong> and <strong>OK</strong> in qBittorrent, then verify the URL (and optional credentials) below and click <strong>Save &amp; Test</strong>.</li>
        </ol>
      </div>
    {/if}

    <div class="grid-fields">
      <div class="field">
        <label for="pref-qbit-url">WebUI URL</label>
        <input id="pref-qbit-url" class="input" bind:value={qbitUrlDraft} placeholder="http://127.0.0.1:8080" />
      </div>
      <div class="field">
        <label for="pref-qbit-user">Username (optional if localhost bypass on)</label>
        <input id="pref-qbit-user" class="input" bind:value={qbitUserDraft} placeholder="admin" autocomplete="off" />
      </div>
      <div class="field">
        <label for="pref-qbit-pass">Password (optional)</label>
        <div class="inline-row">
          <input id="pref-qbit-pass" type="password" class="input" bind:value={qbitPassDraft} placeholder="Leave blank to keep existing" />
          <button class="btn btn-primary btn-sm" onclick={saveQbitCreds}>Save &amp; Test</button>
        </div>
      </div>
    </div>

    <div class="rows">
      <div class="row">
        <div class="row-text">
          <strong>Auto-launch qBittorrent minimized when queuing downloads</strong>
          <small>Starts qBittorrent quietly in the tray if it isn't running yet, and never force-deletes or stops seeding torrents after completion.</small>
        </div>
        <button
          class="switch"
          class:on={app.qbitAutoLaunch}
          role="switch"
          aria-checked={app.qbitAutoLaunch}
          aria-label="Auto-launch qBittorrent minimized"
          onclick={() => app.setQbitAutoLaunch(!app.qbitAutoLaunch)}
          id="pref-qbit-autolaunch"
        ><span></span></button>
      </div>

      <div class="row">
        <div class="row-text">
          <strong>Smart Episode Priority (Watch Episode 1 while the rest downloads)</strong>
          <small>On Season Batches, prioritizes your first unwatched episode at Maximal priority in qBittorrent, queues the next 10 at High priority in rolling waves, and auto-syncs Jimaku subtitles as each episode completes.</small>
        </div>
        <button
          class="switch"
          class:on={app.smartDownloadPriority}
          role="switch"
          aria-checked={app.smartDownloadPriority}
          aria-label="Smart Episode Priority"
          onclick={() => app.setSmartDownloadPriority(!app.smartDownloadPriority)}
          id="pref-smart-dl-priority"
        ><span></span></button>
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-indexers">
  <div class="block-head">
    <h2 class="section-title">RSS &amp; Torznab Indexers <Ja text="フィード" class="ja-sub" /></h2>
    {#if !showAddIndexer}
      <button class="btn btn-primary btn-sm" onclick={() => (showAddIndexer = true)} id="btn-add-indexer">
        <Icon name="plus" size={14} /> Add Indexer
      </button>
    {/if}
  </div>

  <div class="card settings-card">
    <p class="faint" style="margin: 0 0 12px; font-size: 13px;">
      Kyomi ships with zero built-in trackers. Add any standard RSS search feed (using <code>{"{q}"}</code> for the search term) or Prowlarr / Jackett Torznab endpoint.
    </p>

    {#if showAddIndexer}
      <div class="add-idx-box">
        <div class="grid-fields" style="margin-top: 0;">
          <div class="field">
            <label for="idx-name">Display Name</label>
            <input id="idx-name" class="input" bind:value={idxName} placeholder="e.g. Prowlarr Anime" />
          </div>
          <div class="field">
            <label for="idx-kind">Protocol</label>
            <select id="idx-kind" class="input select" bind:value={idxKind}>
              <option value="rss">Standard RSS 2.0 Feed</option>
              <option value="torznab">Torznab API (Prowlarr / Jackett)</option>
            </select>
          </div>
        </div>
        <div class="field" style="margin-top: 10px;">
          <label for="idx-search-url">
            {idxKind === "torznab" ? "Torznab Base / API URL" : "RSS Search URL Template (use {q} for query)"}
          </label>
          <input
            id="idx-search-url"
            class="input"
            bind:value={idxSearchUrl}
            placeholder={idxKind === "torznab"
              ? "http://127.0.0.1:9696/1/api"
              : "https://example.org/rss?q={q}"}
          />
        </div>
        {#if idxKind === "torznab"}
          <div class="field" style="margin-top: 10px;">
            <label for="idx-api-key">Torznab API Key</label>
            <input id="idx-api-key" type="password" class="input" bind:value={idxApiKey} placeholder="API key (stored locally, redacted from backups)" />
          </div>
        {:else}
          <div class="field" style="margin-top: 10px;">
            <label for="idx-latest-url">Optional Latest RSS Feed URL (for 20-min airing auto-poller)</label>
            <input id="idx-latest-url" class="input" bind:value={idxLatestUrl} placeholder="https://example.org/rss" />
          </div>
        {/if}
        <div class="idx-form-actions">
          <button class="btn btn-ghost btn-sm" onclick={() => (showAddIndexer = false)}>Cancel</button>
          <button
            class="btn btn-primary btn-sm"
            onclick={createIndexer}
            disabled={savingIdx || !idxName.trim() || !idxSearchUrl.trim()}
          >
            {savingIdx ? "Saving…" : "Save Indexer"}
          </button>
        </div>
      </div>
    {/if}

    {#if app.indexers.length === 0}
      <div class="empty-box">
        <Icon name="rss" size={22} />
        <strong>No indexers configured yet</strong>
        <small class="faint">Click <strong>Add Indexer</strong> above to connect an RSS template or Prowlarr/Jackett Torznab URL.</small>
      </div>
    {:else}
      <div class="idx-list">
        {#each app.indexers as idx (idx.id)}
          <div class="idx-row" class:off={!idx.enabled}>
            <div class="idx-main">
              <div class="idx-title">
                <strong>{idx.name}</strong>
                <span class="badge">{idx.kind.toUpperCase()}</span>
                {#if idx.hasApiKey}<span class="badge badge-ok">API Key</span>{/if}
              </div>
              <small class="faint" title={idx.searchUrl}>{idx.searchUrl}</small>
            </div>
            <div class="idx-actions">
              <button
                class="btn btn-ghost btn-sm"
                disabled={testingIdxId === idx.id}
                onclick={() => testIndexer(idx)}
              >
                {testingIdxId === idx.id ? "Testing…" : "Test"}
              </button>
              <button class="btn btn-ghost btn-sm btn-danger" onclick={() => removeIndexer(idx)} title="Delete indexer">
                <Icon name="trash" size={14} />
              </button>
              <button
                class="switch"
                class:on={idx.enabled}
                role="switch"
                aria-checked={idx.enabled}
                aria-label={`Enable ${idx.name}`}
                onclick={() => toggleIndexer(idx)}
              ><span></span></button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</section>

<section class="block" id="set-seadex">
  <h2 class="section-title">Release Scoring &amp; SeaDex Metadata <Ja text="品質" class="ja-sub" /></h2>
  <div class="card settings-card">
    <div class="rows" style="margin-top: 0;">
      <div class="row">
        <div class="row-text">
          <strong>SeaDex "Best Release" badges (<code>releases.moe</code>)</strong>
          <small>Query the public SeaDex metadata API by AniList ID (cached 24h in SQLite) to highlight community-curated video/audio encodes with a gold badge.</small>
        </div>
        <button
          class="switch"
          class:on={app.seadexBadges}
          role="switch"
          aria-checked={app.seadexBadges}
          aria-label="SeaDex Best Release badges"
          onclick={() => app.setSeadexBadges(!app.seadexBadges)}
          id="pref-seadex-badges"
        ><span></span></button>
      </div>
      <div class="row">
        <div class="row-text">
          <strong>Exclude English-dub-only releases</strong>
          <small>Deprioritize or filter dub-only uploads while keeping Japanese and Dual-Audio releases at the top for immersion.</small>
        </div>
        <button
          class="switch"
          class:on={app.excludeDubOnly}
          role="switch"
          aria-checked={app.excludeDubOnly}
          aria-label="Exclude English-dub-only releases"
          onclick={() => app.setExcludeDubOnly(!app.excludeDubOnly)}
          id="pref-exclude-dub"
        ><span></span></button>
      </div>
    </div>

    <div class="grid-fields">
      <div class="field">
        <label for="pref-dl-res">Preferred Resolution</label>
        <select
          id="pref-dl-res"
          class="input select"
          value={app.preferredResolution}
          onchange={(e) => app.setPreferredResolution(e.currentTarget.value as "1080p" | "2160p" | "720p" | "any")}
        >
          <option value="1080p">1080p Full HD (Recommended)</option>
          <option value="2160p">2160p / 4K UHD</option>
          <option value="720p">720p Compact</option>
          <option value="any">Any resolution</option>
        </select>
      </div>
      <div class="field">
        <label for="pref-dl-groups">Preferred Release Groups (comma-separated, optional)</label>
        <input
          id="pref-dl-groups"
          class="input"
          placeholder="e.g. GroupA, GroupB"
          value={app.preferredGroups}
          onchange={(e) => app.setPreferredGroups(e.currentTarget.value)}
        />
      </div>
    </div>
  </div>
</section>

<section class="block" id="set-rss-subs">
  <div class="block-head">
    <h2 class="section-title">Airing RSS Auto-Downloads <Ja text="自動購読" class="ja-sub" /></h2>
    {#if subs.length > 0}
      <button class="btn btn-sm" onclick={pollSubscriptionsNow} disabled={pollingSubs} id="btn-poll-rss-now">
        {#if pollingSubs}<span class="spinner"></span> Checking…{:else}<Icon name="refresh" size={14} /> Poll Now{/if}
      </button>
    {/if}
  </div>

  <div class="card settings-card">
    {#if subs.length === 0}
      <p class="faint" style="margin: 0; font-size: 13px;">
        No airing RSS subscriptions yet. Open any airing anime's <strong>Download</strong> modal to subscribe in one click — Kyomi will poll every 20 minutes, queue new episodes in qBittorrent, and auto-fetch + retime <code>.ja</code> sidecars.
      </p>
    {:else}
      <div class="idx-list">
        {#each subs as sub (sub.anilistId)}
          <div class="idx-row">
            <div class="idx-main">
              <div class="idx-title">
                <strong>{showTitleFor(sub.anilistId, sub.queryTerm)}</strong>
                <span class="badge badge-accent">{sub.resolution}</span>
                {#if sub.releaseGroup}<span class="badge">{sub.releaseGroup}</span>{/if}
                <span class="badge badge-ok">Last Ep: {sub.lastEpisodeQueued}</span>
              </div>
              <small class="faint">
                Query: <code>{sub.queryTerm}</code> · Updated {relativeTime(sub.updatedAt)}
              </small>
            </div>
            <div class="idx-actions">
              <button class="btn btn-ghost btn-sm btn-danger" onclick={() => deleteSub(sub.anilistId)} title="Unsubscribe">
                <Icon name="trash" size={14} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</section>

<style>
  .block { margin-bottom: 34px; }
  .block-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 14px;
  }
  .block-head .section-title { margin: 0; }
  .settings-card {
    padding: 20px;
    background: var(--surface);
    border-radius: var(--r-md);
    box-shadow: var(--shadow-sm);
  }
  .qbit-status-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
    padding: 14px 16px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border-left: 4px solid var(--border-strong);
  }
  .qbit-status-banner.ok { border-left-color: var(--ok); }
  .qbit-status-banner.warn { border-left-color: var(--amber); }
  .manual-guide {
    margin-top: 12px;
    padding: 14px 16px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
    font-size: 13px;
    line-height: 1.55;
  }
  .manual-guide.warn-border {
    border-color: var(--amber);
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .mg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 8px;
  }
  .mg-steps {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--text-2);
  }
  .mg-steps strong { color: var(--text); }
  .qs-info { flex: 1; min-width: 220px; display: flex; flex-direction: column; gap: 4px; }
  .qs-title-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .qs-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .grid-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
    gap: 14px;
    margin-top: 16px;
  }
  .field { display: flex; flex-direction: column; gap: 6px; }
  .field label { font-size: 12.5px; font-weight: 600; color: var(--text-2); }
  .inline-row { display: flex; gap: 8px; align-items: center; }
  .inline-row .input { flex: 1; min-width: 0; }
  .rows { display: flex; flex-direction: column; margin-top: 14px; }
  .row {
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 14px 0 4px;
    border-top: 1px solid var(--line);
  }
  .rows .row:first-child { border-top: none; padding-top: 4px; }
  .row-text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .row-text strong { font-size: 14.5px; font-weight: 600; }
  .row-text small { color: var(--text-2); font-size: 12.5px; line-height: 1.45; }
  .add-idx-box {
    padding: 16px;
    margin-bottom: 14px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
  }
  .idx-form-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }
  .empty-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 26px 16px;
    text-align: center;
    border-radius: var(--r-md);
    background: var(--surface-2);
  }
  .idx-list {
    display: flex;
    flex-direction: column;
    border-radius: var(--r-md);
    background: var(--surface-2);
    overflow: hidden;
  }
  .idx-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 12px 14px;
  }
  .idx-row + .idx-row { border-top: 1px solid var(--line); }
  .idx-row.off .idx-main { opacity: 0.55; }
  .idx-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .idx-title { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .idx-main small { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .idx-actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
  .switch {
    position: relative;
    flex: none;
    width: 48px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: 99px;
    background: var(--surface-3);
    cursor: pointer;
    transition: background var(--t-fast) var(--ease);
  }
  .switch span {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--text-2);
    transition: transform var(--t-med) var(--bounce), background var(--t-fast) var(--ease);
  }
  .switch.on {
    background: var(--cta);
    box-shadow: 0 0 14px rgba(139, 92, 246, 0.4);
  }
  .switch.on span {
    transform: translateX(22px);
    background: #fff;
  }
</style>
