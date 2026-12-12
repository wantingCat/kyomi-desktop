export type KanaScript = "hiragana" | "katakana" | "mixed";
export type KanaCategory = "basic" | "dakuten" | "combo";
export type KanaFontVariant = "sans" | "mincho" | "rounded";

export interface KanaGlyphSpec {
  kana: string;
  romaji: string[];
}

export interface KanaRowSpec {
  id: string;
  label: string;
  category: KanaCategory;
  hiragana: KanaGlyphSpec[];
  katakana: KanaGlyphSpec[];
}

export interface KanaItem {
  id: string;
  kana: string;
  script: "hiragana" | "katakana";
  rowId: string;
  category: KanaCategory;
  romaji: string[];
  displayRomaji: string;
}

export const KANA_ROWS: KanaRowSpec[] = [
  // Basic 46 (10 rows)
  {
    id: "a",
    label: "a",
    category: "basic",
    hiragana: [
      { kana: "あ", romaji: ["a"] },
      { kana: "い", romaji: ["i"] },
      { kana: "う", romaji: ["u"] },
      { kana: "え", romaji: ["e"] },
      { kana: "お", romaji: ["o"] },
    ],
    katakana: [
      { kana: "ア", romaji: ["a"] },
      { kana: "イ", romaji: ["i"] },
      { kana: "ウ", romaji: ["u"] },
      { kana: "エ", romaji: ["e"] },
      { kana: "オ", romaji: ["o"] },
    ],
  },
  {
    id: "ka",
    label: "ka",
    category: "basic",
    hiragana: [
      { kana: "か", romaji: ["ka"] },
      { kana: "き", romaji: ["ki"] },
      { kana: "く", romaji: ["ku"] },
      { kana: "け", romaji: ["ke"] },
      { kana: "こ", romaji: ["ko"] },
    ],
    katakana: [
      { kana: "カ", romaji: ["ka"] },
      { kana: "キ", romaji: ["ki"] },
      { kana: "ク", romaji: ["ku"] },
      { kana: "ケ", romaji: ["ke"] },
      { kana: "コ", romaji: ["ko"] },
    ],
  },
  {
    id: "sa",
    label: "sa",
    category: "basic",
    hiragana: [
      { kana: "さ", romaji: ["sa"] },
      { kana: "し", romaji: ["shi", "si"] },
      { kana: "す", romaji: ["su"] },
      { kana: "せ", romaji: ["se"] },
      { kana: "そ", romaji: ["so"] },
    ],
    katakana: [
      { kana: "サ", romaji: ["sa"] },
      { kana: "シ", romaji: ["shi", "si"] },
      { kana: "ス", romaji: ["su"] },
      { kana: "セ", romaji: ["se"] },
      { kana: "ソ", romaji: ["so"] },
    ],
  },
  {
    id: "ta",
    label: "ta",
    category: "basic",
    hiragana: [
      { kana: "た", romaji: ["ta"] },
      { kana: "ち", romaji: ["chi", "ti"] },
      { kana: "つ", romaji: ["tsu", "tu"] },
      { kana: "て", romaji: ["te"] },
      { kana: "と", romaji: ["to"] },
    ],
    katakana: [
      { kana: "タ", romaji: ["ta"] },
      { kana: "チ", romaji: ["chi", "ti"] },
      { kana: "ツ", romaji: ["tsu", "tu"] },
      { kana: "テ", romaji: ["te"] },
      { kana: "ト", romaji: ["to"] },
    ],
  },
  {
    id: "na",
    label: "na",
    category: "basic",
    hiragana: [
      { kana: "な", romaji: ["na"] },
      { kana: "に", romaji: ["ni"] },
      { kana: "ぬ", romaji: ["nu"] },
      { kana: "ね", romaji: ["ne"] },
      { kana: "の", romaji: ["no"] },
    ],
    katakana: [
      { kana: "ナ", romaji: ["na"] },
      { kana: "ニ", romaji: ["ni"] },
      { kana: "ヌ", romaji: ["nu"] },
      { kana: "ネ", romaji: ["ne"] },
      { kana: "ノ", romaji: ["no"] },
    ],
  },
  {
    id: "ha",
    label: "ha",
    category: "basic",
    hiragana: [
      { kana: "は", romaji: ["ha"] },
      { kana: "ひ", romaji: ["hi"] },
      { kana: "ふ", romaji: ["fu", "hu"] },
      { kana: "へ", romaji: ["he"] },
      { kana: "ほ", romaji: ["ho"] },
    ],
    katakana: [
      { kana: "ハ", romaji: ["ha"] },
      { kana: "ヒ", romaji: ["hi"] },
      { kana: "フ", romaji: ["fu", "hu"] },
      { kana: "ヘ", romaji: ["he"] },
      { kana: "ホ", romaji: ["ho"] },
    ],
  },
  {
    id: "ma",
    label: "ma",
    category: "basic",
    hiragana: [
      { kana: "ま", romaji: ["ma"] },
      { kana: "み", romaji: ["mi"] },
      { kana: "む", romaji: ["mu"] },
      { kana: "め", romaji: ["me"] },
      { kana: "も", romaji: ["mo"] },
    ],
    katakana: [
      { kana: "マ", romaji: ["ma"] },
      { kana: "ミ", romaji: ["mi"] },
      { kana: "ム", romaji: ["mu"] },
      { kana: "メ", romaji: ["me"] },
      { kana: "モ", romaji: ["mo"] },
    ],
  },
  {
    id: "ya",
    label: "ya",
    category: "basic",
    hiragana: [
      { kana: "や", romaji: ["ya"] },
      { kana: "ゆ", romaji: ["yu"] },
      { kana: "よ", romaji: ["yo"] },
    ],
    katakana: [
      { kana: "ヤ", romaji: ["ya"] },
      { kana: "ユ", romaji: ["yu"] },
      { kana: "ヨ", romaji: ["yo"] },
    ],
  },
  {
    id: "ra",
    label: "ra",
    category: "basic",
    hiragana: [
      { kana: "ら", romaji: ["ra"] },
      { kana: "り", romaji: ["ri"] },
      { kana: "る", romaji: ["ru"] },
      { kana: "れ", romaji: ["re"] },
      { kana: "ろ", romaji: ["ro"] },
    ],
    katakana: [
      { kana: "ラ", romaji: ["ra"] },
      { kana: "リ", romaji: ["ri"] },
      { kana: "ル", romaji: ["ru"] },
      { kana: "レ", romaji: ["re"] },
      { kana: "ロ", romaji: ["ro"] },
    ],
  },
  {
    id: "wa",
    label: "wa",
    category: "basic",
    hiragana: [
      { kana: "わ", romaji: ["wa"] },
      { kana: "を", romaji: ["wo", "o"] },
      { kana: "ん", romaji: ["n", "nn"] },
    ],
    katakana: [
      { kana: "ワ", romaji: ["wa"] },
      { kana: "ヲ", romaji: ["wo", "o"] },
      { kana: "ン", romaji: ["n", "nn"] },
    ],
  },

  // Dakuten & Handakuten 25 (5 rows)
  {
    id: "ga",
    label: "ga",
    category: "dakuten",
    hiragana: [
      { kana: "が", romaji: ["ga"] },
      { kana: "ぎ", romaji: ["gi"] },
      { kana: "ぐ", romaji: ["gu"] },
      { kana: "げ", romaji: ["ge"] },
      { kana: "ご", romaji: ["go"] },
    ],
    katakana: [
      { kana: "ガ", romaji: ["ga"] },
      { kana: "ギ", romaji: ["gi"] },
      { kana: "グ", romaji: ["gu"] },
      { kana: "ゲ", romaji: ["ge"] },
      { kana: "ゴ", romaji: ["go"] },
    ],
  },
  {
    id: "za",
    label: "za",
    category: "dakuten",
    hiragana: [
      { kana: "ざ", romaji: ["za"] },
      { kana: "じ", romaji: ["ji", "zi"] },
      { kana: "ず", romaji: ["zu"] },
      { kana: "ぜ", romaji: ["ze"] },
      { kana: "ぞ", romaji: ["zo"] },
    ],
    katakana: [
      { kana: "ザ", romaji: ["za"] },
      { kana: "ジ", romaji: ["ji", "zi"] },
      { kana: "ズ", romaji: ["zu"] },
      { kana: "ゼ", romaji: ["ze"] },
      { kana: "ゾ", romaji: ["zo"] },
    ],
  },
  {
    id: "da",
    label: "da",
    category: "dakuten",
    hiragana: [
      { kana: "だ", romaji: ["da"] },
      { kana: "ぢ", romaji: ["ji", "di", "zi"] },
      { kana: "づ", romaji: ["zu", "du"] },
      { kana: "で", romaji: ["de"] },
      { kana: "ど", romaji: ["do"] },
    ],
    katakana: [
      { kana: "ダ", romaji: ["da"] },
      { kana: "ヂ", romaji: ["ji", "di", "zi"] },
      { kana: "ヅ", romaji: ["zu", "du"] },
      { kana: "デ", romaji: ["de"] },
      { kana: "ド", romaji: ["do"] },
    ],
  },
  {
    id: "ba",
    label: "ba",
    category: "dakuten",
    hiragana: [
      { kana: "ば", romaji: ["ba"] },
      { kana: "び", romaji: ["bi"] },
      { kana: "ぶ", romaji: ["bu"] },
      { kana: "べ", romaji: ["be"] },
      { kana: "ぼ", romaji: ["bo"] },
    ],
    katakana: [
      { kana: "バ", romaji: ["ba"] },
      { kana: "ビ", romaji: ["bi"] },
      { kana: "ブ", romaji: ["bu"] },
      { kana: "ベ", romaji: ["be"] },
      { kana: "ボ", romaji: ["bo"] },
    ],
  },
  {
    id: "pa",
    label: "pa",
    category: "dakuten",
    hiragana: [
      { kana: "ぱ", romaji: ["pa"] },
      { kana: "ぴ", romaji: ["pi"] },
      { kana: "ぷ", romaji: ["pu"] },
      { kana: "ぺ", romaji: ["pe"] },
      { kana: "ぽ", romaji: ["po"] },
    ],
    katakana: [
      { kana: "パ", romaji: ["pa"] },
      { kana: "ピ", romaji: ["pi"] },
      { kana: "プ", romaji: ["pu"] },
      { kana: "ペ", romaji: ["pe"] },
      { kana: "ポ", romaji: ["po"] },
    ],
  },

  // Combos / Yōon 33 (11 rows)
  {
    id: "kya",
    label: "kya",
    category: "combo",
    hiragana: [
      { kana: "きゃ", romaji: ["kya"] },
      { kana: "きゅ", romaji: ["kyu"] },
      { kana: "きょ", romaji: ["kyo"] },
    ],
    katakana: [
      { kana: "キャ", romaji: ["kya"] },
      { kana: "キュ", romaji: ["kyu"] },
      { kana: "キョ", romaji: ["kyo"] },
    ],
  },
  {
    id: "sha",
    label: "sha",
    category: "combo",
    hiragana: [
      { kana: "しゃ", romaji: ["sha", "sya"] },
      { kana: "しゅ", romaji: ["shu", "syu"] },
      { kana: "しょ", romaji: ["sho", "syo"] },
    ],
    katakana: [
      { kana: "シャ", romaji: ["sha", "sya"] },
      { kana: "シュ", romaji: ["shu", "syu"] },
      { kana: "ショ", romaji: ["sho", "syo"] },
    ],
  },
  {
    id: "cha",
    label: "cha",
    category: "combo",
    hiragana: [
      { kana: "ちゃ", romaji: ["cha", "tya", "cya"] },
      { kana: "ちゅ", romaji: ["chu", "tyu", "cyu"] },
      { kana: "ちょ", romaji: ["cho", "tyo", "cyo"] },
    ],
    katakana: [
      { kana: "チャ", romaji: ["cha", "tya", "cya"] },
      { kana: "チュ", romaji: ["chu", "tyu", "cyu"] },
      { kana: "チョ", romaji: ["cho", "tyo", "cyo"] },
    ],
  },
  {
    id: "nya",
    label: "nya",
    category: "combo",
    hiragana: [
      { kana: "にゃ", romaji: ["nya"] },
      { kana: "にゅ", romaji: ["nyu"] },
      { kana: "にょ", romaji: ["nyo"] },
    ],
    katakana: [
      { kana: "ニャ", romaji: ["nya"] },
      { kana: "ニュ", romaji: ["nyu"] },
      { kana: "ニョ", romaji: ["nyo"] },
    ],
  },
  {
    id: "hya",
    label: "hya",
    category: "combo",
    hiragana: [
      { kana: "ひゃ", romaji: ["hya"] },
      { kana: "ひゅ", romaji: ["hyu"] },
      { kana: "ひょ", romaji: ["hyo"] },
    ],
    katakana: [
      { kana: "ヒャ", romaji: ["hya"] },
      { kana: "ヒュ", romaji: ["hyu"] },
      { kana: "ヒョ", romaji: ["hyo"] },
    ],
  },
  {
    id: "mya",
    label: "mya",
    category: "combo",
    hiragana: [
      { kana: "みゃ", romaji: ["mya"] },
      { kana: "みゅ", romaji: ["myu"] },
      { kana: "みょ", romaji: ["myo"] },
    ],
    katakana: [
      { kana: "ミャ", romaji: ["mya"] },
      { kana: "ミュ", romaji: ["myu"] },
      { kana: "ミョ", romaji: ["myo"] },
    ],
  },
  {
    id: "rya",
    label: "rya",
    category: "combo",
    hiragana: [
      { kana: "りゃ", romaji: ["rya"] },
      { kana: "りゅ", romaji: ["ryu"] },
      { kana: "りょ", romaji: ["ryo"] },
    ],
    katakana: [
      { kana: "リャ", romaji: ["rya"] },
      { kana: "リュ", romaji: ["ryu"] },
      { kana: "リョ", romaji: ["ryo"] },
    ],
  },
  {
    id: "gya",
    label: "gya",
    category: "combo",
    hiragana: [
      { kana: "ぎゃ", romaji: ["gya"] },
      { kana: "ぎゅ", romaji: ["gyu"] },
      { kana: "ぎょ", romaji: ["gyo"] },
    ],
    katakana: [
      { kana: "ギャ", romaji: ["gya"] },
      { kana: "ギュ", romaji: ["gyu"] },
      { kana: "ギョ", romaji: ["gyo"] },
    ],
  },
  {
    id: "ja",
    label: "ja",
    category: "combo",
    hiragana: [
      { kana: "じゃ", romaji: ["ja", "jya", "zya"] },
      { kana: "じゅ", romaji: ["ju", "jyu", "zyu"] },
      { kana: "じょ", romaji: ["jo", "jyo", "zyo"] },
    ],
    katakana: [
      { kana: "ジャ", romaji: ["ja", "jya", "zya"] },
      { kana: "ジュ", romaji: ["ju", "jyu", "zyu"] },
      { kana: "ジョ", romaji: ["jo", "jyo", "zyo"] },
    ],
  },
  {
    id: "bya",
    label: "bya",
    category: "combo",
    hiragana: [
      { kana: "びゃ", romaji: ["bya"] },
      { kana: "びゅ", romaji: ["byu"] },
      { kana: "びょ", romaji: ["byo"] },
    ],
    katakana: [
      { kana: "ビャ", romaji: ["bya"] },
      { kana: "ビュ", romaji: ["byu"] },
      { kana: "ビョ", romaji: ["byo"] },
    ],
  },
  {
    id: "pya",
    label: "pya",
    category: "combo",
    hiragana: [
      { kana: "ぴゃ", romaji: ["pya"] },
      { kana: "ぴゅ", romaji: ["pyu"] },
      { kana: "ぴょ", romaji: ["pyo"] },
    ],
    katakana: [
      { kana: "ピャ", romaji: ["pya"] },
      { kana: "ピュ", romaji: ["pyu"] },
      { kana: "ピョ", romaji: ["pyo"] },
    ],
  },
];

