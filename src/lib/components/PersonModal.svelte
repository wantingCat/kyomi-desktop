<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, img, type PersonDetail } from "$lib/api";
  import { displayTitle } from "$lib/format";
  import Icon from "./Icon.svelte";

  let {
    staffId,
    initialName,
    onclose,
  }: {
    staffId: number;
    initialName: string;
    onclose: () => void;
  } = $props();

  type GroupedWork = {
    anilistId: number;
    titleEnglish: string | null;
    titleRomaji: string | null;
    titleNative: string | null;
    coverPath: string | null;
    coverUrl: string | null;
    seasonYear: number | null;
    inLibrary: boolean;
    roles: string[];
    characters: { name: string; image: string | null }[];
  };

  let loading = $state(true);
  let error = $state<string | null>(null);
  let person = $state<PersonDetail | null>(null);
  let onlyLibrary = $state(false);

  onMount(async () => {
    try {
      person = await api.getPersonWorks(staffId);
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  });

  function realImage(url: string | null | undefined): string | null {
    if (!url) return null;
    if (/\/default\.(jpg|jpeg|png|webp)(\?.*)?$/i.test(url)) return null;
    return url;
  }

  function formatRole(role: string): string {
    const clean = role.trim();
    if (!clean) return "";
    if (/^[A-Z_]+$/.test(clean)) {
      return clean
        .split("_")
        .map((w) => w.charAt(0) + w.slice(1).toLowerCase())
        .join(" ");
    }
    return clean;
  }

  const groupedWorks = $derived.by<GroupedWork[]>(() => {
    if (!person) return [];
    const byId = new Map<number, GroupedWork>();
    const order: GroupedWork[] = [];
    for (const w of person.works) {
      let entry = byId.get(w.anilistId);
      if (!entry) {
        entry = {
          anilistId: w.anilistId,
          titleEnglish: w.titleEnglish,
          titleRomaji: w.titleRomaji,
          titleNative: w.titleNative,
          coverPath: w.coverPath,
          coverUrl: w.coverUrl,
          seasonYear: w.seasonYear,
          inLibrary: w.inLibrary,
          roles: [],
          characters: [],
        };
        byId.set(w.anilistId, entry);
        order.push(entry);
      } else if (w.inLibrary) {
        entry.inLibrary = true;
      }
      const roleLabel = formatRole(w.role);
      if (roleLabel && !entry.roles.includes(roleLabel)) {
        entry.roles.push(roleLabel);
      }
      if (w.characterName && !entry.characters.some((c) => c.name === w.characterName)) {
        entry.characters.push({
          name: w.characterName,
          image: realImage(w.characterImage),
        });
      }
    }
    return order;
  });

  const libraryCount = $derived(groupedWorks.filter((w) => w.inLibrary).length);
  const visibleWorks = $derived(
    onlyLibrary ? groupedWorks.filter((w) => w.inLibrary) : groupedWorks,
  );

  function openShow(anilistId: number) {
    onclose();
    goto(`/anime/${anilistId}`);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="person-modal-title">
  <header>
    <div class="person-head">
      {#if realImage(person?.imageUrl)}
        <img class="avatar" src={person!.imageUrl!} alt={person!.nameFull} />
      {:else}
        <div class="avatar avatar-fallback" aria-hidden="true">
          <Icon name="user" size={24} />
        </div>
      {/if}
      <div>
        <h2 id="person-modal-title">{person?.nameFull || initialName}</h2>
        {#if person?.nameNative}
          <p class="native" lang="ja">{person.nameNative}</p>
        {/if}
        {#if person?.occupations.length}
          <div class="occ-pills">
            {#each person.occupations as occ (occ)}
              <span class="badge">{occ}</span>
            {/each}
          </div>
        {/if}
      </div>
    </div>
    <button class="btn btn-ghost btn-icon" onclick={onclose} aria-label="Close">
      <Icon name="x" />
    </button>
  </header>

  <div class="body">
    {#if loading}
      <div class="state-box">
        <div class="spinner"></div>
        <p>Loading credits for <strong>{initialName}</strong>…</p>
      </div>
    {:else if error}
      <div class="state-box">
        <p class="muted">{error}</p>
      </div>
    {:else if person}
      <div class="filter-bar">
        <span class="count-label">
          <strong>{visibleWorks.length}</strong> anime credit{visibleWorks.length === 1 ? "" : "s"}
          {#if libraryCount > 0}
            · <span class="lib-count">{libraryCount} in your library</span>
          {/if}
        </span>
        {#if libraryCount > 0 && groupedWorks.length > libraryCount}
          <label class="toggle-chip">
            <input type="checkbox" bind:checked={onlyLibrary} />
            <span>In Library Only ({libraryCount})</span>
          </label>
        {/if}
      </div>

      <div class="works-grid">
        {#each visibleWorks as w (w.anilistId)}
          {@const poster = img(w.coverPath, w.coverUrl)}
          {@const metaText = [w.seasonYear ? String(w.seasonYear) : null, ...w.roles.slice(0, 2)].filter(Boolean).join(" · ")}
          <button
            type="button"
            class="work-card"
            class:in-lib={w.inLibrary}
            onclick={() => openShow(w.anilistId)}
          >
            <div class="work-poster">
              {#if poster}<img src={poster} alt="" loading="lazy" />{/if}
            </div>
            <div class="work-info">
              <div class="work-title-row">
                <strong class="work-title">{displayTitle(w)}</strong>
                {#if w.inLibrary}
                  <span class="lib-pill">In Library</span>
                {/if}
              </div>
              {#if metaText}
                <span class="work-meta">{metaText}</span>
              {/if}
              {#if w.characters.length > 0}
                <div class="char-list">
                  {#each w.characters.slice(0, 2) as ch (ch.name)}
                    <div class="char-chip">
                      {#if ch.image}
                        <img src={ch.image} alt="" loading="lazy" />
                      {:else}
                        <span class="char-avatar-fallback" aria-hidden="true">
                          <Icon name="user" size={11} />
                        </span>
                      {/if}
                      <span class="char-name">as <strong>{ch.name}</strong></span>
                    </div>
                  {/each}
                  {#if w.characters.length > 2}
                    <span class="char-more">+{w.characters.length - 2} more</span>
                  {/if}
                </div>
              {/if}
            </div>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <footer>
    <button class="btn btn-ghost btn-sm" onclick={() => openUrl(`https://anilist.co/staff/${staffId}`)}>
      <Icon name="external" size={14} /> View on AniList
    </button>
    <div class="spacer"></div>
    <button class="btn" onclick={onclose}>Close</button>
  </footer>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 950;
    background: rgba(5, 6, 12, 0.72);
    backdrop-filter: blur(6px);
  }
  .dialog {
    position: fixed;
    z-index: 951;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: min(780px, calc(100vw - 40px));
    max-height: calc(100vh - 64px);
    display: flex;
    flex-direction: column;
    background: var(--glass-tn-strong);
    backdrop-filter: var(--blur-tn);
    border: 1px solid var(--glass-hairline);
    border-radius: var(--r-xl);
    box-shadow: var(--sticker-lg), var(--neon-glow);
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    padding: 20px 24px 16px;
    border-bottom: 1px solid var(--line);
  }
  .person-head { display: flex; align-items: center; gap: 14px; }
  .avatar { width: 60px; height: 60px; border-radius: 50%; object-fit: cover; flex: none; }
  .avatar-fallback {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--surface-2);
    color: var(--text-2);
    border: 1px solid var(--border-strong);
  }
  .native { font-size: 13px; color: var(--text-2); margin-top: 2px; }
  .occ-pills { display: flex; gap: 6px; margin-top: 6px; flex-wrap: wrap; }
  .body { padding: 18px 24px; overflow-y: auto; display: flex; flex-direction: column; gap: 14px; }
  .filter-bar { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-size: 13px; }
  .lib-count { color: var(--coral); font-weight: 800; }
  .toggle-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 700;
    padding: 4px 10px;
    border-radius: var(--r-pill);
    background: var(--surface-2);
    cursor: pointer;
  }
  .works-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(310px, 1fr)); gap: 10px; }
  .work-card {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    text-align: left;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    color: var(--text);
    cursor: pointer;
    transition: border-color var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
  }
  .work-card:hover { background: var(--surface-2); border-color: rgba(167, 139, 250, 0.55); }
  .work-card.in-lib {
    border-color: rgba(167, 139, 250, 0.45);
    background: color-mix(in srgb, var(--neon-violet) 5%, var(--surface));
  }
  .work-poster { position: relative; width: 48px; height: 68px; border-radius: var(--r-sm); overflow: hidden; background: var(--surface-2); flex-shrink: 0; }
  .work-poster img { width: 100%; height: 100%; object-fit: cover; }
  .work-info { min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 4px; }
  .work-title-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }
  .work-title {
    font-size: 13px;
    line-height: 1.28;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .lib-pill {
    flex: none;
    padding: 2px 7px;
    border-radius: var(--r-pill);
    background: rgba(167, 139, 250, 0.2);
    border: 1px solid rgba(167, 139, 250, 0.45);
    color: var(--coral-hi);
    font-size: 9.5px;
    font-weight: 800;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .work-meta { font-size: 11.5px; color: var(--text-2); }
  .char-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: 2px;
  }
  .char-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 11.5px;
    color: var(--text-2);
  }
  .char-chip img { width: 20px; height: 20px; border-radius: 50%; object-fit: cover; flex: none; }
  .char-avatar-fallback {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--surface-3);
    color: var(--text-2);
  }
  .char-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .char-more { font-size: 11px; color: var(--text-3); padding-left: 26px; }
  .state-box { padding: 28px 16px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 10px; }
  footer { display: flex; align-items: center; gap: 10px; padding: 14px 24px; border-top: 1px solid var(--line); }
  .spacer { flex: 1; }
</style>
