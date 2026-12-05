<script lang="ts">
  import { app } from "$lib/app.svelte";

  interface Props {
    text: string | null | undefined;
    label?: string;
    block?: boolean;
    essential?: boolean;
    class?: string;
    title?: string;
  }

  let { text, label, block = false, essential = false, class: cls = "", title }: Props = $props();

  const on = $derived(app.japaneseAccents);
</script>

{#if text}
  {#if on}
    {#if label}
      <svelte:element
        this={block ? "div" : "span"}
        class="ja {cls}"
        lang="ja"
        title={title ?? label}
      ><span aria-hidden="true">{text}</span><span class="sr-only">{label}</span></svelte:element>
    {:else}
      <svelte:element
        this={block ? "div" : "span"}
        class="ja ja-deco {cls}"
        lang="ja"
        aria-hidden="true"
        {title}
      >{text}</svelte:element>
    {/if}
  {:else if essential && label}
    <svelte:element this={block ? "div" : "span"} class={cls}>{label}</svelte:element>
  {/if}
{/if}

<style>
  .ja {
    font-family: var(--font-jp);
  }
</style>
