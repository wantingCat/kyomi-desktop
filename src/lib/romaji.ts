/**
 * Lightweight Romaji → Hiragana converter for the Global Quick Dictionary Popup.
 *
 * Only activates when the query contains ASCII Latin letters and no Japanese
 * characters, so Windows Japanese IME input (hiragana, katakana, kanji) passes
 * through completely untouched.
 */

const RE_JAPANESE = /[\u3040-\u309F\u30A0-\u30FF\u4E00-\u9FFF\u3400-\u4DBF]/;
const RE_ASCII_ALPHA = /[a-zA-Z]/;

const TABLE: Record<string, string> = {
  // 4-char
  ltsu: "っ",
  xtsu: "っ",

  // 3-char combinations
  sha: "しゃ",
  shi: "し",
  shu: "しゅ",
  she: "しぇ",
  sho: "しょ",
  cha: "ちゃ",
  chi: "ち",
  chu: "ちゅ",
  che: "ちぇ",
  cho: "ちょ",
  tsu: "つ",
  kya: "きゃ",
  kyi: "きぃ",
  kyu: "きゅ",
  kye: "きぇ",
  kyo: "きょ",
  gya: "ぎゃ",
  gyi: "ぎぃ",
  gyu: "ぎゅ",
  gye: "ぎぇ",
  gyo: "ぎょ",
  sya: "しゃ",
  syi: "しぃ",
  syu: "しゅ",
  sye: "しぇ",
  syo: "しょ",
  zya: "じゃ",
  zyi: "じぃ",
  zyu: "じゅ",
  zye: "じぇ",
  zyo: "じょ",
  jya: "じゃ",
  jyi: "じぃ",
  jyu: "じゅ",
  jye: "じぇ",
  jyo: "じょ",
  tya: "ちゃ",
  tyi: "ちぃ",
  tyu: "ちゅ",
  tye: "ちぇ",
  tyo: "ちょ",
  cya: "ちゃ",
  cyi: "ちぃ",
  cyu: "ちゅ",
  cye: "ちぇ",
  cyo: "ちょ",
  dya: "ぢゃ",
  dyi: "ぢぃ",
  dyu: "ぢゅ",
  dye: "ぢぇ",
  dyo: "ぢょ",
  nya: "にゃ",
  nyi: "にぃ",
  nyu: "にゅ",
  nye: "にぇ",
  nyo: "にょ",
  hya: "ひゃ",
  hyi: "ひぃ",
  hyu: "ひゅ",
  hye: "ひぇ",
  hyo: "ひょ",
  bya: "びゃ",
  byi: "びぃ",
  byu: "びゅ",
  bye: "びぇ",
  byo: "びょ",
  pya: "ぴゃ",
  pyi: "ぴぃ",
  pyu: "ぴゅ",
  pye: "ぴぇ",
  pyo: "ぴょ",
  mya: "みゃ",
  myi: "みぃ",
  myu: "みゅ",
  mye: "みぇ",
  myo: "みょ",
  rya: "りゃ",
  ryi: "りぃ",
  ryu: "りゅ",
  rye: "りぇ",
  ryo: "りょ",
  lya: "ゃ",
  lyu: "ゅ",
  lyo: "ょ",
  xya: "ゃ",
  xyu: "ゅ",
  xyo: "ょ",
  ltu: "っ",
  xtu: "っ",
  lwa: "ゎ",
  xwa: "ゎ",
  tha: "てゃ",
  thi: "てぃ",
  thu: "てゅ",
  the: "てぇ",
  tho: "てょ",
  dha: "でゃ",
  dhi: "でぃ",
  dhu: "でゅ",
  dhe: "でぇ",
  dho: "でょ",
  fya: "ふゃ",
  fyu: "ふゅ",
  fyo: "ふょ",
  vya: "ゔゃ",
  vyu: "ゔゅ",
  vyo: "ゔょ",

  // 2-char kana
  ka: "か",
  ki: "き",
  ku: "く",
  ke: "け",
  ko: "こ",
  ga: "が",
  gi: "ぎ",
  gu: "ぐ",
  ge: "げ",
  go: "ご",
  sa: "さ",
  si: "し",
  su: "す",
  se: "せ",
  so: "そ",
  za: "ざ",
  zi: "じ",
  zu: "ず",
  ze: "ぜ",
  zo: "ぞ",
  ja: "じゃ",
  ji: "じ",
  ju: "じゅ",
  je: "じぇ",
  jo: "じょ",
  ta: "た",
  ti: "ち",
  tu: "つ",
  te: "て",
  to: "と",
  da: "だ",
  di: "ぢ",
  du: "づ",
  de: "で",
  do: "ど",
  na: "な",
  ni: "に",
  nu: "ぬ",
  ne: "ね",
  no: "の",
  ha: "は",
  hi: "ひ",
  hu: "ふ",
  he: "へ",
  ho: "ほ",
  fa: "ふぁ",
  fi: "ふぃ",
  fu: "ふ",
  fe: "ふぇ",
  fo: "ふぉ",
  ba: "ば",
  bi: "び",
  bu: "ぶ",
  be: "べ",
  bo: "ぼ",
  pa: "ぱ",
  pi: "ぴ",
  pu: "ぷ",
  pe: "ぺ",
  po: "ぽ",
  ma: "ま",
  mi: "み",
  mu: "む",
  me: "め",
  mo: "も",
  ya: "や",
  yu: "ゆ",
  yo: "よ",
  ra: "ら",
  ri: "り",
  ru: "る",
  re: "れ",
  ro: "ろ",
  wa: "わ",
  wi: "うぃ",
  we: "うぇ",
  wo: "を",
  va: "ゔぁ",
  vi: "ゔぃ",
  vu: "ゔ",
  ve: "ゔぇ",
  vo: "ゔぉ",
  la: "ぁ",
  li: "ぃ",
  lu: "ぅ",
  le: "ぇ",
  lo: "ぉ",
  xa: "ぁ",
  xi: "ぃ",
  xu: "ぅ",
  xe: "ぇ",
  xo: "ぉ",
  "n'": "ん",

  // 1-char vowels & long mark
  a: "あ",
  i: "い",
  u: "う",
  e: "え",
  o: "お",
  "-": "ー",
};

