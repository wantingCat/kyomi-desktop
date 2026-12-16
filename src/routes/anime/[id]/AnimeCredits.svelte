<script lang="ts">
  import type { MediaDetail } from "$lib/api";
  import Ja from "$lib/components/Ja.svelte";
  import { JA } from "$lib/ja";

  let { d, selectedPerson = $bindable(), showAllChars = $bindable() }: {
    d: MediaDetail;
    selectedPerson: { id: number; name: string } | null;
    showAllChars: boolean;
  } = $props();
</script>

{#if d.characters && d.characters.length > 0}
  {@const shownChars = showAllChars ? d.characters : d.characters.slice(0, 8)}
  <section class="block" id="detail-characters">
    <h2 class="section-title">
      Characters &amp; Voice Cast <Ja text={JA.rows.characters} class="ja-sub" /> <span class="count">{d.characters.length}</span>
    </h2>
    <div class="chars-grid">
      {#each shownChars as ch (ch.characterId + "-" + (ch.vaId ?? 0))}
        <div class="char-card">
          <div class="char-side">
            <div class="char-avatar">
              {#if ch.imageUrl}<img src={ch.imageUrl} alt={ch.nameFull} loading="lazy" />{/if}
            </div>
            <div class="char-text">
              <strong title={ch.nameFull}>{ch.nameFull}</strong>
              {#if ch.role}<span class="char-role">{ch.role.charAt(0) + ch.role.slice(1).toLowerCase()}</span>{/if}
            </div>
          </div>

          {#if ch.vaId && ch.vaNameFull}
            <button
              class="va-side"
              onclick={() => (selectedPerson = { id: ch.vaId!, name: ch.vaNameFull! })}
              title={`View other anime with ${ch.vaNameFull}`}
            >
              <div class="va-text">
                <strong title={ch.vaNameFull}>{ch.vaNameFull}</strong>
                {#if ch.vaNameNative}<span class="char-role jp">{ch.vaNameNative}</span>{:else}<span class="char-role">Japanese VA</span>{/if}
              </div>
              <div class="char-avatar va-avatar">
                {#if ch.vaImageUrl}<img src={ch.vaImageUrl} alt={ch.vaNameFull} loading="lazy" />{/if}
              </div>
            </button>
          {/if}
        </div>
      {/each}
    </div>
    {#if d.characters.length > 8}
      <button class="more" onclick={() => (showAllChars = !showAllChars)}>
        {showAllChars ? "Show fewer characters" : `Show all ${d.characters.length} characters`}
      </button>
    {/if}
  </section>
{/if}

{#if d.staff && d.staff.length > 0}
  <section class="block" id="detail-staff">
    <h2 class="section-title">
      Staff <Ja text={JA.rows.staff} class="ja-sub" /> <span class="count">{d.staff.length}</span>
    </h2>
    <div class="staff-grid">
      {#each d.staff as st, idx (st.staffId + "-" + idx)}
        <button
          class="staff-card"
          onclick={() => (selectedPerson = { id: st.staffId, name: st.nameFull })}
          title={`View other anime by ${st.nameFull}`}
        >
          <div class="char-avatar">
            {#if st.imageUrl}<img src={st.imageUrl} alt={st.nameFull} loading="lazy" />{/if}
          </div>
          <div class="char-text">
            <strong title={st.nameFull}>{st.nameFull}</strong>
            <span class="char-role" title={st.role ?? ""}>{st.role ?? "Staff"}</span>
          </div>
        </button>
      {/each}
    </div>
  </section>
{/if}

<style>
  .block { margin-bottom: 38px; }
  .more {
    margin-top: 8px;
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font-weight: 600;
    cursor: pointer;
  }
  .chars-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(310px, 1fr));
    gap: 10px;
  }
  .char-card {
    display: flex;
    align-items: stretch;
    justify-content: space-between;
    gap: 8px;
    background: var(--surface);
    border-radius: var(--r-md);
    box-shadow: var(--shadow-sm);
    overflow: hidden;
  }
  .char-side {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    min-width: 0;
    flex: 1;
  }
  .va-side {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 8px;
    min-width: 0;
    flex: 1;
    background: var(--bg-elev);
    border: 0;
    text-align: right;
    color: inherit;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease);
  }
  .va-side:hover { background: var(--surface-2); }
  .va-side:hover strong { color: var(--neon-violet); }
  .char-avatar {
    width: 46px;
    height: 60px;
    border-radius: 6px;
    overflow: hidden;
    background: var(--surface-2);
    flex-shrink: 0;
  }
  .char-avatar img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .char-text, .va-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .char-text strong, .va-text strong {
    font-size: 13px;
    font-weight: 700;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .char-role {
    font-size: 11px;
    color: var(--text-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .staff-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 10px;
  }
  .staff-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    background: var(--surface);
    border: none;
    border-radius: var(--r-md);
    box-shadow: var(--shadow-sm);
    text-align: left;
    color: inherit;
    cursor: pointer;
    transition: transform var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
  }
  .staff-card:hover {
    background: var(--surface-2);
    transform: translateY(-2px);
  }
  .staff-card:hover strong { color: var(--neon-violet); }
  @media (prefers-reduced-motion: reduce) {
    .staff-card:hover { transform: none; }
  }
</style>
