<script lang="ts">
  import { tick } from "svelte";
  import { page } from "$app/state";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { JA } from "$lib/ja";
  import LibrarySettings from "./LibrarySettings.svelte";
  import StorageSettings from "./StorageSettings.svelte";
  import PlayerSettings from "./PlayerSettings.svelte";
  import DownloaderSettings from "./DownloaderSettings.svelte";
  import SubtitlesDictSettings from "./SubtitlesDictSettings.svelte";
  import AnkiSettings from "./AnkiSettings.svelte";
  import IntegrationsSettings from "./IntegrationsSettings.svelte";
  import BackupSettings from "./BackupSettings.svelte";

  type CatId = "library" | "storage" | "player" | "downloader" | "subtitles" | "anki" | "integrations" | "backup";

  const CATEGORIES: { id: CatId; label: string; ja: string; icon: string }[] = [
    { id: "library", label: "Library", ja: JA.settings.library, icon: "library" },
    { id: "storage", label: "Storage", ja: "容量", icon: "hard-drive" },
    { id: "player", label: "Kyomi Player", ja: JA.settings.playback, icon: "play" },
    { id: "downloader", label: "Downloader & RSS", ja: "ダウンロード", icon: "download" },
    { id: "subtitles", label: "Subtitles & Dicts", ja: "字幕・辞書", icon: "subtitles" },
    { id: "anki", label: "Anki Mining", ja: "暗記", icon: "layers" },
    { id: "integrations", label: "Sync & Mobile", ja: "連携・モバイル", icon: "smartphone" },
    { id: "backup", label: "Backup & About", ja: JA.settings.about, icon: "archive" },
  ];

  const CAT_KEY = "kyomi.settings.category";
  function loadCat(): CatId {
    const param = page.url.searchParams.get("tab");
    if (param && CATEGORIES.some((c) => c.id === param)) return param as CatId;
    try {
      const v = localStorage.getItem(CAT_KEY);
      if (v && CATEGORIES.some((c) => c.id === v)) return v as CatId;
    } catch {}
    return "library";
  }

  let active = $state<CatId>(loadCat());
  let query = $state("");
  let rootEl = $state<HTMLElement>();
  let searchEl = $state<HTMLInputElement>();

  $effect(() => {
    const param = page.url.searchParams.get("tab");
    if (param && CATEGORIES.some((c) => c.id === param)) {
      active = param as CatId;
      query = "";
    }
  });

  const catOf = (id: CatId) => CATEGORIES.find((c) => c.id === id)!;

  type Entry = { cat: CatId; label: string; hint: string; target: string; kw: string };
  const INDEX: Entry[] = [
    { cat: "library", label: "Anime libraries & folders", hint: "Create libraries, add folders, or rescan", target: "set-libraries", kw: "folder path add scan library" },
    { cat: "library", label: "Live folder watcher", hint: "Auto-import completed qBittorrent files", target: "pref-folder-watcher", kw: "watcher auto rescan qbittorrent" },
    { cat: "library", label: "Japanese accents", hint: "Native titles & kanji labels (日本語アクセント)", target: "set-japanese-accents", kw: "japanese kanji native theme appearance" },
    { cat: "library", label: "Updates & changelog", hint: "Auto-update checks and What's New", target: "set-updates", kw: "update version changelog release" },
    { cat: "storage", label: "Drive space & library breakdown", hint: "Free space per drive, watched reclaimable space & artwork cache", target: "set-storage-drives", kw: "storage disk drive space gb cleanup cache artwork footprint" },
    { cat: "storage", label: "Auto-delete watched episodes", hint: "Automatically clean episodes finished in Kyomi Player & Recycle Bin mode", target: "set-storage-autodelete", kw: "auto delete watched recycle bin trash permanent delay protect" },
    { cat: "storage", label: "Shows by size", hint: "See largest shows, protect favorites & clean watched episodes", target: "set-storage-shows", kw: "shows size largest delete extras bonus protect shield" },
    { cat: "player", label: "Playback & watch tracking", hint: "Watched threshold, resume, autoplay & seekbar previews", target: "set-player-playback", kw: "player kyomi playback threshold resume autoplay thumbnail hud" },
    { cat: "player", label: "Opening & Ending skip", hint: "Skip Opening/Ending [Tab] button, seekbar markers & auto-skip", target: "set-player-skip", kw: "skip opening ending op ed aniskip intro outro tab" },
    { cat: "player", label: "Subtitle appearance & Furigana", hint: "Font, size, outline, position, furigana default & auto-pause", target: "set-player-subs", kw: "subtitle font size scale offset stroke furigana pause cursor" },
    { cat: "player", label: "Dictionary hover lookup", hint: "Hover vs Shift trigger, delay, pause on hover & popup size", target: "set-player-lookup", kw: "yomitan lookup hover shift delay pause popup glossary" },
    { cat: "player", label: "Player keyboard shortcuts", hint: "Cheat sheet for playback, subtitles & OP/ED skip keys", target: "set-player-shortcuts", kw: "keybind shortcut hotkey tab space furigana" },
    { cat: "downloader", label: "qBittorrent integration", hint: "1-Click Auto-Configure localhost WebUI & launch minimized", target: "set-qbit", kw: "qbittorrent torrent webui port magnet seed" },
    { cat: "downloader", label: "RSS & Torznab indexers", hint: "Add Prowlarr, Jackett, or standard RSS search templates", target: "set-indexers", kw: "rss torznab prowlarr jackett feed indexer search" },
    { cat: "downloader", label: "SeaDex Best Release badges", hint: "Highlight curated video/audio encodes via releases.moe", target: "set-seadex", kw: "seadex releases.moe best quality resolution 1080p dub" },
    { cat: "downloader", label: "Airing RSS auto-downloads", hint: "20-minute background poller for airing episodes", target: "set-rss-subs", kw: "airing auto subscribe rss poll" },
    { cat: "subtitles", label: "Local subtitle folders", hint: "Use your offline Japanese subtitle archive before Jimaku", target: "set-local-subs", kw: "local subtitle folder archive offline pack srt ass" },
    { cat: "subtitles", label: "Jimaku Japanese sidecars", hint: "API key, portable .ja.srt/.ja.ass sidecars & airing retries", target: "set-jimaku", kw: "jimaku japanese subtitle sidecar srt ass alass retime" },
    { cat: "subtitles", label: "Shared Yomitan dictionaries", hint: "1-click JMdict + KANJIDIC or custom .zip import", target: "set-yomitan", kw: "yomitan dictionary jmdict kanjidic pitch furigana zip" },
    { cat: "subtitles", label: "Audio & subtitle priority", hint: "Default Japanese audio & subtitle fallback languages", target: "set-tracks", kw: "audio subtitle language track jpn eng" },
    { cat: "anki", label: "AnkiConnect mining bridge", hint: "Enable 1-click Anki mining, AnkiConnect URL & add-on status", target: "set-anki-connect", kw: "anki ankiconnect mine card 2055492159" },
    { cat: "anki", label: "Scene media extractor (ffmpeg)", hint: "1-click ffmpeg install for anime screenshots & dialogue audio", target: "set-anki-ffmpeg", kw: "ffmpeg screenshot audio clip extract anki media" },
    { cat: "anki", label: "Animecards Vocab vs Sentence Card", hint: "1-click Kyomi Anime Card template & default card style", target: "set-anki-template", kw: "animecards vocab sentence card template kyomi model style" },
    { cat: "anki", label: "Anki deck & field mapping", hint: "Choose target deck, note type (Lapis/Kaishi) & auto-guess fields", target: "set-anki-mapping", kw: "deck model field map lapis kaishi tags duplicate" },
    { cat: "anki", label: "Anki media & post-session recap", hint: "Audio padding, screenshot toggle & post-episode recap sheet", target: "set-anki-media", kw: "recap audio padding screenshot word audio review" },
    { cat: "integrations", label: "AniList two-way sync", hint: "OAuth sign-in, offline scrobble queue & Immersion list", target: "set-anilist", kw: "anilist oauth sync scrobble list immersion" },
    { cat: "integrations", label: "Kyomi Mobile Wi-Fi sync", hint: "Discover mobile app on LAN (:8080) & send Yomitan dictionaries", target: "set-ipad", kw: "mobile phone tablet ipad wifi lan sync transfer dictionaries" },
    { cat: "integrations", label: "Discord Rich Presence & Fanart.tv", hint: "Discord activity status and ClearLogo API key", target: "set-discord", kw: "discord rpc spoiler fanart clearlogo" },
    { cat: "backup", label: "Backup & restore", hint: "Export or import secret-redacted JSON backups", target: "set-backup", kw: "backup export import restore kura migrate" },
    { cat: "backup", label: "Diagnostics & logs", hint: "Copy redacted system report and view recent logs", target: "set-diagnostics", kw: "diagnostics debug log issue version gpl" },
  ];

  const results = $derived.by(() => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return [];
    return INDEX.filter((e) => {
      const hay = `${e.label} ${e.hint} ${e.kw} ${catOf(e.cat).label}`.toLowerCase();
      return words.every((w) => hay.includes(w));
    });
  });

  function go(id: CatId) {
    query = "";
    if (active !== id) rootEl?.scrollIntoView({ block: "start" });
    active = id;
    try {
      localStorage.setItem(CAT_KEY, id);
    } catch {}
  }

  async function jump(e: Entry) {
    go(e.cat);
    await tick();
    const el = document.getElementById(e.target);
    if (!el) return;
    el.scrollIntoView({ behavior: "smooth", block: "center" });
    el.classList.remove("flash");
    void el.offsetWidth;
    el.classList.add("flash");
    setTimeout(() => el.classList.remove("flash"), 1600);
  }

  function onWindowKey(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
      e.preventDefault();
      searchEl?.focus();
      searchEl?.select();
    }
  }
