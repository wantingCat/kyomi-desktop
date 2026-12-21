import { describe, expect, it } from "vitest";
import { nextEpisodeStatus } from "../mobileTransfer";

describe("paired upload status", () => {
  it.each([
    ["skipped", "skipped", "skipped"],
    ["skipped", "completed", "done"],
    ["completed", "skipped", "done"],
    ["completed", "completed", "done"],
  ] as const)("video %s and subtitle %s yield %s", (video, subtitle, expected) => {
    const initial = nextEpisodeStatus(undefined, { fileName: "01.mkv", stage: video, pct: 100 });
    const fileName = "01.ja.srt";
    const pending = nextEpisodeStatus(initial, { fileName, stage: "uploading", pct: 25 });
    expect(nextEpisodeStatus(pending, { fileName, stage: subtitle, pct: 100 }))
      .toEqual({ status: expected, pct: 100 });
  });
});
