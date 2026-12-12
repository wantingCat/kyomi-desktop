import { describe, expect, it } from "vitest";
import type { ImmersionWordItem } from "../api";
import {
  AGAIN_DELAY_MS,
  buildStudyDeck,
  createSessionQueue,
  isReadingAnswerCorrect,
  katakanaToHiragana,
  nextGoodIntervalLabel,
  popNextSessionCard,
  requeueAgainCard,
} from "../srs";

function makeWord(partial: Partial<ImmersionWordItem> & { id: number; expression: string }): ImmersionWordItem {
  return {
    reading: partial.reading ?? partial.expression,
    matchedForms: [partial.expression],
    status: "learning",
    lookupCount: 1,
    firstSeenAt: 1000,
    lastSeenAt: 1000,
    furigana: [],
    glossaries: ["meaning"],
    pitches: [],
    frequencies: [],
    posTags: "",
    srsIntervalDays: 0,
    srsReps: 0,
    nextReviewAt: null,
    lastReviewedAt: null,
    ankiNoteId: null,
    ankiMinedAt: null,
    contexts: [],
    ...partial,
  };
}

describe("Study Self-Test SRS helpers", () => {
  it("normalizes romaji, hiragana, and katakana answers identically", () => {
    const word = { expression: "昼寝", reading: "ひるね" };
    expect(isReadingAnswerCorrect("hirune", word)).toBe(true);
    expect(isReadingAnswerCorrect("ひるね", word)).toBe(true);
    expect(isReadingAnswerCorrect("ヒルネ", word)).toBe(true);
    expect(isReadingAnswerCorrect("hirune ", word)).toBe(true);
    expect(isReadingAnswerCorrect("asane", word)).toBe(false);
    expect(katakanaToHiragana("アニメ")).toBe("あにめ");
  });

  it("computes the zero-config Good interval ladder labels", () => {
    expect(nextGoodIntervalLabel(0, 0)).toBe("1d");
    expect(nextGoodIntervalLabel(1, 1)).toBe("3d");
    expect(nextGoodIntervalLabel(2, 3)).toBe("7d");
    expect(nextGoodIntervalLabel(3, 7)).toBe("14d");
    expect(nextGoodIntervalLabel(4, 14)).toBe("30d");
    expect(nextGoodIntervalLabel(5, 30)).toBe("60d");
    expect(nextGoodIntervalLabel(6, 60)).toBe("90d");
  });

  it("skips Anki-mined words by default unless includeAnkiMined is enabled", () => {
    const words = [
      makeWord({ id: 1, expression: "魔法", reading: "まほう", lookupCount: 4 }),
      makeWord({ id: 2, expression: "冒険", reading: "ぼうけん", lookupCount: 6, ankiNoteId: 999 }),
      makeWord({ id: 3, expression: "勇者", reading: "ゆうしゃ", status: "known" }),
    ];

    const skipped = buildStudyDeck(words, {
      preset: "due",
      includeAnkiMined: false,
      limit: 20,
      nowSec: 5000,
    });
    expect(skipped.skippedAnkiCount).toBe(1);
    expect(skipped.deck.map((w) => w.id)).toEqual([1]);

    const included = buildStudyDeck(words, {
      preset: "due",
      includeAnkiMined: true,
      limit: 20,
      nowSec: 5000,
    });
    expect(included.skippedAnkiCount).toBe(0);
    expect(included.deck.map((w) => w.id)).toEqual([2, 1]);
  });

  it("re-queues Again cards for 10 minutes OR end of session, whichever comes first", () => {
    const w1 = makeWord({ id: 1, expression: "昼寝", reading: "ひるね" });
    const w2 = makeWord({ id: 2, expression: "魔法", reading: "まほう" });
    const t0 = 1_000_000;

    let queue = createSessionQueue([w1, w2]);
    // Draw w1, press Again
    const step1 = popNextSessionCard(queue, t0);
    expect(step1.card?.word.id).toBe(1);
    queue = requeueAgainCard(step1.remaining, step1.card!, t0, AGAIN_DELAY_MS);

    // 5 seconds later: w2 is ready, w1 is waiting on 10m timer -> draws w2
    const step2 = popNextSessionCard(queue, t0 + 5_000);
    expect(step2.card?.word.id).toBe(2);
    queue = step2.remaining;

    // Only w1 remains on cooldown (end of session reached!) -> surfaces w1 immediately
    const step3 = popNextSessionCard(queue, t0 + 10_000);
    expect(step3.card?.word.id).toBe(1);
    expect(step3.card?.againCount).toBe(1);
    expect(step3.remaining).toHaveLength(0);
  });

  it("surfaces Again card early once 10 minutes pass mid-session", () => {
    const w1 = makeWord({ id: 1, expression: "昼寝", reading: "ひるね" });
    const w2 = makeWord({ id: 2, expression: "魔法", reading: "まほう" });
    const w3 = makeWord({ id: 3, expression: "剣", reading: "けん" });
    const t0 = 1_000_000;

    let queue = createSessionQueue([w1, w2, w3]);
    const step1 = popNextSessionCard(queue, t0);
    queue = requeueAgainCard(step1.remaining, step1.card!, t0, AGAIN_DELAY_MS);

    // At t0 + 5m: w2 comes first (w1 still on cooldown)
    const step2 = popNextSessionCard(queue, t0 + 300_000);
    expect(step2.card?.word.id).toBe(2);
    queue = step2.remaining;

    // At t0 + 11m: w1 cooldown elapsed -> still valid ready card alongside w3
    const step3 = popNextSessionCard(queue, t0 + 660_000);
    expect(step3.card?.word.id).toBe(3);
    const step4 = popNextSessionCard(step3.remaining, t0 + 660_000);
    expect(step4.card?.word.id).toBe(1);
  });
});