export const BASIC_ROW_IDS = KANA_ROWS.filter((r) => r.category === "basic").map((r) => r.id);
export const DAKUTEN_ROW_IDS = KANA_ROWS.filter((r) => r.category === "dakuten").map((r) => r.id);
export const COMBO_ROW_IDS = KANA_ROWS.filter((r) => r.category === "combo").map((r) => r.id);
export const ALL_ROW_IDS = KANA_ROWS.map((r) => r.id);

export const KANA_FONT_FAMILIES: Record<KanaFontVariant, string> = {
  sans: `"Noto Sans JP", "Yu Gothic UI", "Meiryo", sans-serif`,
  mincho: `"Yu Mincho", "Hiragino Mincho ProN", "Noto Serif JP", Georgia, serif`,
  rounded: `"BIZ UDPGothic", "Hiragino Maru Gothic ProN", "Meiryo", "Noto Sans JP", sans-serif`,
};

export function buildKanaPool(script: KanaScript, rowIds: Iterable<string>): KanaItem[] {
  const selected = new Set(rowIds);
  const out: KanaItem[] = [];
  for (const row of KANA_ROWS) {
    if (!selected.has(row.id)) continue;
    if (script === "hiragana" || script === "mixed") {
      for (const g of row.hiragana) {
        out.push({
          id: `h:${g.kana}`,
          kana: g.kana,
          script: "hiragana",
          rowId: row.id,
          category: row.category,
          romaji: g.romaji,
          displayRomaji: g.romaji[0],
        });
      }
    }
    if (script === "katakana" || script === "mixed") {
      for (const g of row.katakana) {
        out.push({
          id: `k:${g.kana}`,
          kana: g.kana,
          script: "katakana",
          rowId: row.id,
          category: row.category,
          romaji: g.romaji,
          displayRomaji: g.romaji[0],
        });
      }
    }
  }
  return out;
}

