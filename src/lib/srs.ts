/**
 * Pure SRS & Self-Test deck helpers for Kyomi Study Hub.
 *
 * Implements the 3-button Zero-Config SRS ladder (`1d -> 3d -> 7d -> 14d -> 30d`),
 * the 10-minute-or-end-of-session `Again` re-queue scheduler, Animecards Vocab vs.
 * Sentence card metadata, and flexible Romaji/Hiragana/Katakana reading validation.
 */

import type { ImmersionWordItem } from "./api";
import { romajiToHiragana, shouldConvertRomaji } from "./romaji";

export type StudyCardStyle = "vocab" | "sentence";
export type StudyAnswerMode = "flashcard" | "type";
export type StudyDeckPreset = "due" | "leeches" | "recent" | "show" | "custom";

export const CARD_STYLE_DESCRIPTIONS: Record<
  StudyCardStyle,
  { label: string; badge?: string; summary: string; tooltip: string }
> = {
  vocab: {
    label: "Vocab Card",
    badge: "Recommended",
    summary: "Target word on front; sentence, audio & screenshot on back",
    tooltip:
      "Gold-standard Animecards Vocab format: shows only the target word on the front so you learn to recognize it anywhere, not just inside one anime line. The episode sentence, dialogue audio, and screenshot appear on the back (press H for a sentence hint).",
  },
  sentence: {
    label: "Sentence Card",
    summary: "Highlighted anime sentence on front; breakdown on back",
    tooltip:
      "Gold-standard Animecards Sentence format: shows the full anime sentence on the front with the target word highlighted. Uses context to help jog your memory — great for beginners or words with multiple meanings. Falls back to the word if no sentence is saved.",
  },
};

export const AGAIN_DELAY_MS = 10 * 60 * 1000;

export function katakanaToHiragana(input: string): string {
  let out = "";
  for (const ch of input) {
    const code = ch.charCodeAt(0);
    if (code >= 0x30a1 && code <= 0x30f6) {
      out += String.fromCharCode(code - 0x60);
    } else {
      out += ch;
    }
  }
  return out;
}

export function normalizeReadingInput(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) return "";
  const converted = shouldConvertRomaji(trimmed) ? romajiToHiragana(trimmed) : trimmed;
  return katakanaToHiragana(converted).replace(/[\s・\-ー、。・「」『』()（）]/g, "");
}

export function isReadingAnswerCorrect(
  rawInput: string,
  word: Pick<ImmersionWordItem, "expression" | "reading">,
): boolean {
  const userNorm = normalizeReadingInput(rawInput);
  if (!userNorm) return false;
  const targets = new Set<string>();
  const readNorm = normalizeReadingInput(word.reading || "");
  const exprNorm = normalizeReadingInput(word.expression || "");
  if (readNorm) targets.add(readNorm);
  // If word is pure kana (reading == expression or empty reading), expression is also valid
  if (!readNorm && exprNorm) targets.add(exprNorm);
  if (exprNorm && exprNorm === readNorm) targets.add(exprNorm);
  return targets.has(userNorm);
}

/** Preview label shown under the `Good` button (matches Rust `compute_next_srs`). */
export function nextGoodIntervalLabel(srsReps: number, srsIntervalDays: number): string {
  const nextReps = Math.max(1, srsReps + 1);
  let days: number;
  switch (nextReps) {
    case 1:
      days = 1;
      break;
    case 2:
      days = 3;
      break;
    case 3:
      days = 7;
      break;
    case 4:
      days = 14;
      break;
    case 5:
      days = 30;
      break;
    default:
      days = Math.min(90, Math.max(30, Math.round(Math.max(30, srsIntervalDays) * 2)));
      break;
  }
  return `${days}d`;
}

