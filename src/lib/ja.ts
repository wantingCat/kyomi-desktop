import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { api } from "./api";

/**
 * Japanese accent layer (日本語アクセント) & pitch-accent / TTS utilities for Kyomi's Tokyo Night UI.
 */

export const JA = {
  brandMark: "興味",
  pages: {
    home: { ja: "興味", en: "Home" },
    series: { ja: "シリーズ", en: "Series" },
    movies: { ja: "劇場版", en: "Movies" },
    myList: { ja: "マイリスト", en: "My List" },
    discover: { ja: "発見", en: "Discover" },
    calendar: { ja: "放送", en: "Calendar" },
    immersion: { ja: "没入", en: "Immersion" },
    stats: { ja: "統計", en: "Stats" },
    study: { ja: "学習", en: "Study" },
    review: { ja: "確認", en: "Review" },
    settings: { ja: "設定", en: "Settings" },
  },
  rows: {
    continueWatching: "続きから",
    newEpisodes: "新エピソード",
    recentlyAdded: "新着",
    top10: "ランキング",
    trending: "人気",
    myList: "マイリスト",
    library: "ライブラリ",
    episodes: "エピソード",
    characters: "キャラクター",
    staff: "スタッフ",
    related: "関連作品",
    upNext: "次はこちら",
    spotlight: "注目",
  },
  placeholders: {
    search: "作品を検索…",
    calendarFilter: "番組を絞り込む…",
    libraryFilter: "ライブラリを絞り込む…",
    discover: "アニメを探す…",
  },
  states: {
    loading: "読み込み中…",
    empty: "まだ何もありません",
    done: "完了",
    error: "エラー",
    notice: "お知らせ",
    warning: "注意",
    today: "今日",
    next: "次回",
    nowPlaying: "再生中",
    downloading: "取得中",
    mobileSync: "転送中",
  },
  stats: {
    today: "今日",
    week: "今週",
    month: "今月",
    total: "合計",
    streak: "連続",
    words: "単語",
    lookups: "検索",
    hours: "時間",
    correct: "正解",
    again: "もう一度",
  },
  settings: {
    playback: "再生",
    subtitles: "字幕・辞書",
    library: "ライブラリ",
    downloader: "取得",
    sync: "連携",
    backup: "保存・診断",
    appearance: "外観",
    notifications: "通知",
    about: "情報",
    japaneseAccents: "日本語アクセント",
  },
} as const;

const WEEKDAY_SHORT = ["日", "月", "火", "水", "木", "金", "土"] as const;
const WEEKDAY_EN_SHORT = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"] as const;

export function jaWeekday(day: number): string {
  return WEEKDAY_SHORT[((day % 7) + 7) % 7];
}

export function jaWeekdayLong(day: number): string {
  return `${jaWeekday(day)}曜日`;
}

export function enWeekdayShort(day: number): string {
  return WEEKDAY_EN_SHORT[((day % 7) + 7) % 7];
}

export function jaDate(d: Date): string {
  return `${d.getMonth() + 1}月${d.getDate()}日`;
}

export function jaTime(d: Date): string {
  const h = String(d.getHours()).padStart(2, "0");
  const m = String(d.getMinutes()).padStart(2, "0");
  return `${h}:${m}`;
}

export function jaEpisode(n: number | string | null | undefined): string {
  if (n === null || n === undefined || n === "") return "";
  const num = typeof n === "string" ? Number(n) : n;
  return Number.isFinite(num) ? `第${num}話` : String(n);
}

export function jaEpisodeCount(n: number | null | undefined): string {
  return n ? `全${n}話` : "";
}

export function jaRemaining(seconds: number | null | undefined): string {
  if (!seconds || seconds <= 0) return "";
  const mins = Math.max(1, Math.round(seconds / 60));
  if (mins >= 60) {
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    return m ? `残り${h}時間${m}分` : `残り${h}時間`;
  }
  return `残り${mins}分`;
}

export function jaCour(n: number): string {
  return `第${n}期`;
}

const SEASONS: Record<string, string> = {
  WINTER: "冬",
  SPRING: "春",
  SUMMER: "夏",
  FALL: "秋",
};

export function jaSeason(season: string | null | undefined, year?: number | null): string {
  const s = season ? SEASONS[season.toUpperCase()] ?? "" : "";
  if (s && year) return `${s} ${year}`;
  if (s) return s;
  return year ? `${year}年` : "";
}

const FORMATS: Record<string, string> = {
  TV: "TV",
  TV_SHORT: "ショート",
  MOVIE: "劇場版",
  SPECIAL: "特別編",
  OVA: "OVA",
  ONA: "ONA",
  MUSIC: "MV",
};

export function jaFormat(format: string | null | undefined): string {
  if (!format) return "";
  return FORMATS[format.toUpperCase()] ?? format;
}

const STATUSES: Record<string, string> = {
  RELEASING: "放送中",
  FINISHED: "完結",
  NOT_YET_RELEASED: "未放送",
  CANCELLED: "中止",
  HIATUS: "休止",
};

