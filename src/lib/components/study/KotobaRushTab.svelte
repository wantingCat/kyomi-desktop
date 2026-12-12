<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import {
    api,
    type ImmersionOverview,
    type ImmersionWordItem,
    type StudyGameMode,
    type StudyPersonalBest,
    type StudyScoreRow,
    type SubmitStudyScoreResult,
  } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Ja from "$lib/components/Ja.svelte";
  import { speakJapanese } from "$lib/ja";
  import {
    ALL_ROW_IDS,
    BASIC_ROW_IDS,
    COMBO_ROW_IDS,
    DAKUTEN_ROW_IDS,
    KANA_ROWS,
    buildKanaPool,
    computeKanaPresetKey,
    describePresetKey,
    type KanaItem,
    type KanaScript,
  } from "$lib/kana";
  import { hasJapanese, romajiToHiragana } from "$lib/romaji";
  import { katakanaToHiragana } from "$lib/srs";

  interface Props {
    overview: ImmersionOverview | null;
    ankiEnabled?: boolean;
    miningWordId?: number | null;
    onMineWord?: (word: ImmersionWordItem) => void;
  }

  let { overview, ankiEnabled = false, miningWordId = null, onMineWord }: Props = $props();

  type RushSource = "hiragana" | "katakana" | "mixed" | "vocab";
  type KanaPresetId = "basic" | "basic+dakuten" | "all" | "dakuten" | "combo";
  type Phase = "setup" | "playing" | "gameover";

  interface RushEntry {
    key: string;
    display: string;
    reading: string; // hiragana for vocab, displayRomaji for kana
    romajiList: string[]; // kana accepted romaji variants
    meaning: string;
    isVocab: boolean;
    isLeech: boolean;
    script: "hiragana" | "katakana" | "vocab";
    wordItem?: ImmersionWordItem;
  }

  interface FallingTile {
    uid: number;
    entry: RushEntry;
    x: number;
    y: number;
    vy: number;
    width: number;
    spawnedAt: number;
  }

  interface LaserBeam {
    x1: number;
    y1: number;
    x2: number;
    y2: number;
    color: string;
    life: number;
    maxLife: number;
  }

  interface Particle {
    x: number;
    y: number;
    vx: number;
    vy: number;
    color: string;
    size: number;
    life: number;
    maxLife: number;
  }

  interface FloatingLabel {
    x: number;
    y: number;
    text: string;
    sub: string;
    color: string;
    life: number;
    maxLife: number;
  }

  interface Building {
    xPct: number;
    wPct: number;
    hPct: number;
    tint: string;
    antenna: boolean;
    windows: { rx: number; ry: number; lit: boolean; color: string }[];
  }

  const MAX_SHIELDS = 5;
  const CLEARS_PER_WAVE = 12;

  // Map hiragana character -> possible leading romaji strings for smooth mid-syllable targeting in Vocab mode
  const KANA_TO_ROMAJI_PREFIXES: Map<string, string[]> = (() => {
    const m = new Map<string, string[]>();
    for (const row of KANA_ROWS) {
      for (const g of row.hiragana) {
        m.set(g.kana, g.romaji);
      }
    }
    m.set("っ", ["t", "k", "s", "p", "c", "g", "z", "d", "b", "m", "r", "h", "f", "l", "x"]);
    m.set("ー", ["-"]);
    return m;
  })();

  let phase = $state<Phase>("setup");
  let source = $state<RushSource>("hiragana");
  let kanaPreset = $state<KanaPresetId>("basic");
  let pronounceOnHit = $state(false);
  let paused = $state(false);
  let isDrill = $state(false);

  // Leaderboard & bests
  let personalBests = $state<StudyPersonalBest[]>([]);
  let leaderboard = $state<StudyScoreRow[]>([]);
  let loadingBoard = $state(false);

  // Active game reactive HUD
  let score = $state(0);
  let wave = $state(1);
  let shields = $state(MAX_SHIELDS);
  let cleared = $state(0);
  let combo = $state(0);
  let bestCombo = $state(0);
  let missedInputs = $state(0);
  let typed = $state("");
  let waveBanner = $state<string | null>(null);
  let missToast = $state<{ display: string; reading: string; meaning: string } | null>(null);
  let missedList = $state<{ entry: RushEntry; count: number }[]>([]);

  // Game over summary
  let finalDurationMs = $state(0);
  let finalAccuracy = $state(100);
  let submitResult = $state<SubmitStudyScoreResult | null>(null);
  let submitting = $state(false);

  // Canvas & engine refs (non-reactive hot-loop state)
  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);

  let rafId: number | null = null;
  let lastFrameTs = 0;
  let runStartMs = 0;
  let nextSpawnIn = 0;
  let nextTileUid = 1;
  let activePool: RushEntry[] = [];
  let tiles: FallingTile[] = [];
  let lasers: LaserBeam[] = [];
  let particles: Particle[] = [];
  let floats: FloatingLabel[] = [];
  let stars: { x: number; y: number; r: number; a: number; phase: number }[] = [];
  let skyline: Building[] = [];
  let damageFlash = 0;
  let reducedMotion = false;
  let waveBannerTimer: ReturnType<typeof setTimeout> | null = null;
  let missToastTimer: ReturnType<typeof setTimeout> | null = null;

  const eligibleVocabEntries = $derived.by<RushEntry[]>(() => {
    const words = overview?.words ?? [];
    const out: RushEntry[] = [];
    for (const w of words) {
      if (w.status === "ignored") continue;
      const baseReading = (w.reading || w.expression || "").trim();
      const norm = katakanaToHiragana(baseReading).replace(/\s+/g, "");
      if (!norm || norm.length > 8) continue;
      // Ensure reading contains kana so the user can type it cleanly
      if (!/[\u3041-\u3096ー]/.test(norm)) continue;
      const firstMeaning = (w.glossaries[0] ?? "")
        .split(/[;\n]/)[0]
        .trim()
        .slice(0, 48);
      out.push({
        key: `v:${w.id}`,
        display: w.expression || w.reading,
        reading: norm,
        romajiList: [],
        meaning: firstMeaning,
        isVocab: true,
        isLeech: w.lookupCount >= 3,
        script: "vocab",
        wordItem: w,
      });
    }
    return out;
  });

  function rowIdsForPreset(p: KanaPresetId): string[] {
    if (p === "basic") return BASIC_ROW_IDS;
    if (p === "basic+dakuten") return [...BASIC_ROW_IDS, ...DAKUTEN_ROW_IDS];
    if (p === "all") return ALL_ROW_IDS;
    if (p === "dakuten") return DAKUTEN_ROW_IDS;
    return COMBO_ROW_IDS;
  }

  const activeGameMode = $derived<StudyGameMode>(
    source === "vocab" ? "rush_vocab" : "rush_kana"
  );

  const activePresetKey = $derived.by(() => {
    if (source === "vocab") return "vocab:all";
    return computeKanaPresetKey(source as KanaScript, rowIdsForPreset(kanaPreset));
  });

  const setupPool = $derived.by<RushEntry[]>(() => {
    if (source === "vocab") return eligibleVocabEntries;
    const kanaItems: KanaItem[] = buildKanaPool(
      source as KanaScript,
      rowIdsForPreset(kanaPreset)
    );
    return kanaItems.map((k) => ({
      key: k.id,
      display: k.kana,
      reading: k.displayRomaji,
      romajiList: k.romaji,
      meaning: "",
      isVocab: false,
      isLeech: false,
      script: k.script,
    }));
  });

  const currentPersonalBest = $derived(
    personalBests.find(
      (pb) => pb.gameMode === activeGameMode && pb.presetKey === activePresetKey
    ) ?? null
  );

  const comboMultiplier = $derived(
    combo >= 25 ? 4 : combo >= 12 ? 3 : combo >= 5 ? 2 : 1
  );

  onMount(() => {
    if (typeof window !== "undefined") {
      reducedMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    }
    initBackdrop();
    void refreshBests();
  });

  onDestroy(() => {
    stopEngine();
  });

  $effect(() => {
    const mode = activeGameMode;
    const key = activePresetKey;
    if (phase !== "setup") return;
    void loadBoard(mode, key);
  });

  async function refreshBests() {
    try {
      personalBests = await api.getStudyPersonalBests(null);
    } catch {
      /* ignore */
    }
    await loadBoard(activeGameMode, activePresetKey);
  }

  async function loadBoard(mode: StudyGameMode, key: string) {
    loadingBoard = true;
    try {
      leaderboard = await api.getStudyLeaderboard(mode, key, 10);
    } catch {
      leaderboard = [];
    } finally {
      loadingBoard = false;
    }
  }

  function initBackdrop() {
    stars = Array.from({ length: reducedMotion ? 22 : 64 }, () => ({
      x: Math.random(),
      y: Math.random() * 0.72,
      r: 0.7 + Math.random() * 1.4,
      a: 0.25 + Math.random() * 0.55,
      phase: Math.random() * Math.PI * 2,
    }));

    const buildings: Building[] = [];
    let cursor = 0;
    const palette = ["#14192e", "#101426", "#181430", "#11182c"];
    const winColors = ["#a855f7", "#38bdf8", "#f472b6", "#fde047"];
    while (cursor < 1.02) {
      const w = 0.038 + Math.random() * 0.055;
      const h = 0.11 + Math.random() * 0.17;
      const cols = Math.max(2, Math.floor((w * 900) / 14));
      const rows = Math.max(3, Math.floor((h * 500) / 16));
      const windows: Building["windows"] = [];
      for (let r = 0; r < rows; r++) {
        for (let c = 0; c < cols; c++) {
          if (Math.random() < 0.34) {
            windows.push({
              rx: (c + 0.5) / cols,
              ry: (r + 0.5) / rows,
              lit: true,
              color: winColors[Math.floor(Math.random() * winColors.length)],
            });
          }
        }
      }
      buildings.push({
        xPct: cursor,
        wPct: w,
        hPct: h,
        tint: palette[Math.floor(Math.random() * palette.length)],
        antenna: h > 0.21 && Math.random() < 0.5,
        windows,
      });
      cursor += w * 0.86;
    }
    skyline = buildings;
  }

  function stopEngine() {
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (waveBannerTimer) {
      clearTimeout(waveBannerTimer);
      waveBannerTimer = null;
    }
    if (missToastTimer) {
      clearTimeout(missToastTimer);
      missToastTimer = null;
    }
  }

  function evaluateTileMatch(
    rawInput: string,
    entry: RushEntry
  ): { state: "none" | "prefix" | "exact"; matchedChars: number; preview: string } {
    const clean = rawInput.trim().toLowerCase();
    if (!clean) return { state: "none", matchedChars: 0, preview: "" };

    if (!entry.isVocab) {
      if (entry.romajiList.includes(clean)) {
        return { state: "exact", matchedChars: clean.length, preview: clean };
      }
      if (entry.romajiList.some((r) => r.startsWith(clean))) {
        return { state: "prefix", matchedChars: clean.length, preview: clean };
      }
      return { state: "none", matchedChars: 0, preview: "" };
    }

    // Vocab mode: supports both Japanese IME and smooth live Romaji conversion
    if (hasJapanese(clean)) {
      const norm = katakanaToHiragana(clean).replace(/\s+/g, "");
      if (norm === entry.reading) {
        return { state: "exact", matchedChars: norm.length, preview: norm };
      }
      if (entry.reading.startsWith(norm)) {
        return { state: "prefix", matchedChars: norm.length, preview: norm };
      }
      return { state: "none", matchedChars: 0, preview: "" };
    }

    const converted = katakanaToHiragana(romajiToHiragana(clean));
    if (converted === entry.reading) {
      return { state: "exact", matchedChars: converted.length, preview: converted };
    }

    // Split converted output into committed kana prefix + optional trailing incomplete romaji letters
    const m = converted.match(/^([^\x00-\x7f]*?)([a-z'-]*)$/);
    if (!m) return { state: "none", matchedChars: 0, preview: "" };
    const committedKana = m[1];
    const pendingAscii = m[2];

    // Special case: trailing single `n` was converted to `ん` by romajiToHiragana,
    // but the target might actually want `na/ni/nu/ne/no/ny` (e.g. typing `hirun` for `ひるね` -> `ひるん`).
    if (
      pendingAscii === "" &&
      committedKana.endsWith("ん") &&
      !entry.reading.startsWith(committedKana)
    ) {
      const withoutN = committedKana.slice(0, -1);
      if (entry.reading.startsWith(withoutN)) {
        const rest = entry.reading.slice(withoutN.length);
        const nextTwo = rest.slice(0, 2);
        const nextOne = rest.slice(0, 1);
        const variants =
          KANA_TO_ROMAJI_PREFIXES.get(nextTwo) ?? KANA_TO_ROMAJI_PREFIXES.get(nextOne) ?? [];
        if (variants.some((v) => v.startsWith("n"))) {
          return { state: "prefix", matchedChars: withoutN.length, preview: withoutN + "n" };
        }
      }
    }

    if (!entry.reading.startsWith(committedKana)) {
      return { state: "none", matchedChars: 0, preview: "" };
    }
    if (!pendingAscii) {
      return { state: "prefix", matchedChars: committedKana.length, preview: committedKana };
    }

    const remaining = entry.reading.slice(committedKana.length);
    if (!remaining) return { state: "none", matchedChars: 0, preview: "" };

    // Check 2-char yōon combo first, then 1-char kana
    const two = remaining.slice(0, 2);
    const one = remaining.slice(0, 1);
    const cand = [
      ...(KANA_TO_ROMAJI_PREFIXES.get(two) ?? []),
      ...(KANA_TO_ROMAJI_PREFIXES.get(one) ?? []),
    ];
    if (cand.some((v) => v.startsWith(pendingAscii))) {
      return {
        state: "prefix",
        matchedChars: committedKana.length,
        preview: committedKana + pendingAscii,
      };
    }

    // Handle doubled-consonant typing for sokuon `っ` (e.g. `k` for `っか`)
    if (one === "っ" && remaining.length >= 2) {
      const afterSokuon = remaining.slice(1, 3);
      const afterOne = remaining.slice(1, 2);
      const nextRomaji = [
        ...(KANA_TO_ROMAJI_PREFIXES.get(afterSokuon) ?? []),
        ...(KANA_TO_ROMAJI_PREFIXES.get(afterOne) ?? []),
      ];
      if (nextRomaji.some((v) => v.startsWith(pendingAscii))) {
        return {
          state: "prefix",
          matchedChars: committedKana.length,
          preview: committedKana + pendingAscii,
        };
      }
    }

    return { state: "none", matchedChars: 0, preview: "" };
  }

  function findLockedTile(rawInput: string): { tile: FallingTile; preview: string; exact: boolean } | null {
    if (!rawInput.trim()) return null;
    let bestExact: { tile: FallingTile; preview: string } | null = null;
    let bestPrefix: { tile: FallingTile; preview: string } | null = null;

    for (const tile of tiles) {
      const ev = evaluateTileMatch(rawInput, tile.entry);
      if (ev.state === "exact") {
        if (!bestExact || tile.y > bestExact.tile.y) {
          bestExact = { tile, preview: ev.preview };
        }
      } else if (ev.state === "prefix") {
        if (!bestPrefix || tile.y > bestPrefix.tile.y) {
          bestPrefix = { tile, preview: ev.preview };
        }
      }
    }
    if (bestExact) return { ...bestExact, exact: true };
    if (bestPrefix) return { ...bestPrefix, exact: false };
    return null;
  }

  async function startGame(drillEntries?: RushEntry[]) {
    const pool = drillEntries && drillEntries.length > 0 ? drillEntries : setupPool;
    if (pool.length === 0) {
      app.toast(
        source === "vocab"
          ? "Look up a few words in Kyomi Player first to unlock Anime Vocab mode."
          : "Select a kana preset to play.",
        "info"
      );
      return;
    }

    stopEngine();
    isDrill = Boolean(drillEntries && drillEntries.length > 0);
    activePool = [...pool];
    tiles = [];
    lasers = [];
    particles = [];
    floats = [];
    damageFlash = 0;

    score = 0;
    wave = 1;
    shields = MAX_SHIELDS;
    cleared = 0;
    combo = 0;
    bestCombo = 0;
    missedInputs = 0;
    typed = "";
    paused = false;
    missToast = null;
    missedList = [];
    submitResult = null;
    finalDurationMs = 0;

    runStartMs = performance.now();
    lastFrameTs = runStartMs;
    nextSpawnIn = 0.25;
    phase = "playing";

    triggerWaveBanner("WAVE 1 · DEFEND SHINJUKU");
    await tick();
    inputEl?.focus();
    rafId = requestAnimationFrame(gameLoop);
  }

  function triggerWaveBanner(text: string) {
    waveBanner = text;
    if (waveBannerTimer) clearTimeout(waveBannerTimer);
    waveBannerTimer = setTimeout(() => {
      waveBanner = null;
    }, 1700);
  }

  function showMissToast(entry: RushEntry) {
    missToast = {
      display: entry.display,
      reading: entry.reading,
      meaning: entry.meaning,
    };
    if (missToastTimer) clearTimeout(missToastTimer);
    missToastTimer = setTimeout(() => {
      missToast = null;
    }, 3200);
  }

  function recordMissed(entry: RushEntry) {
    const idx = missedList.findIndex((m) => m.entry.key === entry.key);
    if (idx >= 0) {
      const next = [...missedList];
      next[idx] = { ...next[idx], count: next[idx].count + 1 };
      missedList = next;
    } else {
      missedList = [...missedList, { entry, count: 1 }];
    }
  }

  function spawnTile(canvasW: number) {
    if (activePool.length === 0) return;

    // Avoid spawning identical readings currently on screen when possible
    const onScreen = new Set(tiles.map((t) => t.entry.reading));
    const candidates = activePool.filter((e) => !onScreen.has(e.reading));
    const pickFrom = candidates.length > 0 ? candidates : activePool;
    const entry = pickFrom[Math.floor(Math.random() * pickFrom.length)];

    const charW = entry.isVocab ? Math.max(76, entry.display.length * 24 + 34) : 64;
    const margin = Math.max(46, charW / 2 + 16);
    const usableW = Math.max(100, canvasW - margin * 2);

    // Pick an X coordinate with comfortable horizontal clearance from recent top tiles
    let chosenX = margin + Math.random() * usableW;
    for (let attempt = 0; attempt < 8; attempt++) {
      const candX = margin + Math.random() * usableW;
      const tooClose = tiles.some(
        (t) => t.y < 140 && Math.abs(t.x - candX) < (t.width + charW) * 0.55
      );
      if (!tooClose) {
        chosenX = candX;
        break;
      }
    }

    const baseSpeed = entry.isVocab ? 34 : 52;
    const waveBoost = (wave - 1) * (entry.isVocab ? 4.5 : 7.5);
    const jitter = (Math.random() - 0.35) * 10;
    const vy = Math.max(26, baseSpeed + waveBoost + jitter);

    tiles.push({
      uid: nextTileUid++,
      entry,
      x: chosenX,
      y: -26,
      vy,
      width: charW,
      spawnedAt: performance.now(),
    });
  }

  function destroyTile(tile: FallingTile, canvasW: number, barrierY: number) {
    tiles = tiles.filter((t) => t.uid !== tile.uid);

    cleared += 1;
    combo += 1;
    if (combo > bestCombo) bestCombo = combo;

    const mult = combo >= 25 ? 4 : combo >= 12 ? 3 : combo >= 5 ? 2 : 1;
    const basePts = tile.entry.isVocab ? 160 : 100;
    const leechFactor = tile.entry.isLeech ? 2 : 1;
    const gained = basePts * mult * leechFactor;
    score += gained;

    const beamColor = tile.entry.isLeech
      ? "#facc15"
      : tile.entry.script === "katakana"
        ? "#38bdf8"
        : "#c084fc";

    lasers.push({
      x1: canvasW * 0.5,
      y1: barrierY + 6,
      x2: tile.x,
      y2: tile.y,
      color: beamColor,
      life: 0.22,
      maxLife: 0.22,
    });

    const pCount = reducedMotion ? 5 : 16;
    for (let i = 0; i < pCount; i++) {
      const angle = (Math.PI * 2 * i) / pCount + Math.random() * 0.4;
      const spd = 70 + Math.random() * 140;
      particles.push({
        x: tile.x,
        y: tile.y,
        vx: Math.cos(angle) * spd,
        vy: Math.sin(angle) * spd,
        color: i % 2 === 0 ? beamColor : "#f472b6",
        size: 2 + Math.random() * 2.5,
        life: 0.48 + Math.random() * 0.2,
        maxLife: 0.65,
      });
    }

    floats.push({
      x: tile.x,
      y: tile.y - 6,
      text: tile.entry.isLeech ? `+${gained} ★ 2×` : `+${gained}`,
      sub: tile.entry.isVocab && tile.entry.meaning ? tile.entry.meaning : "",
      color: tile.entry.isLeech ? "#fde047" : "#67e8f9",
      life: tile.entry.isVocab ? 1.55 : 0.85,
      maxLife: tile.entry.isVocab ? 1.55 : 0.85,
    });

    if (pronounceOnHit) {
      void speakJapanese(tile.entry.display, undefined, tile.entry.isVocab ? tile.entry.reading : undefined);
    }

    const nextWave = Math.floor(cleared / CLEARS_PER_WAVE) + 1;
    if (nextWave > wave) {
      wave = nextWave;
      triggerWaveBanner(`WAVE ${wave}`);
    }
  }

  function clearTypedInput(el?: HTMLInputElement | null) {
    typed = "";
    if (el) el.value = "";
    if (inputEl) inputEl.value = "";
  }

  function handleTyping(val: string, el?: HTMLInputElement | null) {
    if (phase !== "playing" || paused) return;
    typed = val;
    const match = findLockedTile(val);
    if (match?.exact) {
      const rect = canvasEl?.getBoundingClientRect();
      const cw = rect?.width ?? 900;
      const ch = rect?.height ?? 480;
      destroyTile(match.tile, cw, ch - 78);
      clearTypedInput(el);
    }
  }

  function handleInputKeydown(e: KeyboardEvent) {
    if (phase !== "playing") return;
    if (e.key === "Escape") {
      e.preventDefault();
      paused = !paused;
      if (!paused) {
        lastFrameTs = performance.now();
        void tick().then(() => inputEl?.focus());
      }
    } else if (e.key === "Enter" && typed.trim()) {
      // Allow manual clear on Enter if user typed something invalid
      const match = findLockedTile(typed);
      if (!match) {
        missedInputs += 1;
        combo = 0;
        clearTypedInput(e.currentTarget as HTMLInputElement);
      }
    }
  }

  function gameLoop(ts: number) {
    if (phase !== "playing") return;
    const dt = Math.min(0.05, Math.max(0.001, (ts - lastFrameTs) / 1000));
    lastFrameTs = ts;

    const canvas = canvasEl;
    if (!canvas) {
      rafId = requestAnimationFrame(gameLoop);
      return;
    }

    const rect = canvas.getBoundingClientRect();
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const w = Math.max(320, Math.round(rect.width));
    const h = Math.max(360, Math.round(rect.height));
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }

    const ctx = canvas.getContext("2d");
    if (!ctx) {
      rafId = requestAnimationFrame(gameLoop);
      return;
    }

    const barrierY = h - 78;

    if (!paused) {
      // Spawn cadence ramps gently with wave
      nextSpawnIn -= dt;
      const maxOnScreen = Math.min(9, 3 + Math.floor(wave * 0.9));
      if (nextSpawnIn <= 0 && tiles.length < maxOnScreen) {
        spawnTile(w);
        const baseInterval = source === "vocab" ? 2.6 : 1.75;
        const waveCut = Math.min(source === "vocab" ? 1.25 : 0.95, (wave - 1) * 0.14);
        nextSpawnIn = Math.max(0.65, baseInterval - waveCut) * (0.85 + Math.random() * 0.3);
      }

      // Advance falling tiles
      const surviving: FallingTile[] = [];
      let shieldHit = false;
      for (const tile of tiles) {
        tile.y += tile.vy * dt;
        if (tile.y >= barrierY - 12) {
          shields = Math.max(0, shields - 1);
          combo = 0;
          damageFlash = 1;
          shieldHit = true;
          recordMissed(tile.entry);
          showMissToast(tile.entry);
          if (pronounceOnHit) {
            void speakJapanese(
              tile.entry.display,
              undefined,
              tile.entry.isVocab ? tile.entry.reading : undefined
            );
          }
        } else {
          surviving.push(tile);
        }
      }
      tiles = surviving;

      // Update lasers, particles, floating labels
      lasers = lasers
        .map((l) => ({ ...l, life: l.life - dt }))
        .filter((l) => l.life > 0);
      particles = particles
        .map((p) => ({
          ...p,
          x: p.x + p.vx * dt,
          y: p.y + p.vy * dt,
          vy: p.vy + 140 * dt,
          life: p.life - dt,
        }))
        .filter((p) => p.life > 0);
      floats = floats
        .map((f) => ({ ...f, y: f.y - 26 * dt, life: f.life - dt }))
        .filter((f) => f.life > 0);

      if (damageFlash > 0) {
        damageFlash = Math.max(0, damageFlash - dt * 2.4);
      }

      if (shieldHit && shields <= 0) {
        drawFrame(ctx, w, h, dpr, barrierY, ts);
        void finishGame();
        return;
      }
    }

    drawFrame(ctx, w, h, dpr, barrierY, ts);
    rafId = requestAnimationFrame(gameLoop);
  }

  function drawFrame(
    ctx: CanvasRenderingContext2D,
    w: number,
    h: number,
    dpr: number,
    barrierY: number,
    ts: number
  ) {
    ctx.save();
    ctx.scale(dpr, dpr);

    // 1. Tokyo Night sky gradient
    const sky = ctx.createLinearGradient(0, 0, 0, h);
    sky.addColorStop(0, "#070912");
    sky.addColorStop(0.58, "#101428");
    sky.addColorStop(1, "#1c1334");
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, w, h);

    // Subtle neon horizon bloom
    const bloom = ctx.createRadialGradient(w * 0.5, barrierY, 10, w * 0.5, barrierY, w * 0.55);
    bloom.addColorStop(0, "rgba(168, 85, 247, 0.22)");
    bloom.addColorStop(0.55, "rgba(236, 72, 153, 0.08)");
    bloom.addColorStop(1, "rgba(0, 0, 0, 0)");
    ctx.fillStyle = bloom;
    ctx.fillRect(0, 0, w, h);

    // 2. Twinkling stars
    for (const st of stars) {
      const tw = reducedMotion ? 1 : 0.65 + 0.35 * Math.sin(ts * 0.0022 + st.phase);
      ctx.fillStyle = `rgba(226, 232, 240, ${(st.a * tw).toFixed(2)})`;
      ctx.beginPath();
      ctx.arc(st.x * w, st.y * h, st.r, 0, Math.PI * 2);
      ctx.fill();
    }

    // 3. Shinjuku skyline silhouette
    for (const b of skyline) {
      const bx = b.xPct * w;
      const bw = b.wPct * w;
      const bh = b.hPct * h;
      const by = h - bh;

      ctx.fillStyle = b.tint;
      ctx.fillRect(bx, by, bw, bh);

      // Subtle rooftop rim light
      ctx.fillStyle = "rgba(192, 132, 252, 0.16)";
      ctx.fillRect(bx, by, bw, 1.5);

      if (b.antenna) {
        ctx.strokeStyle = "rgba(148, 163, 184, 0.35)";
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(bx + bw * 0.5, by);
        ctx.lineTo(bx + bw * 0.5, by - 16);
        ctx.stroke();
        ctx.fillStyle = "#f43f5e";
        ctx.beginPath();
        ctx.arc(bx + bw * 0.5, by - 17, 2, 0, Math.PI * 2);
        ctx.fill();
      }

      for (const win of b.windows) {
        ctx.fillStyle = win.color;
        ctx.globalAlpha = 0.22;
        ctx.fillRect(bx + win.rx * bw - 2, by + win.ry * bh - 2, 3.5, 5);
      }
      ctx.globalAlpha = 1;
    }

    // 4. City Defense Barrier Line
    const barrierColor =
      shields >= 4 ? "#38bdf8" : shields >= 2 ? "#fbbf24" : "#f87171";
    ctx.save();
    ctx.strokeStyle = barrierColor;
    ctx.lineWidth = 2;
    ctx.shadowColor = barrierColor;
    ctx.shadowBlur = 12;
    ctx.beginPath();
    ctx.moveTo(0, barrierY);
    ctx.lineTo(w, barrierY);
    ctx.stroke();

    // Central defense turret node
    ctx.fillStyle = barrierColor;
    ctx.beginPath();
    ctx.arc(w * 0.5, barrierY, 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();

    // 5. Locked target calculation
    const locked = findLockedTile(typed);

    // 6. Draw falling tiles
    for (const tile of tiles) {
      const isLocked = locked?.tile.uid === tile.uid;
      const pillH = tile.entry.isVocab ? 50 : 48;
      const pillW = tile.width;
      const rx = tile.x - pillW / 2;
      const ry = tile.y - pillH / 2;

      ctx.save();
      // Pill background
      const bgGrad = ctx.createLinearGradient(rx, ry, rx, ry + pillH);
      if (tile.entry.isLeech) {
        bgGrad.addColorStop(0, "rgba(120, 53, 15, 0.88)");
        bgGrad.addColorStop(1, "rgba(69, 26, 3, 0.92)");
      } else if (isLocked) {
        bgGrad.addColorStop(0, "rgba(88, 28, 135, 0.92)");
        bgGrad.addColorStop(1, "rgba(30, 27, 75, 0.95)");
      } else {
        bgGrad.addColorStop(0, "rgba(22, 26, 46, 0.92)");
        bgGrad.addColorStop(1, "rgba(15, 18, 34, 0.94)");
      }

      roundRect(ctx, rx, ry, pillW, pillH, 13);
      ctx.fillStyle = bgGrad;
      ctx.fill();

      ctx.lineWidth = isLocked ? 2.2 : 1.4;
      ctx.strokeStyle = isLocked
        ? "#22d3ee"
        : tile.entry.isLeech
          ? "#facc15"
          : tile.entry.script === "katakana"
            ? "rgba(56, 189, 248, 0.6)"
            : "rgba(168, 85, 247, 0.55)";
      if (isLocked || tile.entry.isLeech) {
        ctx.shadowColor = isLocked ? "#22d3ee" : "#facc15";
        ctx.shadowBlur = 14;
      }
      ctx.stroke();
      ctx.shadowBlur = 0;

      // Targeting reticle corners on locked tile
      if (isLocked) {
        ctx.strokeStyle = "#22d3ee";
        ctx.lineWidth = 2;
        const pad = 6;
        const corner = 8;
        drawBracket(ctx, rx - pad, ry - pad, corner, 1, 1);
        drawBracket(ctx, rx + pillW + pad, ry - pad, corner, -1, 1);
        drawBracket(ctx, rx - pad, ry + pillH + pad, corner, 1, -1);
        drawBracket(ctx, rx + pillW + pad, ry + pillH + pad, corner, -1, -1);
      }

      // Main Japanese text
      ctx.fillStyle = tile.entry.isLeech ? "#fef08a" : "#f8fafc";
      ctx.font = tile.entry.isVocab
        ? `700 21px "Noto Sans JP", "Yu Gothic UI", sans-serif`
        : `700 25px "Noto Sans JP", "Yu Gothic UI", sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(tile.entry.display, tile.x, tile.y + (isLocked && locked ? -4 : 1));

      // Matched prefix highlight underneath locked tile
      if (isLocked && locked?.preview) {
        ctx.fillStyle = "#22d3ee";
        ctx.font = `800 12px "Inter", "Noto Sans JP", sans-serif`;
        ctx.fillText(locked.preview, tile.x, ry + pillH - 9);
      } else if (tile.entry.isLeech) {
        ctx.fillStyle = "#facc15";
        ctx.font = `800 10px "Inter", sans-serif`;
        ctx.fillText("2× LEECH", tile.x, ry - 9);
      }

      ctx.restore();
    }

    // 7. Laser beams
    for (const l of lasers) {
      const alpha = Math.max(0, l.life / l.maxLife);
      ctx.save();
      ctx.strokeStyle = l.color;
      ctx.globalAlpha = alpha;
      ctx.lineWidth = 3.5 * alpha + 1;
      ctx.shadowColor = l.color;
      ctx.shadowBlur = 16;
      ctx.beginPath();
      ctx.moveTo(l.x1, l.y1);
      ctx.lineTo(l.x2, l.y2);
      ctx.stroke();
      ctx.restore();
    }

    // 8. Burst particles
    for (const p of particles) {
      const alpha = Math.max(0, p.life / p.maxLife);
      ctx.fillStyle = p.color;
      ctx.globalAlpha = alpha;
      ctx.beginPath();
      ctx.arc(p.x, p.y, p.size, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalAlpha = 1;

    // 9. Floating scores & English meaning reveals
    for (const f of floats) {
      const alpha = Math.min(1, Math.max(0, f.life / Math.min(0.45, f.maxLife)));
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.textAlign = "center";
      ctx.font = `800 14px "Inter", sans-serif`;
      ctx.fillStyle = f.color;
      ctx.fillText(f.text, f.x, f.y);
      if (f.sub) {
        ctx.font = `600 12px "Inter", sans-serif`;
        ctx.fillStyle = "#e2e8f0";
        ctx.fillText(f.sub, f.x, f.y + 16);
      }
      ctx.restore();
    }

    // 10. Shield impact crimson vignette flash
    if (damageFlash > 0) {
      ctx.fillStyle = `rgba(239, 68, 68, ${(damageFlash * 0.28).toFixed(3)})`;
      ctx.fillRect(0, 0, w, h);
    }

    ctx.restore();
  }

  function roundRect(
    ctx: CanvasRenderingContext2D,
    x: number,
    y: number,
    w: number,
    h: number,
    r: number
  ) {
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.lineTo(x + w - r, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + r);
    ctx.lineTo(x + w, y + h - r);
    ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
    ctx.lineTo(x + r, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - r);
    ctx.lineTo(x, y + r);
    ctx.quadraticCurveTo(x, y, x + r, y);
    ctx.closePath();
  }

  function drawBracket(
    ctx: CanvasRenderingContext2D,
    x: number,
    y: number,
    len: number,
    dx: number,
    dy: number
  ) {
    ctx.beginPath();
    ctx.moveTo(x + len * dx, y);
    ctx.lineTo(x, y);
    ctx.lineTo(x, y + len * dy);
    ctx.stroke();
  }

  async function finishGame() {
    stopEngine();
    phase = "gameover";
    finalDurationMs = Math.max(500, Math.round(performance.now() - runStartMs));
    const totalMissed = missedList.reduce((acc, m) => acc + m.count, 0) + missedInputs;
    const total = cleared + totalMissed;
    finalAccuracy = total > 0 ? Math.round((cleared / total) * 1000) / 10 : 0;
    const avgMs = cleared > 0 ? Math.round(finalDurationMs / cleared) : 0;

    if (isDrill || cleared === 0) {
      submitResult = null;
      return;
    }

    submitting = true;
    try {
      submitResult = await api.submitStudyScore({
        gameMode: activeGameMode,
        presetKey: activePresetKey,
        script: source,
        score,
        accuracyPct: finalAccuracy,
        totalItems: cleared,
        wrongCount: totalMissed,
        durationMs: finalDurationMs,
        avgMs,
        bestStreak: bestCombo,
        waveReached: wave,
      });
      leaderboard = submitResult.leaderboard;
      personalBests = await api.getStudyPersonalBests(null);
    } catch (e) {
      app.toast(`Could not save Kotoba Rush score: ${e}`, "error");
    } finally {
      submitting = false;
    }
  }

  function exitToSetup() {
    stopEngine();
    phase = "setup";
    void loadBoard(activeGameMode, activePresetKey);
  }

  function formatDuration(ms: number): string {
    const secs = Math.floor(ms / 1000);
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return m > 0 ? `${m}m ${String(s).padStart(2, "0")}s` : `${s}s`;
  }

  function formatDateShort(tsSec: number): string {
    if (!tsSec) return "";
    return new Date(tsSec * 1000).toLocaleDateString(undefined, { month: "short", day: "numeric" });
  }
</script>

<div class="rush-shell">
  {#if phase === "setup"}
    <div class="kr-setup-grid">
      <section class="kr-card kr-hero-card">
        <div class="kr-eyebrow">
          <Icon name="flame" size={14} />
          <span>SHINJUKU SKYLINE DEFENSE · <Ja text="言葉ラッシュ" /></span>
        </div>
        <h2>Kotoba Rush</h2>
        <p class="kr-desc">
          Falling kana and Japanese anime vocabulary rain over the neon Shinjuku skyline. Type the
          reading to lock on and zap tiles before they breach your 5 city shields.
        </p>

        <div class="kr-section">
          <span class="kr-label">GAME MODE</span>
          <div class="mode-cards">
            <button
              type="button"
              class="mode-card"
              class:active={source === "hiragana"}
              onclick={() => (source = "hiragana")}
            >
              <span class="mc-glyph"><Ja text="あ" /></span>
              <strong>Hiragana</strong>
              <small>Romaji reflex defense</small>
            </button>
            <button
              type="button"
              class="mode-card"
              class:active={source === "katakana"}
              onclick={() => (source = "katakana")}
            >
              <span class="mc-glyph cyan"><Ja text="ア" /></span>
              <strong>Katakana</strong>
              <small>Loanword script drill</small>
            </button>
            <button
              type="button"
              class="mode-card"
              class:active={source === "mixed"}
              onclick={() => (source = "mixed")}
            >
              <span class="mc-glyph pink"><Ja text="あア" /></span>
              <strong>Mixed Kana</strong>
              <small>Both scripts combined</small>
            </button>
            <button
              type="button"
              class="mode-card vocab"
              class:active={source === "vocab"}
              onclick={() => (source = "vocab")}
            >
              <span class="mc-glyph gold"><Ja text="言葉" /></span>
              <strong>My Anime Vocab</strong>
              <small>{eligibleVocabEntries.length} words ready · 2× leeches</small>
            </button>
          </div>
        </div>

        {#if source !== "vocab"}
          <div class="kr-section">
            <span class="kr-label">KANA PRESET</span>
            <div class="preset-row">
              {#each [
                { id: "basic", label: "All Basic (46)" },
                { id: "basic+dakuten", label: "Basic + Dakuten (71)" },
                { id: "all", label: "All + Combos (104)" },
                { id: "dakuten", label: "Dakuten Only (25)" },
                { id: "combo", label: "Combos Only (33)" },
              ] as p (p.id)}
                <button
                  type="button"
                  class="preset-chip"
                  class:active={kanaPreset === p.id}
                  onclick={() => (kanaPreset = p.id as KanaPresetId)}
                >
                  {p.label}
                </button>
              {/each}
            </div>
          </div>
        {:else if eligibleVocabEntries.length < 3}
          <div class="kr-notice">
            <Icon name="sparkles" size={16} />
            <span>
              Look up at least 3 Japanese words in Kyomi Player to play <strong>My Anime Vocab</strong>
              mode — your repeat-lookup leeches (3×+) will appear in gold for double points!
            </span>
          </div>
        {:else}
          <div class="kr-notice ok">
            <Icon name="sparkles" size={16} />
            <span>
              Drawing from <strong>{eligibleVocabEntries.length}</strong> words in your Vocabulary
              Bank (type romaji or Japanese IME reading). Gold tiles mark your repeat lookups for
              <strong>2× bonus points</strong>!
            </span>
          </div>
        {/if}

        <label class="kr-toggle">
          <input type="checkbox" bind:checked={pronounceOnHit} />
          <span>Pronounce words/kana on hit &amp; miss</span>
        </label>

        <div class="kr-launch-row">
          <button
            type="button"
            class="btn-launch"
            disabled={source === "vocab" ? eligibleVocabEntries.length < 3 : setupPool.length === 0}
            onclick={() => startGame()}
          >
            <Icon name="play" size={16} />
            <span>Launch Kotoba Rush ({setupPool.length} tiles)</span>
          </button>

          {#if currentPersonalBest}
            <div class="pb-inline">
              <Icon name="trophy" size={15} />
              <span>Best: <strong>{currentPersonalBest.bestScore.toLocaleString()}</strong> pts</span>
            </div>
          {/if}
        </div>
      </section>

      <aside class="kr-card kr-board-card">
        <div class="board-head">
          <h3><Icon name="trophy" size={15} /> Top-10 Highscores</h3>
          <span class="board-sub">{describePresetKey(activePresetKey)}</span>
        </div>

        {#if loadingBoard}
          <p class="board-empty">Loading leaderboard…</p>
        {:else if leaderboard.length === 0}
          <p class="board-empty">
            No runs recorded for this mode yet. Defend the skyline to claim #1!
          </p>
        {:else}
          <ol class="board-list">
            {#each leaderboard as row, i (row.id)}
              <li class="board-row" class:gold={i === 0} class:silver={i === 1} class:bronze={i === 2}>
                <span class="b-rank">#{i + 1}</span>
                <span class="b-score">{row.score.toLocaleString()}</span>
                <span class="b-meta">W{row.waveReached} · {Math.round(row.accuracyPct)}%</span>
                <span class="b-date">{formatDateShort(row.createdAt)}</span>
              </li>
            {/each}
          </ol>
        {/if}
      </aside>
    </div>
  {:else if phase === "playing"}
    <div class="kr-arena-wrap">
      <!-- Top HUD -->
      <div class="arena-hud">
        <div class="hud-left">
          <button type="button" class="hud-btn" onclick={exitToSetup}>
            <Icon name="chevron-left" size={14} /> Exit
          </button>
          <button
            type="button"
            class="hud-btn"
            onclick={() => {
              paused = !paused;
              if (!paused) {
                lastFrameTs = performance.now();
                void tick().then(() => inputEl?.focus());
              }
            }}
          >
            {paused ? "Resume" : "Pause"} <kbd>Esc</kbd>
          </button>
        </div>

        <div class="hud-center">
          <div class="hud-metric">
            <span class="hm-lbl">SCORE</span>
            <strong class="hm-val">{score.toLocaleString()}</strong>
          </div>
          <div class="hud-metric">
            <span class="hm-lbl">WAVE</span>
            <strong class="hm-val violet">{wave}</strong>
          </div>
          <div class="hud-metric">
            <span class="hm-lbl">COMBO</span>
            <strong class="hm-val" class:hot={comboMultiplier >= 2}>
              {combo} <small>×{comboMultiplier}</small>
            </strong>
          </div>
        </div>

        <div class="hud-shields" aria-label={`${shields} of ${MAX_SHIELDS} shields remaining`}>
          <span class="hm-lbl">SHIELDS</span>
          <div class="shield-pips">
            {#each Array(MAX_SHIELDS) as _, idx}
              <span class="shield-pip" class:alive={idx < shields} class:low={shields <= 1}></span>
            {/each}
          </div>
        </div>
      </div>

      <!-- Canvas Stage -->
      <div class="canvas-stage">
        <canvas bind:this={canvasEl} class="rush-canvas"></canvas>

        {#if waveBanner}
          <div class="wave-banner">{waveBanner}</div>
        {/if}

        {#if paused}
          <div class="pause-overlay">
            <h3>Paused</h3>
            <p>Press <kbd>Esc</kbd> or click Resume to defend Shinjuku.</p>
            <button
              type="button"
              class="btn-launch"
              onclick={() => {
                paused = false;
                lastFrameTs = performance.now();
                void tick().then(() => inputEl?.focus());
              }}
            >
              Resume Game
            </button>
          </div>
        {/if}

        {#if missToast}
          <div class="miss-toast">
            <span class="mt-tag">BREACH</span>
            <strong class="mt-disp">{missToast.display}</strong>
            <span class="mt-read">→ {missToast.reading}</span>
            {#if missToast.meaning}
              <span class="mt-mean">· {missToast.meaning}</span>
            {/if}
          </div>
        {/if}
      </div>

      <!-- Bottom Input Bar -->
      <div class="arena-input-bar">
        <input
          bind:this={inputEl}
          type="text"
          class="rush-input"
          value={typed}
          oninput={(e) => handleTyping(e.currentTarget.value, e.currentTarget)}
          onkeydown={handleInputKeydown}
          placeholder={source === "vocab"
            ? "Type reading (romaji or Japanese IME) to lock on & zap..."
            : "Type romaji to lock on & zap falling kana..."}
          autocomplete="off"
          autocapitalize="off"
          autocorrect="off"
          spellcheck="false"
          disabled={paused}
        />
        {#if typed}
          <button
            type="button"
            class="clear-btn"
            onclick={() => {
              clearTypedInput();
              inputEl?.focus();
            }}
          >
            Clear
          </button>
        {/if}
      </div>
    </div>
  {:else}
    <!-- Game Over Summary -->
    <div class="kr-gameover">
      <div class="kr-card go-hero">
        {#if submitResult?.isNewHighScore}
          <div class="highscore-banner">
            <Icon name="trophy" size={17} />
            <span>
              NEW HIGH SCORE!
              {#if submitResult.previousBest !== null}
                (+{(score - submitResult.previousBest).toLocaleString()} pts)
              {/if}
            </span>
          </div>
        {:else if isDrill}
          <div class="drill-banner">Missed-Items Drill Complete</div>
        {/if}

        <div class="go-head">
          <div>
            <h2>City Shields Depleted</h2>
            <p class="go-sub">
              {describePresetKey(activePresetKey)}
              {#if submitResult && !isDrill}
                · Ranked <strong>#{submitResult.rank}</strong> on your board
              {/if}
            </p>
          </div>
          <div class="go-score">
            <span class="gs-val">{score.toLocaleString()}</span>
            <span class="gs-lbl">FINAL SCORE</span>
          </div>
        </div>

        <div class="stat-tiles">
          <div class="stat-tile">
            <span class="st-val">Wave {wave}</span>
            <span class="st-lbl">Reached</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{cleared}</span>
            <span class="st-lbl">Zapped</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{finalAccuracy.toFixed(1)}%</span>
            <span class="st-lbl">Accuracy</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{bestCombo}</span>
            <span class="st-lbl">Best Combo</span>
          </div>
          <div class="stat-tile">
            <span class="st-val">{formatDuration(finalDurationMs)}</span>
            <span class="st-lbl">Survived</span>
          </div>
        </div>

        <div class="go-actions">
          <button type="button" class="btn-launch" onclick={() => startGame()}>
            <Icon name="refresh" size={15} /> Play Again
          </button>
          {#if missedList.length > 0}
            <button
              type="button"
              class="btn-secondary"
              onclick={() => startGame(missedList.map((m) => m.entry))}
            >
              <Icon name="sparkles" size={15} /> Drill Missed ({missedList.length})
            </button>
          {/if}
          <button type="button" class="btn-ghost" onclick={exitToSetup}>
            Change Mode
          </button>
        </div>
      </div>

      <div class="go-lower">
        <section class="kr-card">
          <div class="board-head">
            <h3>Missed in This Run</h3>
            <span class="board-sub">Click to hear pronunciation</span>
          </div>
          {#if missedList.length === 0}
            <p class="board-empty">No breached tiles recorded.</p>
          {:else}
            <div class="missed-rows">
              {#each missedList as m (m.entry.key)}
                <div class="missed-row">
                  <button
                    type="button"
                    class="m-speak"
                    onclick={() =>
                      speakJapanese(
                        m.entry.display,
                        undefined,
                        m.entry.isVocab ? m.entry.reading : undefined
                      )}
                    title="Hear pronunciation"
                  >
                    <Icon name="volume" size={14} />
                  </button>
                  <div class="m-info">
                    <span class="m-disp">{m.entry.display}</span>
                    <span class="m-read">{m.entry.reading}</span>
                    {#if m.entry.meaning}
                      <span class="m-mean">{m.entry.meaning}</span>
                    {/if}
                  </div>
                  {#if m.entry.wordItem && ankiEnabled && onMineWord}
                    <button
                      type="button"
                      class="m-anki"
                      class:mined={Boolean(m.entry.wordItem.ankiNoteId)}
                      disabled={miningWordId === m.entry.wordItem.id || Boolean(m.entry.wordItem.ankiNoteId)}
                      onclick={() => m.entry.wordItem && onMineWord?.(m.entry.wordItem)}
                    >
                      {#if m.entry.wordItem.ankiNoteId}
                        Anki ✓
                      {:else if miningWordId === m.entry.wordItem.id}
                        Mining…
                      {:else}
                        + Anki
                      {/if}
                    </button>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        </section>

        <section class="kr-card">
          <div class="board-head">
            <h3><Icon name="trophy" size={15} /> Top-10 Highscores</h3>
            <span class="board-sub">{describePresetKey(activePresetKey)}</span>
          </div>
          {#if submitting}
            <p class="board-empty">Saving score…</p>
          {:else if isDrill}
            <p class="board-empty">
              Practice drills don't overwrite main leaderboards. Play a standard mode to set a record!
            </p>
          {:else if leaderboard.length === 0}
            <p class="board-empty">No scores recorded yet.</p>
          {:else}
            <ol class="board-list">
              {#each leaderboard as row, i (row.id)}
                <li
                  class="board-row"
                  class:gold={i === 0}
                  class:silver={i === 1}
                  class:bronze={i === 2}
                  class:is-current={submitResult?.entry.id === row.id}
                >
                  <span class="b-rank">#{i + 1}</span>
                  <span class="b-score">{row.score.toLocaleString()}</span>
                  <span class="b-meta">
                    W{row.waveReached} · {row.totalItems} hits · {Math.round(row.accuracyPct)}%
                  </span>
                  <span class="b-date">{formatDateShort(row.createdAt)}</span>
                </li>
              {/each}
            </ol>
          {/if}
        </section>
      </div>
    </div>
  {/if}
</div>

<style>
  .rush-shell {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .kr-setup-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 340px;
    gap: 18px;
    align-items: start;
  }
  @media (max-width: 1060px) {
    .kr-setup-grid { grid-template-columns: 1fr; }
  }
  .kr-card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 16px;
    padding: 20px 22px;
    box-shadow: var(--shadow-sm);
  }
  .kr-hero-card {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .kr-eyebrow {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--font-label);
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.12em;
    color: #f472b6;
  }
  .kr-hero-card h2 {
    margin: -8px 0 0;
    font-size: 26px;
    font-weight: 800;
  }
  .kr-desc {
    margin: -6px 0 0;
    font-size: 13.5px;
    color: var(--text-2);
    line-height: 1.55;
    max-width: 66ch;
  }
  .kr-section {
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  .kr-label {
    font-family: var(--font-label);
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.1em;
    color: var(--text-3);
  }
  .mode-cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
  }
  .mode-card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 14px;
    border-radius: 14px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    cursor: pointer;
    font-family: inherit;
    text-align: left;
    transition: all 140ms var(--ease);
  }
  .mode-card:hover {
    border-color: var(--border-strong);
    transform: translateY(-1px);
  }
  .mode-card.active {
    border-color: rgba(168, 85, 247, 0.72);
    background: linear-gradient(155deg, rgba(168, 85, 247, 0.18), rgba(236, 72, 153, 0.1));
    color: var(--text);
  }
  .mode-card.vocab.active {
    border-color: rgba(250, 204, 21, 0.72);
    background: linear-gradient(155deg, rgba(250, 204, 21, 0.15), rgba(168, 85, 247, 0.14));
  }
  .mc-glyph {
    font-size: 22px;
    font-weight: 800;
    color: #c084fc;
  }
  .mc-glyph.cyan { color: #38bdf8; }
  .mc-glyph.pink { color: #f472b6; }
  .mc-glyph.gold { color: #fde047; }
  .mode-card strong { font-size: 14px; color: var(--text); }
  .mode-card small { font-size: 11.5px; color: var(--text-3); }

  .preset-row {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }
  .preset-chip {
    padding: 6px 12px;
    border-radius: 99px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    font-family: inherit;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .preset-chip:hover { color: var(--text); border-color: var(--border-strong); }
  .preset-chip.active {
    border-color: rgba(168, 85, 247, 0.7);
    background: rgba(168, 85, 247, 0.18);
    color: #f3e8ff;
  }
  .kr-notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 14px;
    border-radius: 12px;
    background: rgba(251, 191, 36, 0.1);
    border: 1px solid rgba(251, 191, 36, 0.35);
    color: #fde68a;
    font-size: 12.5px;
    line-height: 1.45;
  }
  .kr-notice.ok {
    background: rgba(168, 85, 247, 0.12);
    border-color: rgba(168, 85, 247, 0.35);
    color: #e9d5ff;
  }
  .kr-toggle {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--text-2);
    cursor: pointer;
    user-select: none;
  }
  .kr-toggle input { accent-color: var(--accent); width: 15px; height: 15px; }
  .kr-launch-row {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
    padding-top: 4px;
  }
  .btn-launch {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 12px 20px;
    border-radius: 12px;
    border: none;
    background: var(--cta);
    color: var(--on-cta);
    font-family: inherit;
    font-size: 14px;
    font-weight: 800;
    cursor: pointer;
    box-shadow: var(--neon-glow);
    transition: transform 130ms var(--ease), filter 130ms var(--ease);
  }
  .btn-launch:hover:not(:disabled) {
    filter: brightness(1.08);
    transform: translateY(-1px);
  }
  .btn-launch:disabled {
    opacity: 0.45;
    cursor: not-allowed;
    box-shadow: none;
  }
  .pb-inline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 12px;
    border-radius: 10px;
    background: rgba(250, 204, 21, 0.1);
    border: 1px solid rgba(250, 204, 21, 0.3);
    color: #fde047;
    font-size: 12.5px;
  }

  /* Leaderboard */
  .board-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 10px;
  }
  .board-head h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 800;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .board-sub { font-size: 11.5px; color: var(--text-3); }
  .board-empty { margin: 0; font-size: 12.5px; color: var(--text-3); line-height: 1.5; }
  .board-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .board-row {
    display: grid;
    grid-template-columns: 30px auto 1fr auto;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border-radius: 10px;
    background: var(--bg-2);
    border: 1px solid transparent;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .board-row.gold .b-rank { color: #fde047; font-weight: 900; }
  .board-row.silver .b-rank { color: #e2e8f0; font-weight: 800; }
  .board-row.bronze .b-rank { color: #fdba74; font-weight: 800; }
  .board-row.is-current {
    border-color: rgba(168, 85, 247, 0.75);
    background: rgba(168, 85, 247, 0.16);
  }
  .b-rank { color: var(--text-3); font-weight: 700; }
  .b-score { font-weight: 800; color: var(--text); }
  .b-meta { color: var(--text-2); text-align: right; }
  .b-date { color: var(--text-3); font-size: 11px; text-align: right; }

  /* Arena */
  .kr-arena-wrap {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .arena-hud {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 12px 16px;
    border-radius: 14px;
    background: var(--surface);
    border: 1px solid var(--border);
  }
  .hud-left,
  .hud-center {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .hud-center { gap: 22px; }
  .hud-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 11px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    font-family: inherit;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .hud-btn:hover { color: var(--text); border-color: var(--border-strong); }
  .hud-btn kbd,
  .pause-overlay kbd {
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--surface-3);
    border: 1px solid var(--border-strong);
    font-family: inherit;
    font-size: 10px;
  }
  .hud-metric {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
  }
  .hm-lbl {
    font-family: var(--font-label);
    font-size: 9.5px;
    font-weight: 800;
    letter-spacing: 0.12em;
    color: var(--text-3);
  }
  .hm-val {
    font-size: 18px;
    font-weight: 900;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .hm-val.violet { color: #c084fc; }
  .hm-val.hot { color: #fde047; }
  .hm-val small { font-size: 12px; opacity: 0.85; }
  .hud-shields {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 4px;
  }
  .shield-pips {
    display: flex;
    gap: 5px;
  }
  .shield-pip {
    width: 18px;
    height: 8px;
    border-radius: 99px;
    background: rgba(148, 163, 184, 0.18);
    border: 1px solid var(--border);
    transition: all 160ms var(--ease);
  }
  .shield-pip.alive {
    background: #38bdf8;
    border-color: #7dd3fc;
    box-shadow: 0 0 8px rgba(56, 189, 248, 0.65);
  }
  .shield-pip.alive.low {
    background: #f87171;
    border-color: #fca5a5;
    box-shadow: 0 0 10px rgba(248, 113, 113, 0.85);
  }

  .canvas-stage {
    position: relative;
    border-radius: 18px;
    overflow: hidden;
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-md);
    background: #070912;
  }
  .rush-canvas {
    display: block;
    width: 100%;
    height: 490px;
  }
  .wave-banner {
    position: absolute;
    top: 34%;
    left: 50%;
    transform: translate(-50%, -50%);
    padding: 10px 24px;
    border-radius: 99px;
    background: rgba(15, 18, 34, 0.85);
    border: 1px solid rgba(192, 132, 252, 0.7);
    color: #f3e8ff;
    font-family: var(--font-label);
    font-size: 16px;
    font-weight: 900;
    letter-spacing: 0.16em;
    box-shadow: 0 0 32px rgba(168, 85, 247, 0.45);
    pointer-events: none;
  }
  .pause-overlay {
    position: absolute;
    inset: 0;
    background: rgba(7, 9, 18, 0.78);
    backdrop-filter: blur(6px);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
  }
  .pause-overlay h3 { margin: 0; font-size: 24px; }
  .pause-overlay p { margin: 0 0 6px; font-size: 13px; color: var(--text-2); }
  .miss-toast {
    position: absolute;
    left: 50%;
    bottom: 14px;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 7px 14px;
    border-radius: 99px;
    background: rgba(69, 10, 10, 0.88);
    border: 1px solid rgba(248, 113, 113, 0.65);
    color: #fecaca;
    font-size: 13px;
    max-width: calc(100% - 28px);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    pointer-events: none;
  }
  .mt-tag {
    font-size: 10px;
    font-weight: 900;
    letter-spacing: 0.1em;
    padding: 2px 6px;
    border-radius: 99px;
    background: rgba(248, 113, 113, 0.25);
    color: #fca5a5;
  }
  .mt-disp { color: #ffffff; font-size: 15px; }
  .mt-read { color: #fde68a; font-weight: 700; }
  .mt-mean { color: #cbd5e1; }

  .arena-input-bar {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .rush-input {
    flex: 1;
    height: 50px;
    padding: 0 18px;
    border-radius: 14px;
    border: 1.5px solid var(--border-strong);
    background: var(--surface);
    color: var(--text);
    font-family: inherit;
    font-size: 18px;
    font-weight: 700;
    text-align: center;
    outline: none;
    transition: border-color 120ms var(--ease), box-shadow 120ms var(--ease);
  }
  .rush-input:focus {
    border-color: #22d3ee;
    box-shadow: 0 0 0 3px rgba(34, 211, 238, 0.2);
  }
  .clear-btn {
    height: 50px;
    padding: 0 16px;
    border-radius: 14px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-2);
    font-family: inherit;
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
  }
  .clear-btn:hover { color: var(--text); }

  /* Game Over */
  .kr-gameover {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .go-hero {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .highscore-banner {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    align-self: flex-start;
    padding: 7px 14px;
    border-radius: 99px;
    background: linear-gradient(135deg, rgba(250, 204, 21, 0.22), rgba(249, 115, 22, 0.18));
    border: 1px solid rgba(250, 204, 21, 0.55);
    color: #fef08a;
    font-size: 12.5px;
    font-weight: 800;
    letter-spacing: 0.05em;
  }
  .drill-banner {
    display: inline-flex;
    align-self: flex-start;
    padding: 5px 12px;
    border-radius: 99px;
    background: rgba(168, 85, 247, 0.16);
    border: 1px solid rgba(168, 85, 247, 0.45);
    color: #e9d5ff;
    font-size: 12px;
    font-weight: 700;
  }
  .go-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }
  .go-head h2 { margin: 0; font-size: 24px; font-weight: 800; }
  .go-sub { margin: 4px 0 0; font-size: 13px; color: var(--text-2); }
  .go-score {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
  }
  .gs-val {
    font-size: 38px;
    font-weight: 900;
    line-height: 1;
    background: var(--cta);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
    font-variant-numeric: tabular-nums;
  }
  .gs-lbl {
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.14em;
    color: var(--text-3);
    margin-top: 3px;
  }
  .stat-tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
    gap: 10px;
  }
  .stat-tile {
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-2);
    border: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .st-val { font-size: 18px; font-weight: 800; color: var(--text); font-variant-numeric: tabular-nums; }
  .st-lbl { font-size: 11px; color: var(--text-3); font-weight: 600; }
  .go-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .btn-secondary {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 11px 16px;
    border-radius: 12px;
    border: 1px solid rgba(168, 85, 247, 0.55);
    background: rgba(168, 85, 247, 0.16);
    color: #f3e8ff;
    font-family: inherit;
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
  }
  .btn-secondary:hover { background: rgba(168, 85, 247, 0.26); }
  .btn-ghost {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 11px 16px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    color: var(--text-2);
    font-family: inherit;
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
  }
  .btn-ghost:hover { color: var(--text); border-color: var(--border-strong); }

  .go-lower {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.15fr);
    gap: 18px;
    align-items: start;
  }
  @media (max-width: 960px) {
    .go-lower { grid-template-columns: 1fr; }
  }
  .missed-rows {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .missed-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 11px;
    border-radius: 11px;
    background: var(--bg-2);
    border: 1px solid var(--border);
  }
  .m-speak {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text-2);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }
  .m-speak:hover { color: var(--text); border-color: var(--accent); }
  .m-info {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
    flex: 1;
    min-width: 0;
  }
  .m-disp { font-size: 17px; font-weight: 700; color: var(--text); }
  .m-read { font-size: 12.5px; font-weight: 700; color: #fca5a5; }
  .m-mean { font-size: 12px; color: var(--text-3); }
  .m-anki {
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid rgba(56, 189, 248, 0.45);
    background: rgba(56, 189, 248, 0.12);
    color: #bae6fd;
    font-family: inherit;
    font-size: 11.5px;
    font-weight: 700;
    cursor: pointer;
    flex-shrink: 0;
  }
  .m-anki.mined {
    border-color: rgba(52, 211, 153, 0.45);
    background: rgba(52, 211, 153, 0.14);
    color: #a7f3d0;
    cursor: default;
  }
</style>
