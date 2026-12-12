<!--
  KyomiLogo — Hand-crafted Primary Logo with the 14-state Figma "Dublicate" animation.
  Act 1 (States 1–7): 「 and 」 unfold diagonally outward from a closed hollow square
                      while the gradient play triangle blooms from the center.
  Act 2 (States 8–12): Brackets frame wide open while the play triangle spins 360° CW
                       (▶ → ▼ → ◀ → ▲ → ▶).
  Act 3 (States 13–14): Smoothly folds back to closed square (loading loop) or settles
                        into the exact resting Primary Logo (interactive intro/hover).
-->
<script module lang="ts">
  let uidCounter = 0;
</script>

<script lang="ts">
  import { onDestroy, onMount } from "svelte";

  let {
    size = 48,
    mode = "interactive",
    label,
    class: className = "",
  }: {
    size?: number;
    mode?: "interactive" | "loading" | "static";
    label?: string;
    class?: string;
  } = $props();

  const uid = `kyomi-logo-${++uidCounter}`;
  const useSoftFilter = $derived(size >= 28);

  let phase = $state<"idle" | "intro" | "replay">("idle");
  let phaseTimer: ReturnType<typeof setTimeout> | null = null;

  function clearTimer() {
    if (phaseTimer) {
      clearTimeout(phaseTimer);
      phaseTimer = null;
    }
  }

  function reducedMotion(): boolean {
    if (typeof window === "undefined") return true;
    return window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches ?? false;
  }

  onMount(() => {
    if (mode !== "interactive" || reducedMotion()) return;
    phase = "intro";
    phaseTimer = setTimeout(() => {
      phase = "idle";
      phaseTimer = null;
    }, 1450);
  });

  onDestroy(clearTimer);

  function triggerReplay() {
    if (mode !== "interactive" || phase !== "idle" || reducedMotion()) return;
    clearTimer();
    phase = "replay";
    phaseTimer = setTimeout(() => {
      phase = "idle";
      phaseTimer = null;
    }, 1680);
  }
</script>

<span
  class="kyomi-logo-wrap {className}"
  class:is-interactive={mode === "interactive"}
  class:is-loading={mode === "loading"}
  class:phase-intro={mode === "interactive" && phase === "intro"}
  class:phase-replay={mode === "interactive" && phase === "replay"}
  style:width={`${size}px`}
  style:height={`${size}px`}
  role={label ? "img" : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : "true"}
  onmouseenter={triggerReplay}
