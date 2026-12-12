<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import {
    api,
    events,
    type AnilistAccount,
    type AnkiStatus,
    type DictionaryInfo,
    type FfmpegProgressPayload,
    type QbitStatus,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { CARD_STYLE_DESCRIPTIONS, type StudyCardStyle } from "$lib/srs";
  import Icon from "./Icon.svelte";
  import Ja from "./Ja.svelte";
  import NewLibraryForm from "./NewLibraryForm.svelte";

  let {
    modal = false,
    onfinish,
  }: {
    modal?: boolean;
    onfinish?: () => void;
  } = $props();

  type StepId = 1 | 2 | 3 | 4 | 5 | 6;

  const STEPS: { id: StepId; label: string; ja: string; optional?: boolean }[] = [
    { id: 1, label: "Library", ja: "フォルダ" },
    { id: 2, label: "JP Subtitles", ja: "日本語字幕", optional: true },
    { id: 3, label: "Yomitan Dicts", ja: "辞書", optional: true },
    { id: 4, label: "qBittorrent", ja: "ダウンロード", optional: true },
    { id: 5, label: "Anki Mining", ja: "暗記", optional: true },
    { id: 6, label: "AniList & Finish", ja: "完了", optional: true },
  ];

  let step = $state<StepId>(1);

  // Step 2: Local Subtitle Folders & Jimaku
  let jimakuKeyDraft = $state(app.jimakuApiKey);
  let savingJimaku = $state(false);
  let addingSubFolder = $state(false);

  // Step 3: Yomitan Dictionaries
  let dictionaries = $state<DictionaryInfo[]>([]);
  let dictBusy = $state(false);
  let dictMsg = $state<string | null>(null);
  let dictPct = $state(0);

  // Step 4: qBittorrent & Indexer (Optional)
  let qbit = $state<QbitStatus | null>(null);
  let qbitBusy = $state(false);
  let showManualQbit = $state(false);
  let wizQbitUrl = $state(app.qbitUrl);
  let wizQbitUser = $state("");
  let wizQbitPass = $state("");
  let showAddIndexer = $state(false);
  let idxName = $state("");
  let idxKind = $state<"rss" | "torznab">("rss");
  let idxSearchUrl = $state("");
  let idxLatestUrl = $state("");
  let idxApiKey = $state("");
  let savingIdx = $state(false);

  // Step 5: Anki Mining (Optional)
  let ankiStatus = $state<AnkiStatus | null>(null);
  let ankiBusy = $state(false);
  let ffmpegBusy = $state(false);
  let ffmpegProg = $state<FfmpegProgressPayload | null>(null);
  let ankiTip = $state<StudyCardStyle | null>(null);
  let unsubFfmpeg: (() => void) | null = null;

  // Step 6: AniList
  let anilist = $state<AnilistAccount | null>(app.anilist);
  let anilistConnecting = $state(false);
  let anilistPoll: ReturnType<typeof setInterval> | null = null;

  let unsubDict: (() => void) | null = null;
  let unsubAnilist: (() => void) | null = null;

  $effect(() => {
    jimakuKeyDraft = app.jimakuApiKey;
  });

  function stopAnilistPoll() {
    if (anilistPoll) {
      clearInterval(anilistPoll);
      anilistPoll = null;
    }
  }

  onMount(async () => {
    // If user already created a library previously and reopened the guide, still start on Step 1
    // or jump to first unconfigured step if desired — starting at Step 1 gives clear overview.
    try {
      const [dicts, qb, acct, ankiSt] = await Promise.all([
        api.listDictionaries().catch(() => [] as DictionaryInfo[]),
        api.qbitStatus().catch(() => null),
        api.getAnilistAccount().catch(() => null),
        api.ankiStatus().catch(() => null),
        app.refreshIndexers(),
      ]);
      dictionaries = dicts;
      qbit = qb;
      ankiStatus = ankiSt;
      if (acct) {
        anilist = acct;
        app.anilist = acct;
      }
    } catch {}

    unsubFfmpeg = await events.onAnkiFfmpegProgress((p) => {
      ffmpegProg = p;
    }).catch(() => null);

    unsubDict = await events.onDictionaryProgress((p) => {
      dictMsg = p.message;
      dictPct = p.percent;
    }).catch(() => null);

    unsubAnilist = await events.onAnilistChanged(async (acct) => {
      stopAnilistPoll();
      anilist = acct;
      app.anilist = acct;
      anilistConnecting = false;
      await app.refresh();
    }).catch(() => null);
  });

  onDestroy(() => {
    stopAnilistPoll();
    unsubDict?.();
    unsubAnilist?.();
    unsubFfmpeg?.();
  });

  async function refreshWizAnki() {
    ankiStatus = await api.ankiStatus().catch(() => ankiStatus);
  }

  async function wizInstallFfmpeg() {
    if (ffmpegBusy) return;
    ffmpegBusy = true;
    ffmpegProg = { percent: 4, downloadedMb: 0, totalMb: 0, stage: "Starting download…" };
    try {
      await api.ankiInstallFfmpeg();
      await refreshWizAnki();
      app.toast("Installed ffmpeg for Anki screenshots & dialogue audio!", "info", 4500);
    } catch (e) {
      app.toast(`ffmpeg install failed: ${e}`, "error", 6500);
    } finally {
      ffmpegBusy = false;
      ffmpegProg = null;
    }
  }

  async function wizCreateAnkiTemplate() {
    if (ankiBusy) return;
    ankiBusy = true;
    try {
      const res = await api.ankiCreateKyomiTemplate(app.anki.cardStyle);
      await app.loadPrefs();
      await refreshWizAnki();
      app.toast(`Ready! Created "${res.model}" in deck "${res.deck}".`, "info", 4500);
    } catch (e) {
      app.toast(String(e), "error", 6500);
    } finally {
      ankiBusy = false;
    }
  }

  async function addFolderToExistingLibrary() {
    const lib = app.libraries[0];
    if (!lib) return;
    const picked = await open({
      directory: true,
      multiple: true,
      title: `Add folders to ${lib.name}`,
    });
    if (!picked) return;
    for (const p of Array.isArray(picked) ? picked : [picked]) {
      await api.addFolder(lib.id, p);
    }
    await app.refresh();
    await app.scan(lib.id);
  }

  async function pickLocalSubFolder() {
    if (addingSubFolder) return;
    addingSubFolder = true;
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "Choose your local Japanese subtitle folder",
      });
      if (typeof picked !== "string" || !picked) return;
      const added = await app.addLocalSubtitleFolder(picked);
      if (added) {
        app.toast("Added local Japanese subtitle folder!", "info", 3500);
      }
    } finally {
      addingSubFolder = false;
    }
  }

  async function saveJimakuAndContinue() {
    savingJimaku = true;
    try {
      await app.setJimakuApiKey(jimakuKeyDraft);
      if (jimakuKeyDraft.trim()) {
        app.toast("Saved Jimaku API key — Japanese sidecars will auto-sync for your library!", "info", 4500);
      }
      step = 3;
    } finally {
      savingJimaku = false;
    }
  }

  async function installRecommendedDicts() {
    if (dictBusy) return;
    dictBusy = true;
    dictPct = 5;
    dictMsg = "Downloading JMdict + KANJIDIC Yomitan archives…";
    try {
      const list = await api.downloadRecommendedDictionaries();
      dictionaries = await api.listDictionaries();
      dictPct = 100;
      dictMsg = `Installed ${list.length} dictionaries — ready in Kyomi Player & Mobile sync!`;
      app.toast(`Installed ${list.length} Yomitan dictionaries!`, "info", 4500);
    } catch (e) {
      dictMsg = `Error: ${e}`;
      app.toast(String(e), "error", 7000);
    } finally {
      dictBusy = false;
    }
  }

  async function importCustomDictZip() {
    const picked = await open({
      multiple: false,
      directory: false,
      title: "Select a Yomitan .zip dictionary",
      filters: [{ name: "Yomitan Dictionary", extensions: ["zip"] }],
    });
    if (typeof picked !== "string" || !picked) return;
    dictBusy = true;
    dictMsg = "Importing Yomitan dictionary archive…";
    try {
      const info = await api.importYomitanDictionary(picked);
      dictionaries = await api.listDictionaries();
      dictMsg = `Imported ${info.title} (${info.termCount.toLocaleString()} terms)`;
      app.toast(`Imported ${info.title}!`, "info", 4000);
    } catch (e) {
      dictMsg = `Import error: ${e}`;
      app.toast(String(e), "error", 7000);
    } finally {
      dictBusy = false;
    }
  }

  async function autoConfigQbit() {
    if (qbitBusy) return;
    qbitBusy = true;
    try {
      qbit = await api.qbitAutoConfigure();
      await app.loadPrefs();
      app.toast(
        qbit.reachable
          ? `Connected to qBittorrent ${qbit.version ?? ""} at ${qbit.webuiUrl}!`
          : "Enabled localhost WebUI in qBittorrent.ini!",
        "info",
        5000,
      );
    } catch (e) {
      showManualQbit = true;
      qbit = await api.qbitStatus().catch(() => qbit);
      app.toast(String(e), "error", 7000);
    } finally {
      qbitBusy = false;
    }
  }

  async function saveManualWizQbit() {
    await app.setQbitUrl(wizQbitUrl);
    await api.setPref("qbit_username", wizQbitUser.trim());
    if (wizQbitPass) {
      await api.setPref("qbit_password", wizQbitPass);
      wizQbitPass = "";
    }
    qbit = await api.qbitStatus().catch(() => qbit);
    if (qbit?.reachable && !qbit.authRequired) {
      app.toast(`Connected to qBittorrent at ${qbit.webuiUrl}!`, "info", 4500);
    } else {
      app.toast("Saved settings — verify WebUI is enabled in qBittorrent Tools → Options → Web UI.", "warn", 5500);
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
      app.toast(`Set qBittorrent binary: ${picked}`, "info", 4000);
    }
  }

  async function saveQuickIndexer() {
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
      app.toast("Added indexer!", "info", 3500);
    } catch (e) {
      app.toast(String(e), "error", 6500);
    } finally {
      savingIdx = false;
    }
  }

  async function connectAnilist() {
    anilistConnecting = true;
    stopAnilistPoll();
    try {
      await api.anilistStartOauth();
      const started = Date.now();
      anilistPoll = setInterval(async () => {
        try {
          const acct = await api.getAnilistAccount();
          if (acct.connected) {
            stopAnilistPoll();
            anilist = acct;
            app.anilist = acct;
            anilistConnecting = false;
            await app.refresh();
          } else if (Date.now() - started > 120_000) {
            stopAnilistPoll();
            anilistConnecting = false;
          }
        } catch {
          stopAnilistPoll();
          anilistConnecting = false;
        }
      }, 1200);
    } catch (e) {
      stopAnilistPoll();
      anilistConnecting = false;
      app.toast(String(e), "error", 7000);
    }
  }

  async function finishSetup() {
    if (jimakuKeyDraft.trim() && jimakuKeyDraft.trim() !== app.jimakuApiKey) {
      await app.setJimakuApiKey(jimakuKeyDraft);
    }
    await app.completeOnboarding();
    onfinish?.();
  }

  function onKeydown(e: KeyboardEvent) {
    if (modal && e.key === "Escape") {
      e.preventDefault();
      void finishSetup();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if modal}
  <div class="wiz-backdrop" role="presentation" onclick={() => finishSetup()}></div>
{/if}

<section class="wiz-wrap" class:is-modal={modal} aria-label="Kyomi Setup Guide">
  <div class="wiz-card">
    <div class="wiz-topbar">
      <div class="brand-row">
        <span class="brand-pill" lang="ja">
          <span class="br-open">「</span><svg class="br-play" width="12" height="13" viewBox="0 0 14 15" fill="none" xmlns="http://www.w3.org/2000/svg" aria-hidden="true"><defs><linearGradient id="kyomi-wiz-play" x1="1" y1="1.5" x2="13" y2="13.5" gradientUnits="userSpaceOnUse"><stop offset="0%" stop-color="#A78BFA"/><stop offset="55%" stop-color="#7AA2F7"/><stop offset="100%" stop-color="#2DD4BF"/></linearGradient></defs><path d="M2 2.4C2 1.25 3.26 0.54 4.25 1.15L12.5 6.23C13.43 6.81 13.43 8.19 12.5 8.77L4.25 13.85C3.26 14.46 2 13.75 2 12.6V2.4Z" fill="url(#kyomi-wiz-play)"/></svg><span>興味</span><span class="br-close">」</span>
        </span>
        <span class="wiz-eyebrow">Kyomi Setup Guide</span>
      </div>
      <button class="btn btn-ghost btn-sm" onclick={finishSetup}>
        {modal ? "Close" : "Skip setup"}
      </button>
    </div>

    <nav class="stepper" aria-label="Setup steps">
      {#each STEPS as s (s.id)}
        {@const done =
          (s.id === 1 && app.libraries.length > 0) ||
          (s.id === 2 && (!!app.jimakuApiKey || app.localSubtitleFolders.length > 0)) ||
          (s.id === 3 && dictionaries.length > 0) ||
          (s.id === 4 && (!!qbit?.reachable || app.indexers.length > 0)) ||
          (s.id === 5 && app.anki.enabled && !!ankiStatus?.connected) ||
          (s.id === 6 && !!anilist?.connected)}
        <button
          type="button"
          class="step-pill"
          class:active={step === s.id}
          class:done={done && step !== s.id}
          onclick={() => (step = s.id)}
        >
          <span class="step-num">
            {#if done && step !== s.id}<Icon name="check" size={12} stroke={3} />{:else}{s.id}{/if}
          </span>
          <span class="step-txt">
            <strong>{s.label}</strong>
            <Ja text={s.ja} class="step-ja" />
          </span>
        </button>
      {/each}
    </nav>

    <div class="step-body">
      {#if step === 1}
        <div class="step-head">
          <h1>Where do you keep your <span class="hl">anime folders?</span></h1>
          <p class="muted">
            Point Kyomi at an existing anime folder — or pick an empty folder where new episodes will live. Kyomi matches your shows with AniList and keeps all watch history &amp; sidecars local.
          </p>
        </div>

        {#if app.libraries.length === 0}
          <div class="inner-box">
            <NewLibraryForm oncreated={() => (step = 2)} />
          </div>
          <div class="step-foot">
            <span class="faint">You can add more folders anytime in Settings.</span>
            <button class="btn btn-ghost btn-sm" onclick={() => (step = 2)}>
              Skip for now <Icon name="chevron-right" size={14} />
            </button>
          </div>
        {:else}
          <div class="inner-box configured-box">
            <div class="cfg-row">
              <div class="cfg-badge ok"><Icon name="check" size={16} stroke={2.8} /></div>
              <div class="cfg-info">
                <strong>
                  {app.libraries[0].name} · {app.libraries.reduce((n, l) => n + l.folders.length, 0)} folder(s) configured
                </strong>
                <small class="faint">
                  {#if app.scanning}
                    Scanning your anime files in the background…
                  {:else}
                    {app.libraries.reduce((n, l) => n + l.mediaCount, 0)} matched series · {app.libraries.reduce((n, l) => n + l.fileCount, 0)} video files
                  {/if}
                </small>
              </div>
              <button class="btn btn-sm" onclick={addFolderToExistingLibrary}>
                <Icon name="folder-plus" size={14} /> Add Folder
              </button>
            </div>
          </div>
          <div class="step-foot">
            <span></span>
            <button class="btn btn-primary" onclick={() => (step = 2)}>
              Continue to Japanese Subtitles <Icon name="chevron-right" size={15} />
            </button>
          </div>
        {/if}

      {:else if step === 2}
        <div class="step-head">
          <div class="opt-pill-row">
            <span class="badge badge-accent">Step 2 of 6</span>
            <span class="badge">Optional · Recommended</span>
          </div>
          <h1>Automatic Japanese Subtitles <span class="hl">(Local + Jimaku)</span></h1>
          <p class="muted">
            Kyomi checks for hoverable Japanese subtitles in order: <strong>inbuilt MKV tracks</strong> → <strong>next to your video</strong> → <strong>your local subtitle folder</strong> → <strong>Jimaku.cc</strong>, and automatically retimes sidecars to match your videos.
          </p>
        </div>

        <div class="inner-box" style="margin-bottom: 12px;">
          <div style="display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap;">
            <div>
              <span class="wiz-label" style="margin-bottom: 2px;">Local Subtitle Folder (Optional · Checked Before Jimaku)</span>
              <small class="faint">Have your own Japanese subtitle pack? Kyomi reads it without modifying any files.</small>
            </div>
            <button type="button" class="btn btn-sm" onclick={pickLocalSubFolder} disabled={addingSubFolder}>
              <Icon name="folder-plus" size={14} /> Add Folder
            </button>
          </div>
          {#if app.localSubtitleFolders.length > 0}
            <div style="display: flex; flex-direction: column; gap: 6px; margin-top: 10px;">
              {#each app.localSubtitleFolders as folder (folder)}
                <div style="display: flex; align-items: center; gap: 8px; padding: 7px 10px; border-radius: 10px; background: rgba(255,255,255,0.04); border: 1px solid var(--line);">
                  <Icon name="folder" size={14} />
                  <span style="flex: 1; min-width: 0; font-family: var(--font-mono); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;" title={folder}>{folder}</span>
                  <button type="button" class="btn btn-ghost btn-sm btn-icon" onclick={() => app.removeLocalSubtitleFolder(folder)} aria-label="Remove folder">
                    <Icon name="x" size={13} />
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <div class="inner-box">
          <label class="wiz-label" for="wiz-jimaku-key">Jimaku.cc API Key (Optional Fallback)</label>
          <div class="inline-input-row">
            <input
              id="wiz-jimaku-key"
              type="password"
              class="input"
              placeholder="Paste your Jimaku.cc API key…"
              bind:value={jimakuKeyDraft}
            />
            <button
              type="button"
              class="btn btn-sm"
              onclick={() => openUrl("https://jimaku.cc/account")}
            >
              <Icon name="external" size={13} /> Get Free Key
            </button>
          </div>

          <div class="toggle-list">
            <div class="toggle-item">
              <div>
                <strong>Auto-fetch <code>.ja</code> sidecars for library &amp; airing shows</strong>
                <small class="faint">Syncs existing library shows immediately and retries delayed airing episodes automatically.</small>
              </div>
              <button
                type="button"
                class="switch"
                class:on={app.jimakuAutoSync}
                role="switch"
                aria-checked={app.jimakuAutoSync}
                aria-label="Auto-fetch Japanese subtitles"
                onclick={() => app.setJimakuAutoSync(!app.jimakuAutoSync)}
              ><span></span></button>
            </div>

            <div class="toggle-item">
              <div>
                <strong>Automatic Alass subtitle retiming</strong>
                <small class="faint">Aligns Japanese cues against embedded reference dialogue tracks (commercial &amp; OP/ED shifts).</small>
              </div>
              <button
                type="button"
                class="switch"
                class:on={app.jimakuAutoRetime}
                role="switch"
                aria-checked={app.jimakuAutoRetime}
                aria-label="Automatic subtitle retiming"
                onclick={() => app.setJimakuAutoRetime(!app.jimakuAutoRetime)}
              ><span></span></button>
            </div>
          </div>
        </div>

        <div class="step-foot">
          <button class="btn btn-ghost" onclick={() => (step = 1)}>
            <Icon name="arrow-left" size={14} /> Back
          </button>
          <div class="foot-right">
            <button class="btn btn-ghost" onclick={() => (step = 3)}>Skip for now</button>
            <button class="btn btn-primary" onclick={saveJimakuAndContinue} disabled={savingJimaku}>
              {jimakuKeyDraft.trim() ? "Save Key & Continue" : "Continue"} <Icon name="chevron-right" size={15} />
            </button>
          </div>
        </div>

      {:else if step === 3}
        <div class="step-head">
          <div class="opt-pill-row">
            <span class="badge badge-accent">Step 3 of 6</span>
            <span class="badge">Recommended for Kyomi Player</span>
          </div>
          <h1>Set up <span class="hl">Yomitan Dictionaries</span></h1>
          <p class="muted">
            Install <strong>JMdict + KANJIDIC</strong> in 1 click or import your own Yomitan <code>.zip</code> dictionaries (pitch accent, frequency, monolingual). Shared automatically with <strong>Kyomi Player</strong> and <strong>Kyomi Mobile</strong>!
          </p>
        </div>

        <div class="inner-box">
          <div class="dict-actions">
            <button class="btn btn-primary" onclick={installRecommendedDicts} disabled={dictBusy}>
              {#if dictBusy}<span class="spinner"></span> Working…{:else}<Icon name="download" size={15} /> Install Recommended (JMdict + KANJIDIC){/if}
            </button>
            <button class="btn" onclick={importCustomDictZip} disabled={dictBusy}>
              <Icon name="upload" size={15} /> Import Yomitan .zip…
            </button>
          </div>

          {#if dictBusy || dictMsg}
            <div class="dict-status">
              {#if dictMsg}<span>{dictMsg}</span>{/if}
              {#if dictBusy}
                <div class="neon-progress" style="margin-top: 8px;">
                  <span style:width={`${Math.max(8, dictPct)}%`}></span>
                </div>
              {/if}
            </div>
          {/if}

          {#if dictionaries.length > 0}
            <div class="dict-installed">
              {#each dictionaries as d (d.id)}
                <div class="dict-chip">
                  <Icon name="check" size={13} stroke={2.8} />
                  <strong>{d.title}</strong>
                  <span class="faint">
                    {d.termCount > 0 ? `${d.termCount.toLocaleString()} terms` : `${d.kanjiCount.toLocaleString()} kanji`}
                  </span>
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <div class="step-foot">
          <button class="btn btn-ghost" onclick={() => (step = 2)}>
            <Icon name="arrow-left" size={14} /> Back
          </button>
          <div class="foot-right">
            <button class="btn btn-ghost" onclick={() => (step = 4)}>Skip for now</button>
            <button class="btn btn-primary" onclick={() => (step = 4)}>
              Continue <Icon name="chevron-right" size={15} />
            </button>
          </div>
        </div>

      {:else if step === 4}
        <div class="step-head">
          <div class="opt-pill-row">
            <span class="badge badge-accent">Step 4 of 6</span>
            <span class="badge">100% Optional</span>
          </div>
          <h1>qBittorrent &amp; RSS <span class="hl">(Optional)</span></h1>
          <p class="muted">
            Want to grab episodes or season batches from inside Kyomi? Connect local <strong>qBittorrent</strong> in 1 click and optionally add an RSS or Prowlarr/Jackett Torznab feed. <em>If you manage your own files, just skip this step!</em>
          </p>
        </div>

        <div class="inner-box">
          <div class="qbit-row" class:ok={!!qbit?.reachable}>
            <div class="cfg-info">
              <div style="display: flex; align-items: center; gap: 8px;">
                <strong>
                  {#if qbit?.reachable}
                    qBittorrent Connected {qbit.version ? `(${qbit.version})` : ""}
                  {:else if qbit?.installed}
                    qBittorrent Detected (WebUI Standby)
                  {:else}
                    qBittorrent Not Detected
                  {/if}
                </strong>
                <span class="badge" class:badge-ok={!!qbit?.reachable}>
                  {qbit?.reachable ? "Ready" : qbit?.installed ? "Installed" : "Optional"}
                </span>
              </div>
              <small class="faint">
                {qbit?.exePath ? qbit.exePath : "Install standard qBittorrent or click Locate EXE if installed in a custom path."}
              </small>
            </div>
            <div style="display: flex; gap: 8px; flex-wrap: wrap;">
              <button class="btn btn-primary btn-sm" onclick={autoConfigQbit} disabled={qbitBusy}>
                {#if qbitBusy}<span class="spinner"></span>{:else}<Icon name="sparkles" size={14} />{/if}
                {qbitBusy ? "Configuring…" : "1-Click Auto-Configure"}
              </button>
              <button class="btn btn-ghost btn-sm" onclick={locateQbitExe} disabled={qbitBusy}>
                <Icon name="folder" size={14} /> Locate EXE
              </button>
              <button class="btn btn-ghost btn-sm" onclick={() => (showManualQbit = !showManualQbit)}>
                <Icon name="info" size={14} /> {showManualQbit ? "Hide Manual Steps" : "Set Up Manually"}
              </button>
            </div>
          </div>

          {#if showManualQbit}
            <div class="idx-mini-form">
              <strong style="font-size: 13px;">Manual qBittorrent WebUI Setup</strong>
              <ol style="margin: 0; padding-left: 18px; font-size: 12.5px; color: var(--text-2); display: flex; flex-direction: column; gap: 4px;">
                <li>In qBittorrent, open <strong>Tools → Options…</strong> (<code>Alt + O</code>) → <strong>Web UI</strong>.</li>
                <li>Check <strong>Web User Interface (Remote control)</strong>, set IP <code>127.0.0.1</code> and Port <code>8080</code>.</li>
                <li>Set a Username &amp; Password, check <strong>Bypass authentication for clients on localhost</strong>, and click <strong>Apply</strong>.</li>
              </ol>
              <div class="two-col" style="margin-top: 4px;">
                <input class="input" bind:value={wizQbitUrl} placeholder="http://127.0.0.1:8080" />
                <div style="display: flex; gap: 6px;">
                  <input class="input" bind:value={wizQbitUser} placeholder="Username (opt)" />
                  <input class="input" type="password" bind:value={wizQbitPass} placeholder="Password (opt)" />
                  <button class="btn btn-primary btn-sm" onclick={saveManualWizQbit}>Test</button>
                </div>
              </div>
            </div>
          {/if}

          <div class="idx-sec">
            <div style="display: flex; justify-content: space-between; align-items: center; gap: 10px;">
              <div>
                <strong style="font-size: 13.5px;">RSS / Torznab Indexers ({app.indexers.length} configured)</strong>
                <small class="faint" style="display: block;">Kyomi ships with zero built-in trackers — add any RSS template (using <code>{"{q}"}</code>) or Torznab API.</small>
              </div>
              {#if !showAddIndexer}
                <button class="btn btn-sm" onclick={() => (showAddIndexer = true)}>
                  <Icon name="plus" size={13} /> Add Indexer
                </button>
              {/if}
            </div>

            {#if showAddIndexer}
              <div class="idx-mini-form">
                <div class="two-col">
                  <input class="input" bind:value={idxName} placeholder="Display Name (e.g. Anime RSS)" />
                  <select class="input select" bind:value={idxKind}>
                    <option value="rss">Standard RSS 2.0 Feed</option>
                    <option value="torznab">Torznab API (Prowlarr / Jackett)</option>
                  </select>
                </div>
                <input
                  class="input"
                  bind:value={idxSearchUrl}
                  placeholder={idxKind === "torznab" ? "http://127.0.0.1:9696/1/api" : "https://example.org/rss?q={q}"}
                />
                {#if idxKind === "torznab"}
                  <input class="input" type="password" bind:value={idxApiKey} placeholder="Torznab API Key" />
                {:else}
                  <input class="input" bind:value={idxLatestUrl} placeholder="Optional Latest RSS URL (for 20-min airing poller)" />
                {/if}
                <div style="display: flex; justify-content: flex-end; gap: 8px;">
                  <button class="btn btn-ghost btn-sm" onclick={() => (showAddIndexer = false)}>Cancel</button>
                  <button
                    class="btn btn-primary btn-sm"
                    onclick={saveQuickIndexer}
                    disabled={savingIdx || !idxName.trim() || !idxSearchUrl.trim()}
                  >
                    {savingIdx ? "Saving…" : "Save Indexer"}
                  </button>
                </div>
              </div>
            {/if}
          </div>
        </div>

        <div class="step-foot">
          <button class="btn btn-ghost" onclick={() => (step = 3)}>
            <Icon name="arrow-left" size={14} /> Back
          </button>
          <div class="foot-right">
            <button class="btn btn-ghost" onclick={() => (step = 5)}>Skip — I don't need downloads</button>
            <button class="btn btn-primary" onclick={() => (step = 5)}>
              Continue <Icon name="chevron-right" size={15} />
            </button>
          </div>
        </div>

      {:else if step === 5}
        <div class="step-head">
          <div class="opt-pill-row">
            <span class="badge badge-accent">Step 5 of 6</span>
            <span class="badge">100% Optional</span>
          </div>
          <h1>Anki Sentence &amp; Vocab Mining <span class="hl">(Optional)</span></h1>
          <p class="muted">
            Use <strong>Anki</strong>? Connect AnkiConnect in 1 click to mine cards straight from Kyomi Player with HD screenshots, anime dialogue audio, and Tokyo Night Animecards styling. <em>Don't use Anki? Skip this — Kyomi also has built-in SRS in the Study tab!</em>
          </p>
        </div>

        <div class="inner-box" style="display: flex; flex-direction: column; gap: 12px;">
          <div class="qbit-row" class:ok={!!ankiStatus?.connected}>
            <div class="cfg-info">
              <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                <strong>
                  {ankiStatus?.connected
                    ? `AnkiConnect v${ankiStatus.version ?? 6} Connected`
                    : "AnkiConnect Not Detected"}
                </strong>
                <span class="badge" class:badge-ok={!!ankiStatus?.connected}>
                  {ankiStatus?.connected ? "Ready" : "Code 2055492159"}
                </span>
              </div>
              <small class="faint">
                {ankiStatus?.connected
                  ? "Anki is running locally — ready to create your Animecards deck."
                  : "Open Anki → Tools → Add-ons → Get Add-ons → enter code 2055492159, then click Refresh."}
              </small>
            </div>
            <button class="btn btn-ghost btn-sm" onclick={refreshWizAnki}>
              <Icon name="refresh" size={13} /> Refresh
            </button>
          </div>

          <div class="qbit-row" class:ok={!!ankiStatus?.ffmpeg.path}>
            <div class="cfg-info">
              <strong>
                {ankiStatus?.ffmpeg.path ? "ffmpeg Ready (Screenshots & Dialogue Audio)" : "Install ffmpeg for Screenshots & Audio Clips"}
              </strong>
              <small class="faint">
                {ankiStatus?.ffmpeg.path
                  ? `${ankiStatus.ffmpeg.source === "managed" ? "Kyomi Managed" : "Detected"} · ${ankiStatus.ffmpeg.path}`
                  : "1-click download into Kyomi's app folder so mined cards automatically include scene screenshots & anime dialogue clips."}
              </small>
            </div>
            {#if ankiStatus?.ffmpeg.path}
              <span class="badge badge-ok">Ready</span>
            {:else}
              <button class="btn btn-primary btn-sm" onclick={wizInstallFfmpeg} disabled={ffmpegBusy}>
                {#if ffmpegBusy}<span class="spinner"></span> Installing…{:else}<Icon name="download" size={14} /> 1-Click Install ffmpeg{/if}
              </button>
            {/if}
          </div>

          {#if ffmpegBusy && ffmpegProg}
            <div class="dict-status">
              <span>{ffmpegProg.stage} ({Math.round(ffmpegProg.percent)}%)</span>
              <div class="neon-progress" style="margin-top: 6px;">
                <span style:width={`${Math.max(5, ffmpegProg.percent)}%`}></span>
              </div>
            </div>
          {/if}

          <div class="wiz-style-wrap">
            <span class="wiz-label">Choose Your Default Animecards Style</span>
            <div class="wiz-style-grid">
              {#each (["vocab", "sentence"] as StudyCardStyle[]) as st}
                {@const info = CARD_STYLE_DESCRIPTIONS[st]}
                <div class="wiz-style-opt" class:active={app.anki.cardStyle === st}>
                  <button
                    type="button"
                    class="wiz-style-btn"
                    onclick={() => app.setAnki("cardStyle", st)}
                  >
                    <strong>
                      {info.label}
                      {#if info.badge}<span class="wiz-rec">{info.badge}</span>{/if}
                    </strong>
                    <small>{info.summary}</small>
                  </button>
                  <button
                    type="button"
                    class="wiz-tip-btn"
                    onclick={() => (ankiTip = ankiTip === st ? null : st)}
                    aria-label={`Explain ${info.label}`}
                    title="Explain this card style"
                  >
                    <Icon name="help" size={14} />
                  </button>
                </div>
              {/each}
            </div>
            {#if ankiTip}
              {@const tip = CARD_STYLE_DESCRIPTIONS[ankiTip]}
              <div class="wiz-tip-box">
                <strong>{tip.label}:</strong> {tip.tooltip}
              </div>
            {/if}
          </div>

          <div style="display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap;">
            <small class="faint">Creates <code>Kyomi Mining</code> deck &amp; <code>Kyomi Anime Card</code> template and turns on mining.</small>
            <button
              class="btn btn-primary btn-sm"
              onclick={wizCreateAnkiTemplate}
              disabled={!ankiStatus?.connected || ankiBusy}
            >
              {#if ankiBusy}<span class="spinner"></span> Creating…{:else}<Icon name="sparkles" size={14} /> 1-Click Set Up Animecards Template{/if}
            </button>
          </div>
        </div>

        <div class="step-foot">
          <button class="btn btn-ghost" onclick={() => (step = 4)}>
            <Icon name="arrow-left" size={14} /> Back
          </button>
          <div class="foot-right">
            <button class="btn btn-ghost" onclick={() => (step = 6)}>Skip — I don't use Anki</button>
            <button class="btn btn-primary" onclick={() => (step = 6)}>
              Continue <Icon name="chevron-right" size={15} />
            </button>
          </div>
        </div>

      {:else if step === 6}
        <div class="step-head">
          <div class="opt-pill-row">
            <span class="badge badge-accent">Step 6 of 6</span>
            <span class="badge">Ready to Immerse</span>
          </div>
          <h1>AniList Sync &amp; <span class="hl">All Set!</span></h1>
          <p class="muted">
            Optionally connect <strong>AniList</strong> for automatic episode scrobbling &amp; list sync — then jump straight into your library, seasonal catalog, or Immersion Hub.
          </p>
        </div>

        <div class="inner-box">
          <div class="qbit-row" class:ok={!!anilist?.connected}>
            <div class="cfg-info">
              <strong>
                {anilist?.connected ? `Signed in as ${anilist.userName ?? "AniList User"}` : "AniList Two-Way Sync (Optional)"}
              </strong>
              <small class="faint">
                {anilist?.connected
                  ? `${anilist.trackedCount.toLocaleString()} anime entries synced · Offline-safe auto-scrobble enabled`
                  : "Sync Watching & Planning lists and auto-scrobble episodes at 90%."}
              </small>
            </div>
            {#if anilist?.connected}
              <span class="badge badge-ok">Connected</span>
            {:else}
              <button class="btn btn-primary btn-sm" onclick={connectAnilist} disabled={anilistConnecting}>
                {#if anilistConnecting}<span class="spinner"></span> Waiting for browser…{:else}<Icon name="user" size={14} /> Sign in with AniList{/if}
              </button>
            {/if}
          </div>

          <div class="summary-grid">
            <div class="sum-item" class:ready={app.libraries.length > 0}>
              <Icon name={app.libraries.length > 0 ? "check" : "folder"} size={15} />
              <span>Library: <strong>{app.libraries.length > 0 ? `${app.libraries[0].name}` : "Add later"}</strong></span>
            </div>
            <div class="sum-item" class:ready={!!app.jimakuApiKey || !!jimakuKeyDraft.trim()}>
              <Icon name={app.jimakuApiKey || jimakuKeyDraft.trim() ? "check" : "subtitles"} size={15} />
              <span>Jimaku Sidecars: <strong>{app.jimakuApiKey || jimakuKeyDraft.trim() ? "Configured" : "Add key later"}</strong></span>
            </div>
            <div class="sum-item" class:ready={dictionaries.length > 0}>
              <Icon name={dictionaries.length > 0 ? "check" : "book-open"} size={15} />
              <span>Yomitan Dicts: <strong>{dictionaries.length > 0 ? `${dictionaries.length} installed` : "Starter built-in"}</strong></span>
            </div>
            <div class="sum-item" class:ready={!!qbit?.reachable || app.indexers.length > 0}>
              <Icon name={qbit?.reachable ? "check" : "download"} size={15} />
              <span>qBittorrent: <strong>{qbit?.reachable ? "Connected" : "Optional"}</strong></span>
            </div>
            <div class="sum-item" class:ready={app.anki.enabled && !!ankiStatus?.connected}>
              <Icon name={app.anki.enabled && ankiStatus?.connected ? "check" : "layers"} size={15} />
              <span>Anki Mining: <strong>{app.anki.enabled ? (ankiStatus?.connected ? "Ready" : "Enabled") : "Optional"}</strong></span>
            </div>
          </div>
        </div>

        <div class="step-foot">
          <button class="btn btn-ghost" onclick={() => (step = 5)}>
            <Icon name="arrow-left" size={14} /> Back
          </button>
          <button class="btn btn-cta" onclick={finishSetup} id="btn-finish-setup">
            <Icon name="sparkles" size={15} /> Start Using Kyomi
          </button>
        </div>
      {/if}
    </div>
  </div>
</section>

<style>
  .wiz-backdrop {
    position: fixed;
    inset: 0;
    z-index: 950;
    background: rgba(6, 8, 15, 0.78);
    backdrop-filter: blur(8px);
  }
  .wiz-wrap {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 36px 24px;
  }
  .wiz-wrap.is-modal {
    position: fixed;
    inset: 0;
    z-index: 951;
    overflow-y: auto;
  }
  .wiz-card {
    width: min(760px, 100%);
    background: var(--glass-tn-strong, var(--surface));
    backdrop-filter: var(--blur-tn, blur(18px));
    border: 1px solid var(--glass-hairline, var(--line));
    border-radius: var(--r-xl);
    box-shadow: var(--sticker-lg), var(--neon-glow);
    padding: 26px 30px 28px;
    display: flex;
    flex-direction: column;
    gap: 20px;
    animation: fade-up 240ms var(--ease);
  }
  .wiz-topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .brand-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .brand-pill {
    display: inline-flex;
    align-items: center;
    padding: 6px 11px 6px 9px;
    border-radius: 10px;
    background: linear-gradient(135deg, #0d101d 0%, #172038 100%);
    border: 1px solid rgba(122, 162, 247, 0.32);
    color: #f8fafc;
    font-family: var(--font-jp);
    font-weight: 800;
    font-size: 15.5px;
    letter-spacing: 0.04em;
    line-height: 1;
    box-shadow: 0 6px 18px -6px rgba(10, 12, 20, 0.85);
  }
  .brand-pill .br-open { color: #f8fafc; margin-right: 1px; }
  .brand-pill .br-play { flex: none; margin: 0 4px 0 1px; }
  .brand-pill .br-close { color: #fb7185; margin-left: 1px; }
  .wiz-eyebrow {
    font-size: 12.5px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-3);
  }
  .stepper {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }
  .step-pill {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--line);
    color: var(--text-2);
    cursor: pointer;
    text-align: left;
    transition: border-color var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
  }
  .step-pill:hover {
    border-color: var(--line-2);
    color: var(--text);
  }
  .step-pill.active {
    border-color: var(--neon-violet);
    background: rgba(167, 139, 250, 0.12);
    color: var(--text);
  }
  .step-pill.done {
    border-color: rgba(52, 211, 153, 0.45);
  }
  .step-num {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    font-size: 11.5px;
    font-weight: 800;
    background: var(--surface-2);
    color: var(--text-2);
    flex-shrink: 0;
  }
  .step-pill.active .step-num {
    background: var(--cta);
    color: var(--on-cta);
  }
  .step-pill.done .step-num {
    background: rgba(52, 211, 153, 0.2);
    color: var(--ok);
  }
  .step-txt {
    min-width: 0;
    display: flex;
    flex-direction: column;
    line-height: 1.2;
  }
  .step-txt strong {
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global(.step-ja) {
    font-size: 10px;
    opacity: 0.65;
  }
  .step-head h1 {
    font-size: clamp(23px, 3.2vw, 30px);
    line-height: 1.15;
    letter-spacing: -0.02em;
    margin: 6px 0 8px;
  }
  .step-head .hl {
    color: var(--neon-violet);
  }
  .step-head p {
    font-size: 14px;
    line-height: 1.55;
    margin: 0;
  }
  .opt-pill-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .inner-box {
    margin-top: 16px;
    padding: 18px 20px;
    border-radius: var(--r-lg);
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .wiz-label {
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--text-3);
  }
  .inline-input-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .inline-input-row .input {
    flex: 1;
  }
  .toggle-list {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-top: 8px;
    border-top: 1px solid var(--line);
  }
  .toggle-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  .toggle-item strong {
    display: block;
    font-size: 13.5px;
  }
  .toggle-item small {
    display: block;
    font-size: 12px;
    margin-top: 2px;
  }
  .cfg-row, .qbit-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
    padding: 12px 14px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
  }
  .qbit-row.ok {
    border-color: rgba(52, 211, 153, 0.45);
  }
  .cfg-badge.ok {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: rgba(52, 211, 153, 0.18);
    color: var(--ok);
    flex-shrink: 0;
  }
  .cfg-info {
    flex: 1;
    min-width: 200px;
  }
  .cfg-info strong {
    display: block;
    font-size: 14px;
  }
  .cfg-info small {
    display: block;
    font-size: 12px;
    margin-top: 2px;
  }
  .dict-actions {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
  }
  .dict-status {
    font-size: 12.5px;
    color: var(--text-2);
  }
  .dict-installed {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .dict-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-radius: var(--r-pill);
    background: rgba(52, 211, 153, 0.12);
    border: 1px solid rgba(52, 211, 153, 0.35);
    font-size: 12px;
  }
  .idx-sec {
    padding-top: 12px;
    border-top: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .idx-mini-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
  }
  .two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .summary-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .sum-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--r-md);
    background: var(--surface-2);
    border: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--text-2);
  }
  .sum-item.ready {
    border-color: rgba(52, 211, 153, 0.4);
    color: var(--text);
  }
  .step-foot {
    margin-top: 18px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .foot-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .wiz-style-wrap {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .wiz-style-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .wiz-style-opt {
    display: flex;
    align-items: stretch;
    border-radius: var(--r-md);
    border: 1px solid var(--line);
    background: var(--surface);
    overflow: hidden;
  }
  .wiz-style-opt.active {
    border-color: var(--neon-violet);
    background: rgba(167, 139, 250, 0.14);
  }
  .wiz-style-btn {
    flex: 1;
    border: none;
    background: transparent;
    color: var(--text);
    text-align: left;
    padding: 9px 11px;
    cursor: pointer;
    font-family: inherit;
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12.5px;
  }
  .wiz-style-btn small { color: var(--text-3); font-size: 11px; line-height: 1.35; }
  .wiz-rec {
    margin-left: 5px;
    font-size: 9.5px;
    padding: 1px 6px;
    border-radius: 99px;
    background: rgba(52, 211, 153, 0.2);
    color: #6ee7b7;
    text-transform: uppercase;
  }
  .wiz-tip-btn {
    width: 36px;
    padding: 0;
    line-height: 0;
    border: none;
    border-left: 1px solid var(--line);
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .wiz-tip-btn:hover { color: var(--text); background: rgba(167, 139, 250, 0.14); }
  .wiz-tip-box {
    padding: 9px 12px;
    border-radius: var(--r-md);
    background: rgba(167, 139, 250, 0.1);
    border: 1px solid rgba(167, 139, 250, 0.32);
    font-size: 12px;
    color: var(--text-2);
    line-height: 1.45;
  }
  @media (max-width: 680px) {
    .stepper {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .two-col, .summary-grid {
      grid-template-columns: 1fr;
    }
    .wiz-card {
      padding: 20px;
    }
  }
</style>
