<div align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="Kyomi Desktop Logo" width="112" height="112" />

  <h1>「▸ 興味」 Kyomi Desktop</h1>

  <p>
    <strong>A local-file-first Japanese anime immersion suite.</strong><br />
    Tokyo Night library · Hands-free Jimaku <code>.ja</code> sidecar retiming · Bundled <code>libmpv</code> Yomitan player · Smart qBittorrent batches · 1-Click Kyomi Mobile sync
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

<!-- TODO: Add Home Library screenshot (e.g. docs/screenshots/01-home-library.png) -->

---

## Overview

**Kyomi Desktop (`興味`)** brings your local anime collection, Japanese subtitle pipeline, Yomitan dictionary lookups, sentence-context vocabulary tracking, and mobile companion transfers together into a single cohesive desktop app—without mutating your video files or locking your data in the cloud.

### Key Highlights

- **Local-First Tokyo Night Library** — Watches your anime folders in real time, resolves titles, synopses, characters, and episode guides via **AniList**, **`ani.zip`**, **Jikan**, and **Fanart.tv**, groups multi-season franchises cleanly, and stores everything locally in SQLite WAL (`kyomi.db`).
- **Hands-Free Jimaku `.ja` Sidecars & Pure-Rust Alass Retiming** — Automatically fetches Japanese subtitles from **Jimaku** as episodes arrive, extracts reference dialogue timestamps directly from `.mkv` EBML tracks in pure Rust, aligns timing drifts dynamically, and writes portable `<Episode>.ja.srt` / `<Episode>.ja.ass` sidecars right beside your videos (**100% safe for torrent seeding**).
- **Bundled `kyomi-player` (`libmpv` + Yomitan Hover Popups)** — Ships with a streamlined, Tokyo-Night-styled C++20 / Qt 6 / `libmpv` player (forked from [Memento](https://github.com/ripose-jp/Memento)) featuring instant MeCab + Yomitan `structured-content` hover dictionaries, pitch-accent contours, clickable subtitle transcripts, AniSkip OP/ED skipping, and live IPC word-lookup streaming.
- **Immersion Analytics & Vocabulary Bank** — Tracks active unpaused immersion time (never counting paused tabs), daily goals, streaks, per-anime hours, and every Japanese word you look up—complete with furigana, pitch accents, frequency tags, and the exact anime subtitle sentence & timestamp where you encountered it.
- **Smart Rolling qBittorrent Downloader + SeaDex Badges** — Connects to your local **qBittorrent** client in 1 click, searches user-configured **RSS 2.0** and **Prowlarr / Jackett Torznab** feeds, highlights **SeaDex** (`releases.moe`) *"Best Release"* encodes, supports partial season batch ranges (`Ep 1–10`, `+ Next 3`, `+ Next 10`), and rolls highest piece priority forward episode-by-episode so you can start watching Episode 1 in minutes while the rest downloads in order.
- **1-Click Send & Two-Way Sync with Kyomi Mobile (iOS & Android)** — Discovers **Kyomi Mobile** over LAN in `<50 ms` via UDP + HTTP, streams `.mkv` episodes, retimed `.ja` sidecars, and Yomitan `.zip` dictionaries over Wi-Fi in constant `O(1)` memory, skips files already on device, and two-way syncs watch progress, mined vocabulary, and AniList status.

---

## Feature Tour

### 1. Series Hub, AniList Sync & Retimed `.ja` Sidecars

Inspect episode guides, studio & cast details, two-way **AniList** status/progress/score controls, live qBittorrent speed/progress badges, and one-click Jimaku Japanese subtitle matching & retiming per episode.

<!-- TODO: Add Series Hub screenshots (e.g. docs/screenshots/02-series-detail.png) -->

---

### 2. Immersion Analytics & Context-Aware Vocabulary Bank

Every word hovered or tracked inside `kyomi-player` streams straight into Kyomi's **Immersion & Vocabulary Bank** over local RPC—capturing inflected surface forms, pitch accent downsteps, JPDB/anime frequency ranks, and the exact subtitle line from the episode.

<!-- TODO: Add Immersion & Vocabulary Bank screenshots (e.g. docs/screenshots/03-immersion-overview.png) -->

---

### 3. Smart Batch Downloader (`qBittorrent` + RSS/Torznab + SeaDex)

Queue single airing episodes or multi-gigabyte season batches without waiting for the entire season to finish:
- **Rolling Episode Priority:** Concentrates swarm bandwidth on your next unwatched episode (`Max Priority`), pre-fetches the following two (`High Priority`), and ingests + syncs `.ja` subtitles for each episode the moment its file hits `100%` (ignoring `<100%` pre-allocated `.mkv` sparse files).
- **Partial Season Batches:** Grab just `Next 3` or `Next 10` episodes from a 28-episode Blu-ray batch while keeping remaining episodes paused (`priority = 0`), then expand `+ Next 3` or `Download Remaining` anytime with 1 click.

<!-- TODO: Add Smart Downloader screenshot (e.g. docs/screenshots/04-smart-download.png) -->

---

### 4. 1-Click Send & Sync with Kyomi Mobile (iOS & Android)

Take your immersion offline on iPad, iPhone, or Android tablets/phones:
- **Zero-Config LAN Discovery:** Finds running Kyomi Mobile devices automatically via UDP broadcast (`:48888`) and subnet probing.
- **Smart Deduplication & Two-Way Sync:** Detects episodes already present on your mobile device, sends shared Yomitan `.zip` dictionaries in 1 click, and reconciles watch timestamps + mined vocabulary in both directions.

<!-- TODO: Add Kyomi Mobile Sync screenshot (e.g. docs/screenshots/05-mobile-sync.png) -->

---

## Architecture

```mermaid
flowchart LR
  subgraph UI["Svelte 5 Frontend (Tokyo Night)"]
    Home["Library & Discover"]
    Detail["Series & Episode Hub"]
    Imm["Immersion & Vocab Bank"]
  end

  subgraph Core["Tauri v2 Rust Core (src-tauri)"]
    Scan["Scanner, Watcher & Matcher"]
    Subs["Jimaku + Pure-Rust EBML Alass Retimer"]
    DL["RSS / Torznab + SeaDex + qBittorrent Rolling Priority"]
    Bridge["Dual-Channel Player IPC Bridge"]
    Mob["Kyomi Mobile LAN Sync (Protocol v2)"]
    DB["SQLite WAL (kyomi.db)"]
  end

  subgraph Player["Bundled kyomi-player (C++20 / Qt 6)"]
    MPV["libmpv Hardware Video"]
    Yomi["MeCab + Yomitan Hover Popup"]
  end

  UI <-->|"Tauri IPC & Events"| Core
  Core <--> DB
  Bridge <-->|"--input-ipc-server (Active Time, AniSkip, Next Ep)"| MPV
  Bridge <-->|"--kyomi-rpc (Live Word Lookups & Contexts)"| Yomi
  DL <-->|"WebUI API"| QBit["Local qBittorrent"]
  Mob <-->|"Wi-Fi HTTP + UDP"| App["Kyomi Mobile (iOS / Android)"]
```

| Layer | Technology | Location |
| :--- | :--- | :--- |
| **Desktop Shell & Backend** | Rust (`2021`), Tauri v2, Tokio, SQLite (`rusqlite` WAL), `reqwest`, `quick-xml` | [`src-tauri/src/`](./src-tauri/src) |
| **Frontend UI** | Svelte 5 (Runes), SvelteKit (`adapter-static`), TypeScript, Vite | [`src/`](./src) |
| **Bundled Video Player** | C++20, Qt 6 (`Quick` / `QML`), `libmpv`, `MeCab`, `SQLite3`, `libzip` | [`kyomi-player/`](./kyomi-player) |
| **Build & Packaging Scripts** | PowerShell MSYS2 UCRT64 toolchain setup & DLL/QML bundler | [`scripts/`](./scripts) |

---

## Getting Started

### Option A: Prebuilt Windows Installer (Recommended)

1. Download the latest **`Kyomi_x.y.z_x64-setup.exe`** from [**GitHub Releases**](https://github.com/wantingCat/kyomi-desktop/releases).
2. Run the installer (`kyomi-player` and all required `libmpv` / `Qt 6` / `MeCab` runtime libraries are bundled out of the box).
3. Follow the 5-step **Setup Guide** on first launch to:
   - Point Kyomi at your local anime folder(s)
   - *(Optional)* Paste a free [Jimaku](https://jimaku.cc) API key for automatic `.ja` subtitle fetching
   - *(Optional)* Download starter **Yomitan** dictionaries in 1 click
   - *(Optional)* Auto-configure local **qBittorrent** + add an RSS / Torznab indexer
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
Compiles `kyomi-player.exe` (`Release`, `OCR=OFF`, `MeCab=ON`) and stages its minimal Qt 6 QML modules, `libmpv`, `MeCab` IPAdic, `SQLite`, `libzip`, and `json-c` runtime DLLs into `src-tauri/bin/kyomi-player/`.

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
- All torrent transfers are handled exclusively by your own local **qBittorrent** installation, respecting your configured network interface, proxy/VPN binding, and seeding/ratio limits.
- To search releases inside Kyomi, open **Settings → Downloader & RSS** and add any standard **RSS 2.0** search template (`https://example.org/rss?q={q}`) or a local **Prowlarr / Jackett Torznab** endpoint (`http://127.0.0.1:9696/1/api`).

---

## License & Credits

Licensed under **[GPL-3.0-or-later](./LICENSE)**.

- **Bundled Player:** Forked from [`ripose-jp/Memento`](https://github.com/ripose-jp/Memento) (`GPL-3.0-or-later`).
- **Dictionary Ecosystem:** Compatible with [Yomitan](https://github.com/yomidevs/yomitan) dictionary archives (`GPL-3.0-or-later`).
- **Metadata & Community APIs:** Powered by [AniList](https://anilist.co), [`ani.zip`](https://ani.zip), [Jimaku](https://jimaku.cc), [AniSkip](https://aniskip.com), and [SeaDex](https://releases.moe).