>
  <svg
    class="kyomi-logo-svg"
    width={size}
    height={size}
    viewBox="0 0 216 216"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
  >
    <rect width="216" height="216" rx="50" fill="#293050" />
    <g clip-path={`url(#${uid}-clip)`}>
      <rect
        x="4.39024"
        y="4.39026"
        width="207.22"
        height="207.22"
        rx="46"
        fill={`url(#${uid}-bg)`}
      />

      <g class="play-tri">
        <path
          d="M152.633 106.262C154.042 107.006 154.057 109.019 152.66 109.785L86.7113 145.905C85.3843 146.631 83.762 145.678 83.7506 144.165L83.216 72.9192C83.2047 71.4062 84.8125 70.429 86.1503 71.1358L152.633 106.262Z"
          fill={`url(#${uid}-play)`}
        />
      </g>

      <g class="bracket-open">
        <g filter={useSoftFilter ? `url(#${uid}-f0)` : undefined}>
          <path
            d="M94.3198 36.444L46.5942 37.0708L47.221 84.7964"
            stroke="white"
            stroke-width="15"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </g>
      </g>

      <g class="bracket-close">
        <g filter={useSoftFilter ? `url(#${uid}-f1)` : undefined}>
          <path
            d="M125.716 180.113L173.398 177.97L171.255 130.288"
            stroke="#FB7185"
            stroke-width="15"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </g>
      </g>
    </g>

    <defs>
      <filter
        id={`${uid}-f0`}
        x="-36"
        y="-42"
        width="190"
        height="190"
        filterUnits="userSpaceOnUse"
        color-interpolation-filters="sRGB"
      >
        <feFlood flood-opacity="0" result="BackgroundImageFix" />
        <feBlend mode="normal" in="SourceGraphic" in2="BackgroundImageFix" result="shape" />
        <feGaussianBlur stdDeviation="0.55" result="effect1_foregroundBlur" />
      </filter>
      <filter
        id={`${uid}-f1`}
        x="70"
        y="74"
        width="190"
        height="190"
        filterUnits="userSpaceOnUse"
        color-interpolation-filters="sRGB"
      >
        <feFlood flood-opacity="0" result="BackgroundImageFix" />
        <feBlend mode="normal" in="SourceGraphic" in2="BackgroundImageFix" result="shape" />
        <feGaussianBlur stdDeviation="0.55" result="effect1_foregroundBlur" />
      </filter>
      <radialGradient
        id={`${uid}-bg`}
        cx="0"
        cy="0"
        r="1"
        gradientUnits="userSpaceOnUse"
        gradientTransform="translate(104.488 108) rotate(156.28) scale(94.9481)"
      >
        <stop stop-color="white" stop-opacity="0.06" />
        <stop stop-color="#242631" stop-opacity="0.48" />
        <stop offset="0.77914" stop-color="#10121E" />
        <stop offset="0.865385" stop-color="#10121E" />
      </radialGradient>
      <linearGradient
        id={`${uid}-play`}
        x1="100.798"
        y1="54.4485"
        x2="151.724"
        y2="119.917"
        gradientUnits="userSpaceOnUse"
      >
        <stop stop-color="#AB9CFF" />
        <stop offset="1" stop-color="#67A6E4" />
      </linearGradient>
      <clipPath id={`${uid}-clip`}>
        <rect x="4.39024" y="4.39026" width="207.22" height="207.22" rx="46" fill="white" />
      </clipPath>
    </defs>
  </svg>
</span>

