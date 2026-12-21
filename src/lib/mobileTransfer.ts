import type { MobileTransferProgress } from "./api";
import type { MobileEpisodeTransferStatus } from "./app.svelte";

// An episode was sent if either its video or its paired subtitle changed.
export function nextEpisodeStatus(
  previous: MobileEpisodeTransferStatus | undefined,
  event: Pick<MobileTransferProgress, "stage" | "fileName" | "pct">,
): MobileEpisodeTransferStatus | undefined {
  const subtitle = /\.(srt|ass|ssa|vtt|sub|sup)$/i.test(event.fileName);
  if (subtitle && previous?.status === "done") return previous;
  switch (event.stage) {
    case "skipped":
      return { status: "skipped", pct: 100 };
    case "uploading":
      return { status: "uploading", pct: event.pct };
    case "completed":
      return { status: "done", pct: 100 };
    default:
      return previous;
  }
}
