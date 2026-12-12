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
    version: "1.2.0",
    title: "Study Hub, Kana Practice, Kotoba Rush & Full Anki Mining",
    date: "December 2026",
    badge: "Latest",
    summary:
      "A dedicated Study tab with spaced-repetition Self-Test, Kana Practice, Kotoba Rush, reliable Japanese pronunciation audio, and full 1-click Anki mining with anime screenshots and dialogue audio.",
    items: [
      {
        type: "new",
        text: "Split Immersion into a dedicated Stats page for your watch analytics and a new Study tab housing your Vocabulary Bank, Self-Test, Kana Practice, and Kotoba Rush.",
      },
      {
        type: "new",
        text: "Added full Anki mining from Kyomi Player, your Vocabulary Bank, and Quick Dictionary with automatic scene screenshots, anime dialogue audio clips, word pronunciation, and a post-episode recap sheet to preview or edit cards.",
      },
      {
        type: "new",
        text: "Added 1-click Animecards setup in Settings and first-time onboarding, letting you choose between Vocab Cards and Sentence Cards or map your own Anki deck and note type.",
      },
      {
        type: "new",
        text: "Redesigned Self-Test into a focused spaced-repetition study mode with Vocab and Sentence card styles, flashcard and type-the-reading modes, Jump to Scene playback, and automatic skipping for words already mined to Anki.",
      },
      {
        type: "new",
        text: "Added Kana Practice to drill Hiragana, Katakana, or both by row with instant typing feedback, Full-Set and 60-second Time Attack modes, weakest-kana drills, and personal highscore leaderboards.",
      },
      {
        type: "new",
        text: "Added Kotoba Rush, a fast-paced typing defense game for kana and your own anime vocabulary with combo multipliers, escalating waves, and Top-10 highscores.",
      },
      {
        type: "improvement",
        text: "Refreshed Kyomi Desktop, Kyomi Player, and the Windows installer with new hand-crafted logos and a smooth animated logo loader.",
      },
      {
        type: "fix",
        text: "Fixed Japanese pronunciation buttons across the Study tab and Quick Dictionary so words and kana play clearly even without a Windows Japanese voice pack installed.",
      },
      {
        type: "fix",
        text: "Fixed an issue where Kyomi Player could open episodes with a black screen while audio and subtitles kept playing.",
      },
      {
        type: "fix",
        text: "Fixed the Home Spotlight banner by removing the cut-off vertical title on the left edge, adding a direct Play button for library shows, and improving contrast on the Spotlight badge.",
      },
    ],
  },
  {
    version: "1.1.2",
    title: "UI Polish & Cleaner Airing Calendar",
    date: "December 2026",
    summary:
      "A cleaner day-by-day Seasonal Airing Calendar, easier-to-read Immersion stats and vocabulary cards, and fixes for visual and layering bugs across the app.",
    items: [
      {
        type: "improvement",
        text: "Redesigned the Seasonal Airing Calendar with a clean day-by-day schedule and spacious broadcast cards, plus a Week toggle for the full 7-day view.",
      },
      {
        type: "improvement",
        text: "Replaced bright cover-colored poster hover glows with a cleaner, consistent dark violet highlight.",
      },
      {
        type: "fix",
        text: "Fixed vocabulary cards on the Immersion page stretching off the right edge of the window and hiding the word details panel.",
      },
      {
        type: "fix",
        text: "Fixed Daily Immersion Activity bar labels so they display watch time matching each bar's height, and widened the Vocabulary Bank search box so its placeholder text isn't cut off.",
      },
      {
        type: "fix",
        text: "Fixed Voice Actor and other popup dialogs appearing behind the top navigation bar, grouped duplicate anime credits onto a single card, and moved the In Library badge off poster thumbnails.",
      },
      {
        type: "fix",
        text: "Centered the hover play and details icons on poster cards, removed edge color bleed on gradient buttons, hid awkward vertical stacks on English-only anime titles, and prevented background kanji headers from getting cut off.",
      },
    ],
  },
  {
    version: "1.1.1",
    title: "Faster Player Launch & Menu Fix",
    date: "December 2026",
    summary:
      "Episodes now open faster and more consistently in Kyomi Player, and a visual overlap bug on anime pages has been fixed.",
    items: [
      {
        type: "improvement",
        text: "Improved Kyomi Player launch speed so episodes open faster and stay snappy even after leaving Kyomi open for a while.",
      },
      {
        type: "fix",
        text: "Fixed a bug where the More Actions menu on anime pages could appear behind the Related anime cards.",
      },
    ],
  },
  {
    version: "1.1.0",
    title: "Storage Management & Auto-Cleanup",
    date: "December 2026",
    summary:
      "See how much space your anime library uses, reclaim gigabytes from watched episodes or bonus extras in one click, and optionally auto-clean episodes right after you watch them.",
    items: [
      {
        type: "new",
        text: "Added a dedicated Storage tab in Settings showing free disk space per drive, a breakdown of unwatched episodes, watched episodes, extras, and cached artwork, plus a Shows by Size list.",
      },
      {
        type: "new",
        text: "Added Storage & delete controls to every downloaded anime page so you can clean watched episodes, remove Extras & Bonus, delete a single episode or show, or protect favorite shows from cleanup.",
      },
      {
        type: "new",
        text: "Added optional Auto-Delete for Watched Episodes (off by default) that cleans up episodes only after you finish watching them in Kyomi Player, with Immediate, 24-hour, or 7-day timing.",
      },
      {
        type: "improvement",
        text: "Deleted files go to the Recycle Bin by default (with an optional permanent delete setting), remove matching subtitle files and empty subfolders automatically, warn about active qBittorrent downloads, and always keep your watch history, immersion stats, and AniList progress.",
      },
    ],
  },
  {
    version: "1.0.6",
    title: "Global Quick Dictionary Popup",
    date: "December 2026",
    summary:
      "Look up any Japanese word from anywhere on your PC with one shortcut — even while Kyomi is minimized to the system tray.",
    items: [
      {
        type: "new",
        text: "Added a global Quick Dictionary shortcut (Alt+Shift+D by default, customizable in Settings) that opens a compact dictionary popup in the corner of your screen with the search box ready for typing.",
      },
      {
        type: "new",
        text: "Type in Japanese or romaji (like taberu) to see instant definitions, furigana, pitch accent, and kanji info, and save words straight to your Vocabulary Bank.",
      },
    ],
  },
  {
    version: "1.0.5",
    title: "Better Multi-Season Pack & Movie Detection",
    date: "December 2026",
    summary:
      "Complete anime packs that include seasons, movies, OVAs, and openings together are now recognized cleanly as the TV series with all seasons and movies in the right place.",
    items: [
      {
        type: "fix",
        text: "Fixed a bug where multi-season anime packs that also included a Movies folder were recognized only as a movie instead of the TV series.",
      },
      {
        type: "improvement",
        text: "Improved folder recognition for Movies, Openings & Endings, and named movies or OVAs inside series packs.",
      },
    ],
  },
  {
    version: "1.0.4",
    title: "Smarter Next Episode Button Timing",
    date: "December 2026",
    summary:
      "The Next Episode button now stays out of the way until you reach your watched point near the end of an episode.",
    items: [
      {
        type: "improvement",
        text: "Removed the always-on Next Episode button so it only appears once an episode reaches your Mark as Watched point (85% by default) in Settings.",
      },
    ],
  },
  {
    version: "1.0.3",
    title: "Redesigned Kyomi Player, Unified Settings & Local Subtitle Folders",
    date: "December 2026",
    summary:
      "Kyomi Player has a sleek new cinema-style look, all player settings now live inside Kyomi's main Settings with instant updates, and you can connect your own local Japanese subtitle folders.",
    items: [
      {
        type: "new",
        text: "Redesigned Kyomi Player with a cleaner cinema overlay, thumbnail previews on the seekbar, a quick Furigana toggle, and a docked transcript sidebar.",
      },
      {
        type: "new",
        text: "Added a Skip Opening and Skip Ending button (press Tab) with markers on the seekbar, plus an optional auto-skip toggle in Settings.",
      },
      {
        type: "new",
        text: "Moved all player settings into a new Kyomi Player tab in Settings so changes apply live while you watch, alongside a Quick Tweaks menu inside the player.",
      },
      {
        type: "new",
        text: "Added Local Subtitle Folder support (also available during first-time setup) so Kyomi checks inbuilt Japanese subtitles, files next to your video, and your own subtitle folder before downloading from Jimaku.",
      },
      {
        type: "fix",
        text: "Fixed an issue where some active player buttons turned solid purple and hid their icons.",
      },
    ],
  },
  {
    version: "1.0.2",
    title: "Faster Player, Smoother Playback & Auto-Updates",
    date: "December 2026",
    summary:
      "Kyomi Player now opens much faster, plays smoothly without frame drops, reliably auto-loads Japanese subtitles for episodes with long names, and supports automatic in-app updates.",
    items: [
      {
        type: "improvement",
        text: "Improved player launch time so episodes open much faster.",
      },
      {
        type: "fix",
        text: "Fixed frame drops and stuttering during playback, including in fullscreen and with furigana subtitles enabled.",
      },
      {
        type: "fix",
        text: "Fixed a bug where the player wasn't auto-loading Japanese subtitles (or showing them in the subtitle picker) for episodes with long names or folder paths.",
      },
      {
        type: "fix",
        text: "Fixed occasional first-click launch failures so the player starts reliably on the first try.",
      },
      {
        type: "new",
        text: "Enabled automatic in-app updates so future releases download and install directly inside Kyomi.",
      },
    ],
  },
  {
    version: "1.0.1",
    title: "Better Batch Downloads & Smoother Updates",
    date: "December 2026",
    summary:
      "Per-episode download progress for multi-season packs, smarter season/movie matching, and cleaner Windows updates.",
    items: [
      {
        type: "new",
        text: "Added per-episode download progress and live status badges on episode cards for batch downloads.",
      },
      {
        type: "improvement",
        text: "Improved multi-season batch downloads so Season 2+, movies, OVAs, and extras show up under the right show automatically.",
      },
      {
        type: "fix",
        text: "Fixed download progress getting stuck while downloading torrents in qBittorrent.",
      },
      {
        type: "fix",
        text: "Fixed an issue where updating Kyomi on Windows could fail if player files were still open.",
      },
    ],
  },
  {
    version: "1.0.0",
    title: "Initial Release",
    date: "December 2026",
    badge: "Initial Release",
    summary:
      "Everything you need for Japanese anime immersion in one app: local library, built-in dictionary player, automatic Japanese subtitles, smart downloading, and 1-click mobile sync.",
    items: [
      {
        type: "new",
        text: "Built-in Kyomi Player with hover Japanese dictionary lookups, furigana, pitch accent, clickable transcript sidebar, and word tracking.",
      },
      {
        type: "new",
        text: "Automatic Japanese subtitles from Jimaku that download and sync to your episodes in the background.",
      },
      {
        type: "new",
        text: "Built-in qBittorrent downloader with search, SeaDex best-release badges, and automatic downloads for airing shows.",
      },
      {
        type: "new",
        text: "1-click Send to Kyomi Mobile to transfer episodes, Japanese subtitles, and dictionaries to your phone over Wi-Fi.",
      },
    ],
  },
];
