import { describe, expect, it } from "vitest";
import { clock, episodeProgressPct, formatBytes, formatDuration, formatSpeed } from "../format";

describe("format helpers", () => {
  it("formats bytes and qBittorrent transfer speeds cleanly", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1024 * 1024 * 512)).toBe("512 MB");
    expect(formatSpeed(0)).toBe("0 B/s");
    expect(formatSpeed(10 * 1024 * 1024)).toBe("10.0 MB/s");
  });

  it("formats timestamps, durations, and episode progress percentages", () => {
    expect(clock(65)).toBe("1:05");
    expect(clock(3661)).toBe("1:01:01");
    expect(formatDuration(2700)).toBe("45m");
    expect(formatDuration(5400)).toBe("1h 30m");
    expect(
      episodeProgressPct({
        progressPos: 720,
        progressDur: 1440,
      } as never),
    ).toBe(50);
  });
});
