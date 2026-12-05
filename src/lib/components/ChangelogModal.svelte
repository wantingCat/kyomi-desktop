<script lang="ts">
  import { changelogModal } from "$lib/changelogModal.svelte";
  import { CHANGELOG } from "$lib/changelog";
  import Icon from "./Icon.svelte";

  function handleKeydown(e: KeyboardEvent) {
    if (!changelogModal.visible) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation();
      changelogModal.close();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if changelogModal.visible}
  <div class="backdrop" onclick={() => changelogModal.close()} role="presentation"></div>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="changelog-modal-title">
    <header>
      <div class="header-left">
        <div class="sparkle-badge">
          <Icon name="sparkles" size={16} stroke={2.5} />
          <span>WHAT'S NEW</span>
        </div>
        <div class="header-titles">
          <h2 id="changelog-modal-title">Kyomi v{changelogModal.currentRelease.version}</h2>
          <span class="release-date">{changelogModal.currentRelease.date}</span>
        </div>
      </div>
      <button class="close-btn" onclick={() => changelogModal.close()} aria-label="Close changelog" title="Close">
        <Icon name="x" size={18} stroke={2.5} />
      </button>
    </header>

    <div class="version-tabs" role="tablist">
      {#each CHANGELOG as rel}
        <button
          class="version-tab"
          class:active={changelogModal.activeVersion === rel.version}
          onclick={() => changelogModal.selectVersion(rel.version)}
          role="tab"
          aria-selected={changelogModal.activeVersion === rel.version}
        >
          <span>v{rel.version}</span>
          {#if rel.badge}
            <span class="tab-badge">{rel.badge}</span>
          {/if}
        </button>
      {/each}
    </div>

    <div class="content">
      <div class="summary-card">
        <h3>{changelogModal.currentRelease.title}</h3>
        <p>{changelogModal.currentRelease.summary}</p>
      </div>

      <div class="items-list">
        {#each changelogModal.currentRelease.items as item}
          <div class="change-item change-{item.type}">
            <div class="badge-col">
              {#if item.type === "new"}
                <span class="type-badge badge-new">NEW</span>
              {:else if item.type === "improvement"}
                <span class="type-badge badge-imp">IMPROVED</span>
              {:else}
                <span class="type-badge badge-fix">FIXED</span>
              {/if}
            </div>
            <div class="item-text">
              {item.text}
            </div>
          </div>
        {/each}
      </div>
    </div>

    <footer>
      <div></div>
      <button class="btn btn-primary btn-cta" onclick={() => changelogModal.close()} id="changelog-dismiss">
        <span>Got it, let's explore!</span>
      </button>
    </footer>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(10, 6, 8, 0.78);
    backdrop-filter: blur(10px);
    z-index: 9998;
  }
  .dialog {
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: min(640px, calc(100vw - 32px));
    max-height: calc(100vh - 64px);
    background: var(--glass-tn-strong);
    backdrop-filter: var(--blur-tn);
    -webkit-backdrop-filter: var(--blur-tn);
    border: 1px solid var(--glass-hairline);
    border-radius: var(--r-xl);
    box-shadow: var(--sticker-lg), var(--neon-glow);
    z-index: 9999;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    color: var(--text);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 20px 24px 14px;
    border-bottom: 1px solid var(--line);
    background: linear-gradient(180deg, rgba(167, 139, 250, 0.08) 0%, transparent 100%);
  }
  .header-left {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .sparkle-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.08em;
    color: var(--neon-violet);
    text-transform: uppercase;
  }
  .header-titles {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  .header-titles h2 {
    font-size: 24px;
    font-weight: 800;
  }
  .release-date {
    font-size: 13px;
    color: var(--text-2);
  }
  .close-btn {
    background: transparent;
    border: none;
    color: var(--text-2);
    cursor: pointer;
    padding: 8px;
    border-radius: 10px;
  }
  .version-tabs {
    display: flex;
    gap: 6px;
    padding: 10px 24px 6px;
    background: rgba(0, 0, 0, 0.15);
    overflow-x: auto;
  }
  .version-tab {
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--line);
    color: var(--text-2);
    font-size: 12px;
    font-weight: 700;
    padding: 6px 14px;
    border-radius: 999px;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .version-tab.active {
    background: var(--neon-violet);
    color: #0b0d14;
    border-color: var(--neon-violet);
  }
  .tab-badge {
    font-size: 9px;
    padding: 2px 6px;
    border-radius: 999px;
    background: rgba(0, 0, 0, 0.25);
    color: #fff;
    text-transform: uppercase;
  }
  .content {
    flex: 1;
    overflow-y: auto;
    padding: 16px 24px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .summary-card {
    background: rgba(167, 139, 250, 0.08);
    border: 1px solid rgba(167, 139, 250, 0.22);
    border-radius: 14px;
    padding: 14px 18px;
  }
  .summary-card h3 {
    margin: 0 0 4px;
    font-size: 15px;
    font-weight: 800;
  }
  .summary-card p {
    font-size: 13px;
    line-height: 1.45;
    color: var(--text-2);
  }
  .items-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .change-item {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid var(--line);
    border-radius: 12px;
    padding: 10px 14px;
    font-size: 13px;
    line-height: 1.45;
  }
  .type-badge {
    font-size: 10px;
    font-weight: 800;
    padding: 3px 8px;
    border-radius: 6px;
    letter-spacing: 0.04em;
    display: inline-block;
  }
  .badge-new {
    background: rgba(167, 139, 250, 0.22);
    color: #c4b5fd;
    border: 1px solid rgba(167, 139, 250, 0.4);
  }
  .badge-imp {
    background: rgba(244, 114, 182, 0.2);
    color: #f472b6;
    border: 1px solid rgba(244, 114, 182, 0.35);
  }
  .badge-fix {
    background: rgba(52, 211, 153, 0.2);
    color: #34d399;
    border: 1px solid rgba(52, 211, 153, 0.35);
  }
  .item-text {
    flex: 1;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 24px 18px;
    border-top: 1px solid var(--line);
    background: rgba(0, 0, 0, 0.2);
  }
</style>
