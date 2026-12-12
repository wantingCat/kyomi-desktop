<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";

  onMount(() => {
    void goto("/stats", { replaceState: true });
  });
</script>

<svelte:head>
  <title>Stats · Kyomi</title>
</svelte:head>
