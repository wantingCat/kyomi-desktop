<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { api, events, type ImmersionOverview, type ImmersionWordItem } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import VocabBankTab from "$lib/components/study/VocabBankTab.svelte";
  import { JA } from "$lib/ja";

  type StudyTab = "vocab" | "test" | "kana" | "rush";

  const TABS: { id: StudyTab; label: string; ja: string; icon: string }[] = [
    { id: "vocab", label: "Vocabulary Bank", ja: "単語帳", icon: "book-open" },
    { id: "test", label: "Self-Test", ja: "テスト", icon: "sparkles" },
    { id: "kana", label: "Kana Practice", ja: "かな練習", icon: "languages" },
    { id: "rush", label: "Kotoba Rush", ja: "言葉ラッシュ", icon: "flame" },
  ];

  function parseTab(raw: string | null): StudyTab {
    if (raw === "test" || raw === "kana" || raw === "rush" || raw === "vocab") return raw;
    return "vocab";
  }

  let activeTab = $state<StudyTab>(parseTab(page.url.searchParams.get("tab")));
  let overview = $state<ImmersionOverview | null>(null);
  let loading = $state(true);
  let customTestPool = $state<ImmersionWordItem[] | null>(null);

  $effect(() => {
    const param = page.url.searchParams.get("tab");
    if (param) {
      activeTab = parseTab(param);
    }
  });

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
      overview = await api.getImmersionOverview();
    } catch (e) {
      if (!silent) app.toast(`Failed to load study data: ${e}`, "error");
    } finally {
      if (!silent) loading = false;
    }
  }

  function switchTab(tab: StudyTab) {
    activeTab = tab;
    void goto(`/study?tab=${tab}`, { replaceState: true, noScroll: true, keepFocus: true });
  }

  function launchTestWithWords(words: ImmersionWordItem[]) {
    customTestPool = words;
    switchTab("test");
  }
</script>

<svelte:head>
  <title>Study · Kyomi</title>
</svelte:head>

<div class="study-page">
  <header class="sd-header">
    <Ja text={JA.pages.study.ja} class="kanji-watermark" />
    <div class="sd-title-group">
      <div class="sd-eyebrow">
        <Icon name="book-open" size={14} />
        <span>興味 · JAPANESE STUDY HUB</span>
      </div>
      <h1>Study <Ja text={JA.pages.study.ja} class="ja-sub" /></h1>
      <p class="sd-subtitle">
        Review looked-up anime vocabulary, train kana speed, and sharpen recall in Kotoba Rush.
      </p>
    </div>

    <nav class="sd-tabs" aria-label="Study sections">
      {#each TABS as tab (tab.id)}
        <button
          type="button"
          class="sd-tab"
          class:active={activeTab === tab.id}
          onclick={() => switchTab(tab.id)}
          id={`study-tab-${tab.id}`}
        >
          <Icon name={tab.icon} size={15} />
          <span class="tab-txt">
            <span>{tab.label}</span>
            <Ja text={tab.ja} class="tab-ja" />
          </span>
          {#if tab.id === "vocab" && overview && overview.uniqueWordsCount > 0}
            <span class="tab-badge">{overview.uniqueWordsCount}</span>
          {:else if tab.id === "test" && overview && overview.dueWordsCount > 0}
            <span class="tab-badge due">{overview.dueWordsCount}</span>
          {/if}
        </button>
      {/each}
    </nav>
  </header>

  {#if loading && !overview && (activeTab === "vocab" || activeTab === "test")}
    <div class="sd-loading">
      <span class="spinner"></span>
      <span>Loading your vocabulary bank…</span>
    </div>
  {:else if activeTab === "vocab" && overview}
    <VocabBankTab
      {overview}
      onRefresh={() => loadOverview(true)}
      onTestWords={launchTestWithWords}
    />
  {:else if activeTab === "test"}
    <div class="sd-placeholder">
      <Icon name="sparkles" size={28} />
      <h3>Self-Test SRS</h3>
      <p>
        {#if customTestPool}
          {customTestPool.length} words queued for Self-Test.
        {:else}
          Focused Vocab &amp; Sentence card recall deck coming next.
        {/if}
      </p>
    </div>
  {:else if activeTab === "kana"}
    <div class="sd-placeholder">
      <Icon name="languages" size={28} />
      <h3>Kana Practice</h3>
      <p>Hiragana, Katakana &amp; Mixed speed trainer coming next.</p>
    </div>
  {:else if activeTab === "rush"}
    <div class="sd-placeholder">
      <Icon name="flame" size={28} />
      <h3>Kotoba Rush</h3>
      <p>Shinjuku skyline typing defense coming next.</p>
    </div>
  {/if}
</div>

<style>
  .study-page {
    padding: calc(var(--nav-h) + var(--nav-inset) + 24px) 34px 64px;
    max-width: 1480px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  .sd-header {
    position: relative;
    overflow: visible;
    isolation: isolate;
    padding: 14px 0 6px;
    min-height: 100px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .sd-title-group,
  .sd-tabs {
    position: relative;
    z-index: 1;
  }
  .sd-eyebrow {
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
  .sd-title-group h1 {
    font-size: 34px;
    font-weight: 800;
    letter-spacing: -0.02em;
    margin: 0;
    color: var(--text);
  }
  .sd-subtitle {
    margin: 4px 0 0;
    font-size: 13.5px;
    color: var(--text-2);
  }
  .sd-tabs {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding: 6px;
    border-radius: 14px;
    background: var(--surface);
    box-shadow: var(--shadow-sm);
    align-self: flex-start;
  }
  .sd-tab {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 9px 15px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-2);
    font-family: inherit;
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
    transition: all 140ms var(--ease);
  }
  .sd-tab:hover {
    color: var(--text);
    background: var(--surface-2);
  }
  .sd-tab.active {
    background: var(--cta);
    background-origin: border-box;
    background-clip: border-box;
    color: var(--on-cta);
    box-shadow: var(--neon-glow);
  }
  .tab-txt {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
  }
  .sd-tab :global(.tab-ja) {
    font-size: 11px;
    opacity: 0.78;
    font-weight: 500;
  }
  .tab-badge {
    font-size: 11px;
    font-weight: 800;
    padding: 1px 7px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.14);
    font-variant-numeric: tabular-nums;
  }
  .tab-badge.due {
    background: rgba(244, 114, 182, 0.25);
    color: #fbcfe8;
  }
  .sd-tab.active .tab-badge {
    background: rgba(11, 13, 20, 0.25);
    color: #ffffff;
  }
  .sd-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 80px 20px;
    color: var(--text-2);
    font-size: 14px;
  }
  .sd-placeholder {
    background: var(--surface);
    border: 1px dashed var(--border-strong);
    border-radius: 16px;
    padding: 64px 24px;
    text-align: center;
    color: var(--text-2);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }
  .sd-placeholder h3 { margin: 4px 0 0; color: var(--text); }
  .sd-placeholder p { margin: 0; font-size: 13.5px; }
</style>
