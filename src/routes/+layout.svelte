<script lang="ts">
  import "@fontsource-variable/inter";
  import "@fontsource-variable/noto-sans-jp";
  import "@fontsource-variable/space-grotesk";
  import "$lib/styles/global.css";
  import { onMount } from "svelte";
  import { afterNavigate, goto } from "$app/navigation";
  import { page } from "$app/state";
  import { events } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import { detailsModal } from "$lib/detailsModal.svelte";
  import TopBar from "$lib/components/TopBar.svelte";
  import UpdateBanner from "$lib/components/UpdateBanner.svelte";
  import Toasts from "$lib/components/Toasts.svelte";
  import DetailsModal from "$lib/components/DetailsModal.svelte";
  import DownloadModal from "$lib/components/DownloadModal.svelte";
  import MobileTransferModal from "$lib/components/MobileTransferModal.svelte";
  import AnkiSessionRecapModal from "$lib/components/AnkiSessionRecapModal.svelte";
  import OnboardingWizard from "$lib/components/OnboardingWizard.svelte";
  import ChangelogModal from "$lib/components/ChangelogModal.svelte";
  import { changelogModal } from "$lib/changelogModal.svelte";

  let { children } = $props();
  let main: HTMLElement | undefined = $state();
  const isQuickDict = $derived(page.url.pathname === "/quick-dict");

  onMount(() => {
    if (page.url.pathname === "/quick-dict") return;
    let unsubOpenSettings: (() => void) | undefined;
    void (async () => {
      await app.init();
      await changelogModal.checkOnLaunch();
      unsubOpenSettings = await events.onOpenSettings((tab) => {
        const cleanTab = tab && /^[a-z]+$/i.test(tab) ? tab : "player";
        void goto(`/settings?tab=${cleanTab}`);
      });
    })();
    return () => {
      unsubOpenSettings?.();
    };
  });

  afterNavigate(({ type, from, to }) => {
    if (to?.url.pathname === "/quick-dict") return;
    const samePath = !!from?.url && !!to?.url && from.url.pathname === to.url.pathname;
    if (type !== "popstate" && !samePath) {
      main?.scrollTo({ top: 0, behavior: "instant" });
    }
  });

  $effect(() => {
    if (!isQuickDict) {
      detailsModal.syncFromUrl(page.url);
    }
  });
</script>

{#if isQuickDict}
  {@render children()}
{:else}
<div class="shell">
  {#if app.loaded && ((app.libraries.length > 0 && app.onboardingDone) || page.url.pathname !== "/")}
    <TopBar />
  {/if}
  <main bind:this={main} id="main-scroll">
    <UpdateBanner />
    {@render children()}
  </main>
  <DetailsModal />
  <ChangelogModal />
</div>

{#if app.onboardingModalOpen}
  <OnboardingWizard modal onfinish={() => (app.onboardingModalOpen = false)} />
{/if}

{#if app.downloadTarget}
  <DownloadModal
    anilistId={app.downloadTarget.anilistId}
    title={app.downloadTarget.title}
    episodeNumber={app.downloadTarget.episodeNumber}
    epKey={app.downloadTarget.epKey}
    detail={app.downloadTarget.detail}
    onclose={() => app.closeDownloadModal()}
  />
{/if}

{#if app.mobileTarget}
  <MobileTransferModal
    detail={app.mobileTarget.detail}
    title={app.mobileTarget.title}
    onclose={() => app.closeMobileModal()}
  />
{/if}

{#if app.ankiRecapTarget}
  <AnkiSessionRecapModal
    target={app.ankiRecapTarget}
    onclose={() => app.closeAnkiRecap()}
  />
{/if}

<Toasts />
{/if}

<style>
  .shell {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100vh;
    width: 100vw;
    overflow: hidden;
    background: transparent;
  }

  main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    position: relative;
    scroll-behavior: smooth;
  }
</style>
