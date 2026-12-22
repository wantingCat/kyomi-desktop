<div align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="Kyomi Desktop Logo" width="112" height="112" />

  <h1>「▸ 興味」 Kyomi Desktop</h1>

  <p>
    <strong>Start immersing in Japanese in 5 minutes — not after a weekend of config files.</strong><br />
    Your local anime library · Synced Japanese subtitles · Hover dictionary · Study hub &amp; Anki mining — all in one app
  </p>

  <p>
    <a href="https://github.com/wantingCat/kyomi-desktop/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/wantingCat/kyomi-desktop/ci.yml?branch=main&style=flat-square&label=CI&color=7aa2f7" alt="CI Status" /></a>
    <a href="https://github.com/wantingCat/kyomi-desktop/releases"><img src="https://img.shields.io/github/v/release/wantingCat/kyomi-desktop?style=flat-square&label=Release&color=a78bfa" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Tauri-v2-24c8db?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/Rust-2021-f74c00?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
    <img src="https://img.shields.io/badge/Svelte-5-ff3e00?style=flat-square&logo=svelte&logoColor=white" alt="Svelte 5" />
    <img src="https://img.shields.io/badge/Player-libmpv%20%2B%20Qt%206-2dd4bf?style=flat-square" alt="libmpv + Qt 6" />
    <a href="./LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-fb7185?style=flat-square" alt="License: GPL-3.0-or-later" /></a>
  </p>
</div>

<br />

<p align="center">
  <img src="docs/screenshots/01-home-library.jpg" alt="Kyomi Desktop Home Library & Spotlight" width="100%" />
</p>

---

## Why Kyomi?

Most Japanese learners spend **days** duct-taping an immersion setup together — hunting for subtitle packs, fighting mistimed `.srt` files, tweaking video player configs, wiring up popup dictionaries and Anki card templates, and logging hours in spreadsheets — just to watch one episode.

**Kyomi handles every annoying part automatically** so you can install it, point it at your anime folder, and start immersing in 5 minutes.

### The 5 Pain Points Kyomi Solves

