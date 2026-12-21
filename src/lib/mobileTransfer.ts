import type { MobileSyncStateReport, MobileTransferProgress } from "./api";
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

// Keep the completed local sync visible even if linking AniList failed.
export function syncFeedback(report: MobileSyncStateReport) {
  const legacy = report.protocolVersion < 2;
  const prefix = report.syncError ? "Sync incomplete. Confirmed" : "Synced";
  const summary = legacy
    ? "Update Kyomi Mobile to enable two-way progress and vocabulary sync."
    : `${prefix} progress (\u2193${report.pulledProgress} / \u2191${report.pushedProgress}) and words (\u2193${report.pulledWords} / \u2191${report.pushedWords}).`;
  const link = report.anilistWarning || (report.linkedAnilist ? "Linked AniList!" : "");
  const level: "error" | "warn" | "info" = report.syncError
    ? "error"
    : legacy || report.anilistWarning ? "warn" : "info";
  return {
    message: [summary, report.syncError, link].filter(Boolean).join(" "),
    level,
    duration: level === "info" ? 5500 : 10000,
  };
}