<style>
  .kyomi-logo-wrap {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    line-height: 0;
  }

  .kyomi-logo-svg {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  .bracket-open,
  .bracket-close,
  .play-tri {
    transform-box: view-box;
    will-change: transform, opacity;
  }

  .bracket-open {
    transform-origin: 46.6px 37.1px;
  }

  .bracket-close {
    transform-origin: 173.4px 178px;
  }

  /* Exact geometric centroid of the equilateral play triangle so 360° spin has zero wobble */
  .play-tri {
    transform-origin: 106.53px 108.35px;
  }

  /* ── Intro: closed square -> unfold wide -> 360° CW play spin -> settle into Primary Logo ── */
  .phase-intro .bracket-open {
    animation: kyomi-open-intro 1380ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  .phase-intro .bracket-close {
    animation: kyomi-close-intro 1380ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  .phase-intro .play-tri {
    animation: kyomi-play-intro 1380ms linear both;
  }

  /* ── Hover replay: resting -> fold closed -> unfold wide -> 360° CW spin -> settle ── */
  .phase-replay .bracket-open {
    animation: kyomi-open-replay 1600ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  .phase-replay .bracket-close {
    animation: kyomi-close-replay 1600ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  .phase-replay .play-tri {
    animation: kyomi-play-replay 1600ms linear both;
  }

  /* ── Loading loop: 14-state Figma "Dublicate" cycle (unfold -> 360° CW spin -> fold) ── */
  .is-loading .bracket-open {
    animation: kyomi-open-loop 2.15s cubic-bezier(0.32, 0.04, 0.22, 1) infinite;
  }
  .is-loading .bracket-close {
    animation: kyomi-close-loop 2.15s cubic-bezier(0.32, 0.04, 0.22, 1) infinite;
  }
  .is-loading .play-tri {
    animation: kyomi-play-loop 2.15s linear infinite;
  }

  /* White bracket 「 keyframes */
  @keyframes kyomi-open-intro {
    0% { transform: translate(35.16px, 45px); }
    16% { transform: translate(11.2px, 21px); }
    32%, 74% { transform: translate(-21.5px, -13px); }
    100% { transform: translate(0px, 0px); }
  }

  @keyframes kyomi-open-replay {
    0% { transform: translate(0px, 0px); }
    15%, 21% { transform: translate(35.16px, 45px); }
    33% { transform: translate(11.2px, 21px); }
    44%, 78% { transform: translate(-21.5px, -13px); }
    100% { transform: translate(0px, 0px); }
  }

  @keyframes kyomi-open-loop {
    0%, 7%, 94%, 100% { transform: translate(35.16px, 45px); }
    17% { transform: translate(11.2px, 21px); }
    33%, 69% { transform: translate(-21.5px, -13px); }
    81% { transform: translate(-8.8px, 1px); }
  }

  /* Coral bracket 」 keyframes */
  @keyframes kyomi-close-intro {
    0% { transform: translate(-41.57px, -47.23px) rotate(2.35deg); }
    16% { transform: translate(-14.3px, -19px) rotate(2.35deg); }
    32%, 74% { transform: translate(18.1px, 13.5px) rotate(2.35deg); }
    100% { transform: translate(0px, 0px) rotate(0deg); }
  }

  @keyframes kyomi-close-replay {
    0% { transform: translate(0px, 0px) rotate(0deg); }
    15%, 21% { transform: translate(-41.57px, -47.23px) rotate(2.35deg); }
    33% { transform: translate(-14.3px, -19px) rotate(2.35deg); }
    44%, 78% { transform: translate(18.1px, 13.5px) rotate(2.35deg); }
    100% { transform: translate(0px, 0px) rotate(0deg); }
  }

  @keyframes kyomi-close-loop {
    0%, 7%, 94%, 100% { transform: translate(-41.57px, -47.23px) rotate(2.35deg); }
    17% { transform: translate(-14.3px, -19px) rotate(2.35deg); }
    33%, 69% { transform: translate(18.1px, 13.5px) rotate(2.35deg); }
    81% { transform: translate(5.7px, 1px) rotate(2.35deg); }
  }

  /* Gradient play triangle ▶ keyframes (bloom -> 360° CW spin -> settle/fold) */
  @keyframes kyomi-play-intro {
    0% {
      transform: scale(0.06) rotate(0deg);
      opacity: 0;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    12% {
      transform: scale(0.56) rotate(0deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    32% {
      transform: scale(1.26) rotate(0deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.45, 0.05, 0.25, 1);
    }
    74% {
      transform: scale(1.26) rotate(360deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    100% {
      transform: scale(1) rotate(360deg);
      opacity: 1;
    }
  }

  @keyframes kyomi-play-replay {
    0% {
      transform: scale(1) rotate(0deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.4, 0, 0.2, 1);
    }
    14%, 21% {
      transform: scale(0.06) rotate(0deg);
      opacity: 0;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    31% {
      transform: scale(0.56) rotate(0deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    44% {
      transform: scale(1.26) rotate(0deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.45, 0.05, 0.25, 1);
    }
    78% {
      transform: scale(1.26) rotate(360deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    100% {
      transform: scale(1) rotate(360deg);
      opacity: 1;
    }
  }

  @keyframes kyomi-play-loop {
    0%, 7% {
      transform: scale(0.06) rotate(0deg);
      opacity: 0;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    16% {
      transform: scale(0.56) rotate(0deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
    }
    33% {
      transform: scale(1.26) rotate(0deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.45, 0.05, 0.25, 1);
    }
    69% {
      transform: scale(1.26) rotate(360deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.4, 0, 0.2, 1);
    }
    82% {
      transform: scale(0.84) rotate(360deg);
      opacity: 1;
      animation-timing-function: cubic-bezier(0.4, 0, 1, 1);
    }
    92%, 100% {
      transform: scale(0.06) rotate(360deg);
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .phase-intro .bracket-open,
    .phase-intro .bracket-close,
    .phase-intro .play-tri,
    .phase-replay .bracket-open,
    .phase-replay .bracket-close,
    .phase-replay .play-tri,
    .is-loading .bracket-open,
    .is-loading .bracket-close,
    .is-loading .play-tri {
      animation: none;
    }

    .is-loading .kyomi-logo-svg {
      animation: kyomi-reduced-pulse 1.6s ease-in-out infinite;
    }

    @keyframes kyomi-reduced-pulse {
      0%, 100% { opacity: 1; }
      50% { opacity: 0.6; }
    }
  }
</style>
