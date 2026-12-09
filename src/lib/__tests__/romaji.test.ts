import { describe, expect, it } from "vitest";
import { romajiToHiragana, shouldConvertRomaji } from "../romaji";

describe("romajiToHiragana", () => {
  it("converts common verbs, nouns, and combinations", () => {
    expect(romajiToHiragana("taberu")).toBe("たべる");
    expect(romajiToHiragana("benkyou")).toBe("べんきょう");
    expect(romajiToHiragana("sensei")).toBe("せんせい");
    expect(romajiToHiragana("nihon")).toBe("にほん");
    expect(romajiToHiragana("konnichiha")).toBe("こんにちは");
    expect(romajiToHiragana("minna")).toBe("みんな");
    expect(romajiToHiragana("onna")).toBe("おんな");
    expect(romajiToHiragana("arigatou")).toBe("ありがとう");
  });

  it("handles sokuon doubled consonants and tch", () => {
    expect(romajiToHiragana("shitteru")).toBe("しってる");
    expect(romajiToHiragana("gakkou")).toBe("がっこう");
    expect(romajiToHiragana("chotto")).toBe("ちょっと");
    expect(romajiToHiragana("matcha")).toBe("まっちゃ");
    expect(romajiToHiragana("zasshi")).toBe("ざっし");
  });

  it("handles explicit n' and nn and long vowel marks", () => {
    expect(romajiToHiragana("kin'youbi")).toBe("きんようび");
    expect(romajiToHiragana("kantan")).toBe("かんたん");
    expect(romajiToHiragana("ko-hi-")).toBe("こーひー");
  });

  it("leaves native Japanese input untouched", () => {
    expect(shouldConvertRomaji("食べる")).toBe(false);
    expect(shouldConvertRomaji("べんきょう")).toBe(false);
    expect(shouldConvertRomaji("カタカナ")).toBe(false);
    expect(romajiToHiragana("食べる")).toBe("食べる");
    expect(romajiToHiragana("勉強する")).toBe("勉強する");
  });
});
