<script lang="ts">
  import { api, type DeleteScope, type ExtraFile, type MediaDetail } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { formatBytes } from "$lib/format";

  let { d, storageModal = $bindable() }: {
    d: MediaDetail;
    storageModal: { scope?: DeleteScope | null; label?: string | null } | null;
  } = $props();

  async function playExtra(ex: ExtraFile) {
    if (!d) return;
    if (app.isLaunching(d.anilistId, `extra:${ex.id}`)) return;
    await app.play(d.anilistId, `extra:${ex.id}`, ex.path);
  }

  function extraBadge(kind: ExtraFile["kind"]) {
    switch (kind) {
      case "opening": return "OP";
      case "ending": return "ED";
      case "trailer": return "Trailer";
      case "pv": return "PV";
      case "bonus": return "Bonus";
      default: return "Extra";
    }
  }
</script>

{#if d.extras && d.extras.length > 0}
  <section class="block">
    <h2 class="section-title">
      Extras &amp; Bonus <span class="count">{d.extras.length}</span>
    </h2>
    <p class="hint faint">Openings, endings, trailers, and promotional material.</p>
    <div class="extras-grid">
      {#each d.extras as ex (ex.id)}
        {@const isLaunchingEx = app.isLaunching(d.anilistId, `extra:${ex.id}`)}
        {@const isPlayingEx = app.isPlaying(d.anilistId, `extra:${ex.id}`)}
        <div class="extra-card" id={`extra-${ex.id}`}>
          <div class="extra-thumb">
            <span class="extra-kind-badge" class:badge-accent={ex.kind === "opening" || ex.kind === "ending"} class:badge-ok={ex.kind === "trailer" || ex.kind === "pv"}>
              {extraBadge(ex.kind)}
            </span>
            <button class="extra-play-btn" onclick={() => playExtra(ex)} disabled={isLaunchingEx} title={`Play ${ex.title}`}>
              {#if isLaunchingEx}
                <span class="spinner spinner-xs"></span>
              {:else if isPlayingEx}
                <span class="eq-bars"><span class="eq-bar"></span><span class="eq-bar"></span><span class="eq-bar"></span></span>
              {:else}
                <Icon name="play" size={16} fill />
              {/if}
            </button>
          </div>
          <div class="extra-body">
            <div class="extra-title-row">
              <h4 class="extra-title" title={ex.title}>{ex.title}</h4>
            </div>
            <p class="extra-filename faint" title={ex.fileName}>{ex.fileName}</p>
            <div class="extra-meta">
              <span class="file-chip" title={ex.path}>
                <Icon name="file" size={11} /> {formatBytes(ex.size)}
              </span>
              <button class="btn btn-ghost btn-sm extra-reveal" onclick={() => api.revealFile(ex.path)} title="Show in folder">
                <Icon name="folder" size={12} /> Show
              </button>
              <button
                class="btn btn-ghost btn-sm btn-icon extra-reveal ep-del-btn"
                onclick={() =>
                  (storageModal = {
                    scope: { kind: "files", fileIds: [ex.id] },
                    label: ex.title,
                  })}
                title="Delete extra file from disk"
                aria-label="Delete extra file from disk"
              >
                <Icon name="trash" size={12} />
              </button>
            </div>
          </div>
        </div>
      {/each}
    </div>
  </section>
{/if}

{#if d.otherFiles.length > 0}
  <section class="block">
    <h2 class="section-title">Other files <span class="count">{d.otherFiles.length}</span></h2>
    <p class="hint faint">These files were found but couldn't be matched to a specific episode.</p>
    <ul class="other-files">
      {#each d.otherFiles as f (f.id)}
        <li>
          <Icon name="file" size={14} />
          <span title={f.path}>{f.fileName}</span>
          <button class="btn btn-ghost btn-sm" onclick={() => api.openFile(f.path)}>Open</button>
          <button class="btn btn-ghost btn-sm" onclick={() => api.revealFile(f.path)}>Show in folder</button>
          <button
            class="btn btn-ghost btn-sm btn-icon ep-del-btn"
            onclick={() =>
              (storageModal = {
                scope: { kind: "files", fileIds: [f.id] },
                label: f.fileName,
              })}
            title="Delete file from disk"
            aria-label="Delete file from disk"
          >
            <Icon name="trash" size={13} />
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .block { margin-bottom: 38px; }
  .hint {
    margin: -6px 0 14px;
    font-size: 13px;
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
  .other-files {
    list-style: none;
    padding: 0;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .other-files li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text-3);
  }
  .other-files li span {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-2);
    font-size: 13px;
  }

  .extras-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 12px;
    margin-top: 12px;
  }
  .extra-card {
    display: flex;
    gap: 12px;
    padding: 12px;
    border-radius: var(--r-md);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
    transition: transform var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease);
  }
  .extra-card:hover {
    transform: translateY(-2px);
    box-shadow: var(--sticker);
  }
  .extra-thumb {
    position: relative;
    width: 64px;
    height: 64px;
    flex-shrink: 0;
    border-radius: var(--r-sm);
    background: var(--surface-2);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }
  .extra-kind-badge {
    position: absolute;
    top: 4px;
    left: 4px;
    padding: 1px 5px;
    font-size: 10px;
    font-family: var(--font-display);
    font-weight: 700;
    border-radius: var(--r-pill);
    background: var(--surface-3);
    color: var(--text);
  }
  .extra-kind-badge.badge-accent { background: var(--neon-violet); color: #fff; }
  .extra-kind-badge.badge-ok { background: var(--mint); color: var(--on-primary); }
  .extra-play-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: none;
    background: var(--primary);
    color: var(--on-primary);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    box-shadow: var(--shadow-sm);
    transition: transform var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease);
    margin-top: 12px;
  }
  .extra-play-btn:hover {
    transform: scale(1.1);
    box-shadow: var(--neon-glow);
  }
  .extra-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
  }
  .extra-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .extra-title {
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: 600;
    margin: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text);
  }
  .extra-filename {
    font-size: 11.5px;
    margin: 2px 0 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-3);
  }
  .extra-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
  }
  .extra-reveal {
    padding: 2px 6px;
    font-size: 11px;
    height: 22px;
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
  @media (prefers-reduced-motion: reduce) {
    .extra-card:hover { transform: none; }
  }
</style>