export type KanaInputEval = "empty" | "prefix" | "match" | "wrong";

/**
 * Evaluate a user's current romaji buffer against all accepted romaji variants
 * for a kana character. Prevents false error shakes on valid multi-letter prefixes
 * like `sh`, `ch`, `ts`, `ky`, `jy`, etc.
 */
export function evaluateKanaInput(raw: string, acceptedRomaji: string[]): KanaInputEval {
  const norm = raw.trim().toLowerCase();
  if (!norm) return "empty";
  if (acceptedRomaji.includes(norm)) return "match";
  if (acceptedRomaji.some((r) => r.startsWith(norm))) return "prefix";
  return "wrong";
}

function sameIdSet(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false;
  const sa = new Set(a);
  return b.every((x) => sa.has(x));
}

export function computeKanaPresetKey(script: KanaScript, rowIds: Iterable<string>): string {
  const uniq = Array.from(new Set(rowIds)).filter((id) => ALL_ROW_IDS.includes(id));
  if (sameIdSet(uniq, BASIC_ROW_IDS)) return `${script}:basic`;
  if (sameIdSet(uniq, [...BASIC_ROW_IDS, ...DAKUTEN_ROW_IDS])) return `${script}:basic+dakuten`;
  if (sameIdSet(uniq, ALL_ROW_IDS)) return `${script}:all`;
  if (sameIdSet(uniq, DAKUTEN_ROW_IDS)) return `${script}:dakuten`;
  if (sameIdSet(uniq, COMBO_ROW_IDS)) return `${script}:combo`;
  const ordered = ALL_ROW_IDS.filter((id) => uniq.includes(id));
  return `${script}:custom:${ordered.join(",")}`;
}