const VOWELS = new Set(["a", "i", "u", "e", "o"]);

export function hasJapanese(input: string): boolean {
  return RE_JAPANESE.test(input);
}

export function shouldConvertRomaji(input: string): boolean {
  const trimmed = input.trim();
  return trimmed.length > 0 && !hasJapanese(trimmed) && RE_ASCII_ALPHA.test(trimmed);
}

/**
 * Convert an ASCII Romaji string into Hiragana for dictionary lookup.
 * Leaves non-romaji / Japanese text untouched.
 */
export function romajiToHiragana(input: string): string {
  if (!shouldConvertRomaji(input)) return input;
  const s = input.trim().toLowerCase();
  let out = "";
  let i = 0;

  while (i < s.length) {
    // Handle `nn`: before a vowel or `y` (`minna` -> `みんな`, `konnichiha` -> `こんにちは`),
    // only the first `n` becomes `ん` so the second `n` forms `na/ni/nu/ne/no/ny-`.
    if (s.startsWith("nn", i)) {
      out += "ん";
      const after = i + 2 < s.length ? s[i + 2] : "";
      i += after && (VOWELS.has(after) || after === "y") ? 1 : 2;
      continue;
    }

    // Handle `tch` (e.g. `matcha` -> `まっちゃ`)
    if (s.startsWith("tch", i)) {
      out += "っ";
      i += 1;
      continue;
    }

    // Handle doubled consonants (sokuon `っ`), except `nn` (which is `ん`)
    if (
      i + 1 < s.length &&
      s[i] === s[i + 1] &&
      s[i] >= "a" &&
      s[i] <= "z" &&
      !VOWELS.has(s[i]) &&
      s[i] !== "n"
    ) {
      out += "っ";
      i += 1;
      continue;
    }

    // Try longest match first (4 → 3 → 2 → 1)
    let matched = false;
    for (let len = 4; len >= 1; len--) {
      if (i + len > s.length) continue;
      const chunk = s.slice(i, i + len);
      const kana = TABLE[chunk];
      if (kana) {
        out += kana;
        i += len;
        matched = true;
        break;
      }
    }
    if (matched) continue;

    // Handle single `n` before non-vowel/non-y or at end of query (`nihon` -> `にほん`, `benkyou` -> `べんきょう`)
    if (s[i] === "n") {
      const next = i + 1 < s.length ? s[i + 1] : "";
      if (!next || (!VOWELS.has(next) && next !== "y")) {
        out += "ん";
        i += 1;
        continue;
      }
    }

    // Skip spaces between romaji words cleanly or preserve unknown characters
    if (s[i] === " " || s[i] === "'") {
      i += 1;
      continue;
    }

    out += s[i];
    i += 1;
  }

  return out;
}