</script>

<svelte:window onkeydown={onWindowKey} />

<svelte:head><title>Settings · Kyomi</title></svelte:head>

<div class="page settings-page" bind:this={rootEl}>
  <header class="head">
    <Ja text={JA.pages.settings.ja} class="kanji-watermark" />
    <h1>Settings <Ja text={JA.pages.settings.ja} class="ja-sub" /></h1>
    <p class="muted">Configure your local anime folders, qBittorrent indexers, Japanese sidecars, and mobile sync.</p>
  </header>

  <div class="layout">
    <aside class="side">
      <div class="search">
        <Icon name="search" size={15} />
        <input
          bind:this={searchEl}
          bind:value={query}
          type="search"
          placeholder="Search settings…"
          aria-label="Search settings"
          id="settings-search"
          autocomplete="off"
          spellcheck="false"
          onkeydown={(e) => {
            if (e.key === "Escape") query = "";
            if (e.key === "Enter" && results[0]) void jump(results[0]);
          }}
        />
        {#if query}
          <button class="clear" onclick={() => (query = "")} aria-label="Clear search">
            <Icon name="x" size={13} />
          </button>
        {:else}
          <kbd>Ctrl F</kbd>
        {/if}
      </div>

      <nav class="cats" aria-label="Settings categories">
        {#each CATEGORIES as c (c.id)}
          <button
            class="cat"
            class:on={active === c.id && !query}
            aria-current={active === c.id && !query ? "page" : undefined}
            onclick={() => go(c.id)}
            id={`settings-cat-${c.id}`}
          >
            <span class="cat-icon"><Icon name={c.icon} size={16} /></span>
            <span class="cat-text">
              <span class="cat-label">{c.label}</span>
              <Ja text={c.ja} class="cat-ja" />
            </span>
          </button>
        {/each}
      </nav>
    </aside>

    <div class="content">
      {#if query.trim()}
        <section class="results-block">
          <h2 class="section-title">{results.length} result{results.length === 1 ? "" : "s"} for “{query.trim()}”</h2>
          {#if results.length}
            <div class="result-list">
              {#each results as r (r.cat + r.label)}
                <button class="result" onclick={() => jump(r)}>
                  <span class="r-icon"><Icon name={catOf(r.cat).icon} size={16} /></span>
                  <span class="r-text">
                    <strong>{r.label}</strong>
                    <small>{catOf(r.cat).label} · {r.hint}</small>
                  </span>
                  <Icon name="chevron-right" size={16} />
                </button>
              {/each}
            </div>
          {:else}
            <div class="empty-search">
              <strong>Nothing matches that.</strong>
              <p class="faint">Try “qbittorrent”, “jimaku”, “yomitan”, or “mobile”.</p>
            </div>
          {/if}
        </section>
      {:else}
        {#key active}
          <div class="pane">
            {#if active === "library"}
              <LibrarySettings />
            {:else if active === "storage"}
              <StorageSettings />
            {:else if active === "player"}
              <PlayerSettings />
            {:else if active === "downloader"}
              <DownloaderSettings />
            {:else if active === "subtitles"}
              <SubtitlesDictSettings />
            {:else if active === "anki"}
              <AnkiSettings />
            {:else if active === "integrations"}
              <IntegrationsSettings />
            {:else if active === "backup"}
              <BackupSettings />
            {/if}
          </div>
        {/key}
      {/if}
    </div>
  </div>
</div>

<style>
  .settings-page {
    max-width: 1180px;
    padding-top: calc(var(--nav-h) + var(--nav-inset) + 28px);
  }
  .head {
    position: relative;
    overflow: visible;
    isolation: isolate;
    margin: 0 0 28px;
    padding: 14px 0 12px;
    min-height: 100px;
  }
  .head > h1, .head > p {
    position: relative;
    z-index: 1;
  }
  .head h1 {
    font-size: 34px;
    font-weight: 700;
    letter-spacing: -0.02em;
  }
  .head p { margin-top: 6px; }
  .layout {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr);
    gap: 32px;
    align-items: start;
  }
  .content { min-width: 0; }
  .pane { animation: fade-up 240ms var(--ease); }
  .side {
    position: sticky;
    top: calc(var(--nav-h) + var(--nav-inset) + 12px);
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 40px;
    padding: 0 10px 0 12px;
    border-radius: var(--r-pill);
    background: var(--surface);
    color: var(--text-2);
    transition: box-shadow var(--t-fast) var(--ease);
  }
  .search:focus-within {
    color: var(--text);
    box-shadow: 0 0 0 2px var(--neon-violet), var(--neon-glow);
  }
  .search input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 14px;
  }
  .search input::-webkit-search-cancel-button { display: none; }
  .search kbd {
    font-size: 10.5px;
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--surface-3);
    color: var(--text-2);
  }
  .search .clear {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border: 0;
    border-radius: 50%;
    background: var(--surface-2);
    color: var(--text-2);
    cursor: pointer;
  }
  .cats { display: flex; flex-direction: column; gap: 4px; }
  .cat {
    display: flex;
    align-items: center;
    gap: 11px;
    min-height: 48px;
    padding: 8px 10px;
    border-radius: var(--r-md);
    border: 0;
    background: transparent;
    color: var(--text-2);
    font: inherit;
    font-size: 14px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease), color var(--t-fast) var(--ease);
  }
  .cat:hover { background: var(--surface); color: var(--text); }
  .cat.on {
    background: var(--surface-2);
    color: var(--text);
    box-shadow: inset 2px 0 0 var(--neon-violet);
  }
  .cat-icon {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    flex: none;
    border-radius: 9px;
    background: var(--surface);
    color: var(--text-2);
  }
  .cat.on .cat-icon {
    background: var(--cta);
    color: var(--on-cta);
  }
  .cat-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.25;
  }
  .cat-label {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cat :global(.cat-ja) {
    font-size: 10.5px;
    color: var(--text-2);
  }
  .result-list { display: flex; flex-direction: column; gap: 10px; }
  .result {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 16px;
    border-radius: var(--r-md);
    border: 0;
    background: var(--surface);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    box-shadow: var(--shadow-sm);
  }
  .result:hover { background: var(--surface-2); box-shadow: var(--neon-glow); }
  .r-icon {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: var(--cta);
    color: var(--on-cta);
    display: grid;
    place-items: center;
    flex: none;
  }
  .r-text { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .r-text small { color: var(--text-2); font-size: 12.5px; }
  .empty-search {
    padding: 22px;
    border-radius: var(--r-md);
    background: var(--surface);
  }
  .content :global(.flash) {
    animation: -global-kyomi-settings-flash 1.6s var(--ease);
    border-radius: var(--r-md);
  }
  @keyframes -global-kyomi-settings-flash {
    0%, 60% {
      box-shadow: 0 0 0 2px var(--neon-violet), var(--neon-glow);
    }
    100% {
      box-shadow: 0 0 0 2px transparent;
    }
  }
  @media (max-width: 860px) {
    .layout { grid-template-columns: 1fr; gap: 20px; }
    .side { position: static; }
    .cats { flex-direction: row; overflow-x: auto; padding-bottom: 6px; }
    .cat { flex: none; }
  }
</style>
