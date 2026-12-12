import { describe, expect, it } from "vitest";
import {
  ALL_ROW_IDS,
  BASIC_ROW_IDS,
  COMBO_ROW_IDS,
  DAKUTEN_ROW_IDS,
  buildKanaPool,
  calculateKanaScore,
  computeKanaPresetKey,
  describePresetKey,
  evaluateKanaInput,
} from "../kana";

describe("kana dataset", () => {
  it("has exact canonical kana counts for Basic (46), Dakuten (25), and Combos (33)", () => {
    expect(buildKanaPool("hiragana", BASIC_ROW_IDS)).toHaveLength(46);
    expect(buildKanaPool("katakana", BASIC_ROW_IDS)).toHaveLength(46);
    expect(buildKanaPool("hiragana", DAKUTEN_ROW_IDS)).toHaveLength(25);
    expect(buildKanaPool("katakana", DAKUTEN_ROW_IDS)).toHaveLength(25);
    expect(buildKanaPool("hiragana", COMBO_ROW_IDS)).toHaveLength(33);
    expect(buildKanaPool("katakana", COMBO_ROW_IDS)).toHaveLength(33);
    expect(buildKanaPool("hiragana", ALL_ROW_IDS)).toHaveLength(104);
    expect(buildKanaPool("mixed", ALL_ROW_IDS)).toHaveLength(208);
  });

  it("supports Hepburn and Kunrei-shiki variants without false prefix errors", () => {
    const shi = buildKanaPool("hiragana", ["sa"]).find((k) => k.kana === "し")!;
    expect(evaluateKanaInput("", shi.romaji)).toBe("empty");
    expect(evaluateKanaInput("s", shi.romaji)).toBe("prefix");
    expect(evaluateKanaInput("sh", shi.romaji)).toBe("prefix");
    expect(evaluateKanaInput("shi", shi.romaji)).toBe("match");
    expect(evaluateKanaInput("si", shi.romaji)).toBe("match");
    expect(evaluateKanaInput("sa", shi.romaji)).toBe("wrong");

    const tsu = buildKanaPool("katakana", ["ta"]).find((k) => k.kana === "ツ")!;
    expect(evaluateKanaInput("t", tsu.romaji)).toBe("prefix");
    expect(evaluateKanaInput("ts", tsu.romaji)).toBe("prefix");
    expect(evaluateKanaInput("tsu", tsu.romaji)).toBe("match");
    expect(evaluateKanaInput("tu", tsu.romaji)).toBe("match");
    expect(evaluateKanaInput("ti", tsu.romaji)).toBe("wrong");

    const ja = buildKanaPool("hiragana", ["ja"]).find((k) => k.kana === "じゃ")!;
    expect(evaluateKanaInput("j", ja.romaji)).toBe("prefix");
    expect(evaluateKanaInput("jy", ja.romaji)).toBe("prefix");
    expect(evaluateKanaInput("zy", ja.romaji)).toBe("prefix");
    expect(evaluateKanaInput("ja", ja.romaji)).toBe("match");
    expect(evaluateKanaInput("jya", ja.romaji)).toBe("match");
    expect(evaluateKanaInput("zya", ja.romaji)).toBe("match");

    const n = buildKanaPool("hiragana", ["wa"]).find((k) => k.kana === "ん")!;
    expect(evaluateKanaInput("n", n.romaji)).toBe("match");
    expect(evaluateKanaInput("nn", n.romaji)).toBe("match");
  });

  it("produces canonical preset keys and readable labels", () => {
    expect(computeKanaPresetKey("hiragana", BASIC_ROW_IDS)).toBe("hiragana:basic");
    expect(computeKanaPresetKey("mixed", [...BASIC_ROW_IDS, ...DAKUTEN_ROW_IDS])).toBe(
      "mixed:basic+dakuten"
    );
    expect(computeKanaPresetKey("katakana", ALL_ROW_IDS)).toBe("katakana:all");
    expect(computeKanaPresetKey("hiragana", ["sa", "a"])).toBe("hiragana:custom:a,sa");
    expect(describePresetKey("hiragana:basic")).toBe("Hiragana · All Basic");
    expect(describePresetKey("hiragana:custom:a,sa")).toBe("Hiragana · Custom (2 rows)");
  });

  it("rewards speed and streaks while penalizing mistakes and reveals", () => {
    const fastClean = calculateKanaScore({
      correct: 46,
      wrong: 0,
      revealed: 0,
      durationMs: 36_000,
      bestStreak: 46,
    });
    const slowMessy = calculateKanaScore({
      correct: 46,
      wrong: 10,
      revealed: 3,
      durationMs: 90_000,
      bestStreak: 12,
    });
    expect(fastClean).toBeGreaterThan(slowMessy);
    expect(slowMessy).toBeGreaterThan(0);
    expect(
      calculateKanaScore({ correct: 0, wrong: 5, revealed: 2, durationMs: 5000, bestStreak: 0 })
    ).toBe(0);
  });
});