export function describePresetKey(presetKey: string): string {
  const [scriptRaw, kind, rest] = presetKey.split(":");
  const scriptLabel =
    scriptRaw === "hiragana"
      ? "Hiragana"
      : scriptRaw === "katakana"
        ? "Katakana"
        : scriptRaw === "mixed"
          ? "Mixed Kana"
          : scriptRaw === "vocab"
            ? "My Anime Vocab"
            : scriptRaw;
  if (kind === "basic") return `${scriptLabel} · All Basic`;
  if (kind === "basic+dakuten") return `${scriptLabel} · Basic + Dakuten`;
  if (kind === "all") return `${scriptLabel} · Full Set`;
  if (kind === "dakuten") return `${scriptLabel} · Dakuten`;
  if (kind === "combo") return `${scriptLabel} · Combos`;
  if (kind === "custom" && rest) {
    const count = rest.split(",").filter(Boolean).length;
    return `${scriptLabel} · Custom (${count} ${count === 1 ? "row" : "rows"})`;
  }
  return presetKey;
}

export function calculateKanaScore(params: {
  correct: number;
  wrong: number;
  revealed: number;
  durationMs: number;
  bestStreak: number;
}): number {
  const { correct, wrong, revealed, durationMs, bestStreak } = params;
  if (correct <= 0) return 0;
  const avgMs = durationMs / correct;
  const basePoints = correct * 100;
  const speedPerItem = Math.max(0, Math.round((2400 - Math.min(2400, avgMs)) / 20));
  const speedBonus = speedPerItem * correct;
  const streakBonus = bestStreak * 25;
  const penalty = wrong * 35 + revealed * 75;
  return Math.max(0, Math.round(basePoints + speedBonus + streakBonus - penalty));
}

export function shuffleKana<T>(items: T[]): T[] {
  const arr = [...items];
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [arr[i], arr[j]] = [arr[j], arr[i]];
  }
  return arr;
}