export function jaStatus(status: string | null | undefined): string {
  if (!status) return "";
  return STATUSES[status.toUpperCase()] ?? "";
}

const WATCH_STATUSES: Record<string, string> = {
  watching: "視聴中",
  current: "視聴中",
  planning: "予定",
  completed: "視聴済み",
  paused: "一時停止",
  dropped: "中断",
  repeating: "再視聴",
  all: "すべて",
};

export function jaWatchStatus(key: string | null | undefined): string {
  if (!key) return "";
  return WATCH_STATUSES[key.toLowerCase()] ?? "";
}

const GENRES: Record<string, string> = {
  Action: "アクション",
  Adventure: "冒険",
  Comedy: "コメディ",
  Drama: "ドラマ",
  Ecchi: "エッチ",
  Fantasy: "ファンタジー",
  Horror: "ホラー",
  "Mahou Shoujo": "魔法少女",
  Mecha: "メカ",
  Music: "音楽",
  Mystery: "ミステリー",
  Psychological: "サイコ",
  Romance: "恋愛",
  "Sci-Fi": "SF",
  "Slice of Life": "日常",
  Sports: "スポーツ",
  Supernatural: "超自然",
  Thriller: "スリラー",
  Hentai: "成人向け",
};

export function jaGenre(genre: string | null | undefined): string {
  if (!genre) return "";
  return GENRES[genre] ?? "";
}

export function jaStreak(days: number): string {
  return `${days}日連続`;
}

export function jaDuration(seconds: number): string {
  const mins = Math.round(seconds / 60);
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  if (h && m) return `${h}時間${m}分`;
  if (h) return `${h}時間`;
  return `${m}分`;
}

const SMALL_YOTACIZED_KANA = new Set([
  "ゃ", "ゅ", "ょ", "ぁ", "ぃ", "ぅ", "ぇ", "ぉ", "ゎ",
  "ャ", "ュ", "ョ", "ァ", "ィ", "ゥ", "ェ", "ォ", "ヮ",
]);

export function splitMoras(reading: string): string[] {
  const chars = Array.from(reading);
  const out: string[] = [];
  for (let i = 0; i < chars.length; i++) {
    if (i + 1 < chars.length && SMALL_YOTACIZED_KANA.has(chars[i + 1])) {
      out.push(chars[i] + chars[i + 1]);
      i++;
    } else {
      out.push(chars[i]);
    }
  }
  return out;
}

export function isMoraHigh(moraIndex: number, downstep: number): boolean {
  if (downstep === 0) return moraIndex > 0;
  if (downstep === 1) return moraIndex === 0;
  return moraIndex > 0 && moraIndex < downstep;
}

const HAS_JAPANESE_RE = /[\u3040-\u30FF\u4E00-\u9FFF]/;

/**
 * Returns true if the text contains at least one Japanese kana or kanji character.
 */
export function hasJapaneseChars(text: string | null | undefined): boolean {
  return !!text && HAS_JAPANESE_RE.test(text);
}

/**
 * Picks the best Japanese title (containing kana/kanji) for vertical tategaki display:
 * prefers `titleNative`, falls back to the first Japanese entry in `synonyms`, and
 * returns `null` when a show only has Latin/English titles (e.g. "WIND BREAKER").
 */
export function japaneseTitle(
  titleNative: string | null | undefined,
  synonyms?: readonly string[] | null,
): string | null {
  if (hasJapaneseChars(titleNative)) return titleNative!.trim();
  if (synonyms) {
    for (const syn of synonyms) {
      if (hasJapaneseChars(syn)) return syn.trim();
    }
  }
  return null;
}

let activeAudioEl: HTMLAudioElement | null = null;
let speakSeq = 0;

function fallbackSpeechSynthesis(text: string): void {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
  try {
    window.speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance(text);
    u.lang = "ja-JP";
    u.rate = 0.95;
    window.speechSynthesis.speak(u);
  } catch {
    // ignore
  }
}

/**
 * Play Japanese pronunciation using Kyomi's cached native/neural audio backend
 * (`$APPDATA/audio_cache/`), falling back to Web Speech only when offline & uncached.
 */
export function speakJapanese(text: string, e?: Event, reading?: string | null): void {
  e?.stopPropagation();
  const clean = text.trim();
  if (!clean || typeof window === "undefined") return;

  const seq = ++speakSeq;
  if (activeAudioEl) {
    try {
      activeAudioEl.pause();
      activeAudioEl.currentTime = 0;
    } catch {
      // ignore
    }
    activeAudioEl = null;
  }

  if (!isTauri()) {
    fallbackSpeechSynthesis(reading?.trim() || clean);
    return;
  }

  void api
    .getJapaneseAudio(clean, reading ?? null)
    .then((res) => {
      if (seq !== speakSeq) return;
      const src = convertFileSrc(res.path);
      const audio = new Audio(src);
      activeAudioEl = audio;
      audio.play().catch(() => {
        if (seq === speakSeq) fallbackSpeechSynthesis(reading?.trim() || clean);
      });
    })
    .catch(() => {
      if (seq === speakSeq) fallbackSpeechSynthesis(reading?.trim() || clean);
    });
}
