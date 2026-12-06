export type ChangeType = "new" | "improvement" | "fix";

export interface ChangelogItem {
  type: ChangeType;
  text: string;
}

export interface ChangelogRelease {
  version: string;
  title: string;
  date: string;
  badge?: string;
  summary: string;
  items: ChangelogItem[];
}

export const CHANGELOG: ChangelogRelease[] = [
  {
    version: "1.0.1",
    title: "Multi-Season Batch Downloads, Per-Episode Progress & Smooth Upgrades",
    date: "December 2026",
    badge: "Latest",
    summary:
      "Accurate live download tracking and franchise mapping for multi-season batch packs, per-episode progress indicators, and cleaner Windows installer upgrades.",
    items: [
      {
        type: "new",
        text: "Per-Episode Download Progress: batch torrents now report individual episode percentages and live status badges (Downloading, Pre-fetching, Queued in batch) on episode cards instead of applying a single whole-pack percentage.",
      },
      {
        type: "improvement",
        text: "Multi-Season, Movie & Bonus OVA Resolution: multi-season packs automatically map Season 2+ episodes, chronological franchise movies, season-end Blu-ray OVAs, and Extras folders onto their matching AniList entries with sequential smart file prioritization.",
      },
      {
        type: "fix",
        text: "Reliable qBittorrent Progress Polling: automatically re-authenticates expired localhost WebUI sessions and measures batch completion against selected files so progress never stalls.",
      },
      {
        type: "fix",
        text: "Zero-Lock Windows Upgrades: standby kyomi-player workers are bound to a Win32 kill-on-close Job Object and NSIS pre-install hooks so installer updates never hit locked Qt6/libmpv DLLs.",
      },
    ],
  },
  {
    version: "1.0.0",
    title: "Kyomi Desktop (興味) — Japanese Anime Immersion Hub, Bundled Kyomi Player & 1-Click Mobile Sync",
    date: "December 2026",
    badge: "Initial Release",
    summary:
      "Kyomi Desktop brings your local anime library, hands-free Jimaku subtitle sidecars, qBittorrent + RSS/Torznab downloading, 1-click Wi-Fi sync to Kyomi Mobile, and the bundled Tokyo Night Kyomi Player (Memento fork) together in one lean desktop experience.",
    items: [
      {
        type: "new",
        text: "Bundled Kyomi Player (興味): stripped, Tokyo Night-themed Memento (Qt6 + native libmpv) player with instant Yomitan structured-content hover lookups, MeCab tokenization, pitch-accent contours, clickable subtitle transcript sidebar, and live two-way Immersion Hub RPC.",
      },
      {
        type: "new",
        text: "Hands-Free Portable Subtitle Pipeline: automatically fetches Japanese subtitles from Jimaku.cc when episodes arrive, backs up untouched originals in AppData, and runs MKV EBML Alass retiming to write portable .ja.srt/.ja.ass sidecars right next to your video files.",
      },
      {
        type: "new",
        text: "qBittorrent + RSS/Torznab Downloader & SeaDex Badges: zero-setup localhost qBittorrent WebUI auto-configuration, user-supplied XML RSS/Torznab feeds, SeaDex (releases.moe) Best Release highlights, and 20-minute airing RSS auto-downloads.",
      },
      {
        type: "new",
        text: "1-Click Send to Kyomi Mobile: sub-second LAN discovery and O(1)-RAM streaming transfer of .mkv episodes, paired .ja.srt/.ja.ass sidecar subtitles, and shared Yomitan .zip dictionaries straight to Kyomi Mobile over Wi-Fi.",
      },
    ],
  },
];