export function buildStudyDeck(
  words: ImmersionWordItem[],
  opts: {
    preset: StudyDeckPreset;
    includeAnkiMined: boolean;
    showAnilistId?: number | null;
    customIds?: Set<number> | null;
    limit: number | null;
    nowSec?: number;
  },
): { deck: ImmersionWordItem[]; skippedAnkiCount: number } {
  const nowSec = opts.nowSec ?? Math.floor(Date.now() / 1000);
  let skippedAnkiCount = 0;

  let candidates = words.filter((w) => {
    if (opts.preset === "custom") {
      return opts.customIds ? opts.customIds.has(w.id) : true;
    }
    return w.status === "learning";
  });

  if (opts.preset === "due") {
    candidates = candidates.filter((w) => w.nextReviewAt === null || w.nextReviewAt <= nowSec);
  } else if (opts.preset === "leeches") {
    candidates = candidates.filter((w) => w.lookupCount >= 2);
  } else if (opts.preset === "show" && opts.showAnilistId) {
    candidates = candidates.filter((w) =>
      w.contexts.some((c) => c.anilistId === opts.showAnilistId),
    );
  }

  if (!opts.includeAnkiMined && opts.preset !== "custom") {
    const filtered: ImmersionWordItem[] = [];
    for (const w of candidates) {
      if (w.ankiNoteId !== null) {
        skippedAnkiCount++;
      } else {
        filtered.push(w);
      }
    }
    candidates = filtered;
  }

  const sorted = [...candidates];
  if (opts.preset === "due") {
    sorted.sort((a, b) => {
      // Previously reviewed overdue cards first, then repeat lookups, then most recent
      const aRev = a.nextReviewAt !== null ? 0 : 1;
      const bRev = b.nextReviewAt !== null ? 0 : 1;
      if (aRev !== bRev) return aRev - bRev;
      if (aRev === 0 && a.nextReviewAt !== b.nextReviewAt) {
        return (a.nextReviewAt ?? 0) - (b.nextReviewAt ?? 0);
      }
      return b.lookupCount - a.lookupCount || b.lastSeenAt - a.lastSeenAt;
    });
  } else if (opts.preset === "leeches") {
    sorted.sort((a, b) => b.lookupCount - a.lookupCount || b.lastSeenAt - a.lastSeenAt);
  } else if (opts.preset === "recent" || opts.preset === "show") {
    sorted.sort((a, b) => b.lastSeenAt - a.lastSeenAt || b.lookupCount - a.lookupCount);
  }

  const deck = opts.limit && opts.limit > 0 ? sorted.slice(0, opts.limit) : sorted;
  return { deck, skippedAnkiCount };
}

export interface SessionCard {
  word: ImmersionWordItem;
  requeuedUntilMs: number | null;
  againCount: number;
}

export function createSessionQueue(words: ImmersionWordItem[]): SessionCard[] {
  return words.map((word) => ({ word, requeuedUntilMs: null, againCount: 0 }));
}

/**
 * Pick the next card from the active study queue:
 * 1. First card that is ready (`requeuedUntilMs === null` or `requeuedUntilMs <= nowMs`).
 * 2. If only `Again` cooldown cards remain, we've hit end-of-session — immediately surface the
 *    earliest re-queued card (10 minutes OR end of session, whichever comes first).
 */
export function popNextSessionCard(
  queue: SessionCard[],
  nowMs: number,
): { card: SessionCard | null; remaining: SessionCard[] } {
  if (queue.length === 0) return { card: null, remaining: [] };
  const readyIdx = queue.findIndex(
    (c) => c.requeuedUntilMs === null || c.requeuedUntilMs <= nowMs,
  );
  if (readyIdx >= 0) {
    const card = queue[readyIdx];
    const remaining = [...queue.slice(0, readyIdx), ...queue.slice(readyIdx + 1)];
    return { card, remaining };
  }
  // End of session reached: pull the earliest `Again` card immediately
  let earliestIdx = 0;
  for (let i = 1; i < queue.length; i++) {
    if ((queue[i].requeuedUntilMs ?? 0) < (queue[earliestIdx].requeuedUntilMs ?? 0)) {
      earliestIdx = i;
    }
  }
  const card = queue[earliestIdx];
  const remaining = [...queue.slice(0, earliestIdx), ...queue.slice(earliestIdx + 1)];
  return { card, remaining };
}

export function requeueAgainCard(
  remaining: SessionCard[],
  card: SessionCard,
  nowMs: number,
  delayMs = AGAIN_DELAY_MS,
): SessionCard[] {
  return [
    ...remaining,
    {
      word: card.word,
      requeuedUntilMs: nowMs + delayMs,
      againCount: card.againCount + 1,
    },
  ];
}