1. **Finding Japanese subtitles** — Automatically checks inbuilt Japanese subtitles, files next to your video, your own local subtitle folders, and [Jimaku](https://jimaku.cc) so you stop digging through folders and websites before every episode.
2. **Browsing huge local libraries** — Turns messy folders and multi-season packs into a clean, Netflix-style library with seasons, artwork, episode guides, and two-way AniList sync.
3. **Syncing mistimed Japanese subtitles** — Automatically detects and aligns drifted subtitles to your video behind the scenes, saving portable `.ja` sidecars without ever modifying your original video files.
4. **Tracking immersion time** — Automatically tracks active, unpaused time spent watching toward your daily goal and streak — no stopwatches or manual spreadsheets.
5. **Tracking repeated word lookups** — Remembers every Japanese word you look up while watching, counts how many times it trips you up, saves the exact anime sentence and timestamp as context, and lets you review it in-app or mine it to Anki in 1 click.

### Ready in 5 Minutes

1. **Install Kyomi** — The cinema video player, furigana, and Japanese lookup tools are already bundled and configured out of the box.
2. **Pick your folders** — Point Kyomi at your anime folder (and optionally a local Japanese subtitle folder, free Jimaku key, or AnkiConnect) during the quick first-time setup.
3. **Hit Play** — Watch with synced Japanese subtitles, hover any word for instant definitions, pitch accent, and 1-click Anki mining, press `Tab` to skip openings/endings, and watch your stats and vocabulary bank build automatically.

### Also Built In

- **Unified Cinema Player** — Clean edge-to-edge player with hover dictionary popups, furigana toggle, pitch accent, docked subtitle transcript, live `+ Anki` mining (`E`), and OP/ED skip (`Tab`).
- **Built-In Study Hub** — Review your looked-up anime words with zero-config spaced repetition (**Self-Test**), drill **Hiragana & Katakana** by row (**Kana Practice**), or defend the neon skyline in **Kotoba Rush**, all with working Japanese pronunciation audio.
- **Full Anki Mining (Optional)** — 1-click **Animecards** setup (Vocab Cards or Sentence Cards) with automatic scene screenshots, anime dialogue audio clips, and a post-episode recap modal to preview or edit cards.
- **Global Quick Dictionary** — Press `Alt+Shift+D` (default) from anywhere on Windows to pop open a fast bottom-right Japanese dictionary with romaji-to-kana conversion, pronunciation audio, and `+ Anki` mining.
- **Storage Management** — See disk usage per show, clean up watched episodes safely via Recycle Bin, or enable optional auto-cleanup after watching.
- **Smart Batch Downloads (Optional)** — Connect local **qBittorrent** + user-configured **RSS 2.0 / Torznab** feeds with **SeaDex** badges to grab partial batches (`Next 3` / `Next 10`) and start watching Episode 1 while the rest downloads in order.
- **1-Click Kyomi Mobile Sync** — Send episodes, retimed `.ja` subtitles, and Yomitan dictionaries to **Kyomi Mobile** (iOS & Android) over Wi-Fi and sync progress both ways.
- **100% Local & Private** — Your library, watch history, and vocabulary stay on your machine, with signed automatic in-app updates.

---

## Feature Tour

### 1. Bundled Kyomi Player, Hover Dictionary & Live Anki Mining

Watch with hardware-accelerated playback and hover any Japanese word for instant Yomitan definitions, furigana, pitch accent downsteps, and frequency ranks. Press `E` or click **`+ Anki`** to mine a card in the background — complete with the scene screenshot and exact dialogue audio clip — without leaving the episode.

<p align="center">
  <img src="docs/screenshots/02-player-lookup.jpg" alt="Kyomi Player with synced Japanese subtitles, furigana, and instant hover dictionary lookup" width="100%" />
</p>

---

### 2. Series Hub, AniList Sync & Retimed `.ja` Sidecars

Inspect episode guides, studio & cast details, two-way **AniList** status/progress/score controls, per-show storage controls, and one-click Jimaku Japanese subtitle matching & automatic retiming per episode.

<p align="center">
  <img src="docs/screenshots/03-series-detail.jpg" alt="Kyomi Desktop Series Hub with AniList tracker, storage management, Jimaku subtitles, and episode guide" width="100%" />
</p>

---

### 3. Stats & Immersion Analytics

See today's active watch ring, weekly immersion velocity, all-time hours, daily streak, 14/30-day activity charts, and time spent per anime series — all logged automatically while you watch (plus manual logging for outside reading or listening).

<p align="center">
  <img src="docs/screenshots/04-stats-overview.jpg" alt="Kyomi Desktop Immersion Stats and daily activity analytics" width="100%" />
</p>

---

### 4. Study Hub — Vocabulary Bank, Self-Test SRS, Kana Practice & Kotoba Rush

Turn your own anime lookups into active retention right inside Kyomi:
- **Vocabulary Bank:** Browse every word you've looked up with repeat counts (`3×`), pitch accent, saved anime context sentences, working `🔊` pronunciation audio, **Jump to Scene** playback, and retroactive 1-click **`+ Anki`** mining.
- **Self-Test (Zero-Config SRS):** Review due words, repeat lookups (`2×+`), or a specific show using **Vocab Cards** or **Sentence Cards** in Flashcard Recall or Type-the-Reading mode, with automatic skipping for words already mined to Anki.
- **Kana Practice:** RealKana-style row-by-row Hiragana, Katakana, and Mixed drills with instant typing advance, Full-Set and 60-second Time Attack modes, Weakest Kana drills, and Top-10 personal highscores.
- **Kotoba Rush (`言葉ラッシュ`):** Fast-paced neon typing defense game powered by kana or your own anime vocabulary bank, featuring 2× gold leech words, combos, escalating waves, and Top-10 leaderboards.

<p align="center">
  <img src="docs/screenshots/05-study-selftest.jpg" alt="Kyomi Study Hub Self-Test SRS with Animecards Vocab and Sentence styles" width="100%" />
</p>

<p align="center">
  <img src="docs/screenshots/06-kotoba-rush.jpg" alt="Kotoba Rush Japanese typing defense game over a Tokyo Night skyline" width="100%" />
</p>

---

### 5. Full Anki Mining & Post-Episode Recap

Connect local **AnkiConnect** in Settings or during first-time setup:
- **1-Click Animecards Setup:** Automatically creates a clean `Kyomi Mining` deck and `Kyomi Anime Card` note type supporting both **Vocab Cards** and **Sentence Cards** — or map fields to your own custom deck/model (Lapis, Kaishi, JP Mining Note, etc.).
- **Rich Media Cards:** Bundled 1-click `ffmpeg` setup extracts crisp scene screenshots and dialogue audio clips cleanly in the background.
- **Post-Episode Recap:** When you finish an episode, a compact recap sheet lets you preview screenshots, replay dialogue audio, tweak sentences or notes, or delete cards right away.


---

### 6. Global Quick Dictionary (`Alt+Shift+D` by default)

Look up any Japanese word from anywhere on Windows — while reading manga, browsing the web, or playing visual novels — without switching windows. Supports Japanese IME, automatic romaji-to-hiragana conversion, cached `🔊` pronunciation audio, Vocabulary Bank tracking, and 1-click `+ Anki` mining.

<p align="center">
  <img src="docs/screenshots/08-quick-dict.png" alt="Kyomi Global Quick Dictionary popup floating over a Japanese graded reader" width="100%" />
</p>

---

### 7. Optional Smart Downloader & 1-Click Kyomi Mobile Sync

- **Rolling Episode Priority (`qBittorrent` + RSS/Torznab + SeaDex):** Queue single airing episodes or partial season batches (`Next 3` / `Next 10`) while concentrating bandwidth on your next unwatched episode and ingesting + retiming `.ja` subtitles the moment each episode hits `100%`.
- **Kyomi Mobile Wi-Fi Sync (iOS & Android):** Zero-config LAN discovery sends episodes, retimed `.ja` subtitles, and shared Yomitan `.zip` dictionaries over Wi-Fi and syncs watch progress and vocabulary both ways.


---

## Architecture

```mermaid
flowchart LR
  subgraph UI["Svelte 5 Frontend (Tokyo Night)"]
    Home["Library, Calendar & Discover"]
    Detail["Series Hub & Storage"]
    Study["Stats & Study Hub (SRS · Kana · Rush)"]
    QDict["Global Quick Dictionary"]
  end

  subgraph Core["Tauri v2 Rust Core (src-tauri)"]
    Scan["Scanner, Watcher & Matcher"]
    Subs["Local Folders + Jimaku + Rust Alass Retimer"]
    Anki["AnkiConnect + ffmpeg Media Pipeline"]
    Audio["Cached JP Pronunciation Engine"]
    DL["RSS / Torznab + SeaDex + qBittorrent"]
    Bridge["Dual-Channel Player IPC Bridge"]
    Mob["Kyomi Mobile LAN Sync (Protocol v2)"]
    DB["SQLite WAL (kyomi.db)"]
  end

  subgraph Player["Bundled kyomi-player (C++20 / Qt 6)"]
    MPV["libmpv D3D11 Hardware Video"]
    Yomi["MeCab + Yomitan Hover & Live Mining"]
  end

  UI <-->|"Tauri IPC & Events"| Core
  Core <--> DB
  Core <--> Audio
  Anki <-->|"HTTP :8765"| AnkiApp["Local Anki (AnkiConnect)"]
  Bridge <-->|"--input-ipc-server (Active Time, AniSkip, Next Ep)"| MPV
  Bridge <-->|"--kyomi-rpc (Live Lookups, Settings & Anki Mining)"| Yomi
  DL <-->|"WebUI API"| QBit["Local qBittorrent"]
  Mob <-->|"Wi-Fi HTTP + UDP"| App["Kyomi Mobile (iOS / Android)"]
```

| Layer | Technology | Location |
| :--- | :--- | :--- |
| **Desktop Shell & Backend** | Rust (`2021`), Tauri v2, Tokio, SQLite (`rusqlite` WAL), `reqwest`, `quick-xml` | [`src-tauri/src/`](./src-tauri/src) |
| **Frontend UI** | Svelte 5 (Runes), SvelteKit (`adapter-static`), TypeScript, Vite | [`src/`](./src) |
| **Bundled Video Player** | C++20, Qt 6 (`Quick` / `QML`), `libmpv` (D3D11), `MeCab`, `SQLite3`, `libzip` | [`kyomi-player/`](./kyomi-player) |
| **Build & Packaging Scripts** | PowerShell MSYS2 UCRT64 toolchain setup & slim DLL/QML bundler | [`scripts/`](./scripts) |

---

## Getting Started

### Option A: Prebuilt Windows Installer (Recommended)

1. Download the latest **`Kyomi_x.y.z_x64-setup.exe`** from [**GitHub Releases**](https://github.com/wantingCat/kyomi-desktop/releases).
2. Run the installer (`kyomi-player` and all required `libmpv` / `Qt 6` / `MeCab` runtime libraries are bundled out of the box).
3. Follow the 6-step **Setup Guide** on first launch to:
   - Point Kyomi at your local anime folder(s)
   - *(Optional)* Add a local Japanese subtitle folder and/or paste a free [Jimaku](https://jimaku.cc) API key for automatic `.ja` subtitle matching
   - *(Optional)* Download starter **Yomitan** dictionaries in 1 click
   - *(Optional)* Auto-configure local **qBittorrent** + add an RSS / Torznab indexer
   - *(Optional)* Connect **Anki** (AnkiConnect) with 1-click Animecards setup and `ffmpeg` media support
   - *(Optional)* Connect **AniList** for two-way watch progress sync

### Option B: Build from Source (Windows)

#### Prerequisites
- **Rust** (`stable-x86_64-pc-windows-msvc`) + Visual Studio C++ Build Tools
- **Node.js 20+** & `npm`
- **MSYS2 (`C:\msys64`)** for compiling the bundled `kyomi-player` binary (automated by `scripts/setup-msys2.ps1`)

#### 1. Install Dependencies & Run Checks
```powershell
git clone https://github.com/wantingCat/kyomi-desktop.git
cd kyomi-desktop

npm install
npm run check
npm test
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

#### 2. Build & Stage `kyomi-player` (One-Time Toolchain Setup + Build)
```powershell
powershell -ExecutionPolicy Bypass -File scripts/setup-msys2.ps1
powershell -ExecutionPolicy Bypass -File scripts/build-player.ps1
```
Compiles `kyomi-player.exe` (`Release`, `OCR=OFF`, `MeCab=ON`) and stages its minimal Qt 6 QML modules, static `libmpv`, `MeCab` IPAdic, `SQLite`, `libzip`, and `json-c` runtime DLLs into `src-tauri/bin/kyomi-player/`.

#### 3. Run in Dev Mode or Package Installer
```powershell
# Launch in development mode
npm run tauri dev

# Build production NSIS installer (src-tauri/target/release/bundle/nsis/)
npm run tauri build -- --bundles nsis
```

---

## Clean-Room & Indexer Policy

Kyomi ships **100% clean** with **zero built-in tracker URLs, zero hardcoded domains, and zero scraper scripts**:
- All transfers are handled exclusively by your own local **qBittorrent** installation, respecting your configured network interface, proxy/VPN binding, and bandwidth limits.
- To search releases inside Kyomi, open **Settings → Downloader & RSS** and add any standard **RSS 2.0** search template (`https://example.org/rss?q={q}`) or a local **Prowlarr / Jackett Torznab** endpoint (`http://127.0.0.1:9696/1/api`).

---

## License & Credits

Licensed under **[GPL-3.0-or-later](./LICENSE)**.

- **Bundled Player:** Forked from [`ripose-jp/Memento`](https://github.com/ripose-jp/Memento) (`GPL-3.0-or-later`).
- **Dictionary Ecosystem:** Compatible with [Yomitan](https://github.com/yomidevs/yomitan) dictionary archives (`GPL-3.0-or-later`).
- **Anki Integration:** Built for [AnkiConnect](https://foosoft.net/projects/anki-connect/) with a ready-to-use template inspired by the community [Animecards](https://animecards.site/) format.
- **Metadata & Community APIs:** Powered by [AniList](https://anilist.co), [`ani.zip`](https://ani.zip), [Jimaku](https://jimaku.cc), [AniSkip](https://aniskip.com), and [SeaDex](https://releases.moe).
