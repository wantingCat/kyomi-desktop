import {
  api,
  events,
  type AnilistAccount,
  type IndexerRow,
  type Library,
  type MediaCard,
  type MediaDetail,
  type PlaybackEvent,
  type QbitDownloadLive,
  type ScanProgress,
  type UnmatchedGroup,
} from "./api";
import { clearCachedMediaDetails, getCachedOrLoadMediaDetail } from "./mediaDetail.svelte";
import { updater } from "./updater.svelte";

interface PlaybackPrefs {
  threshold: number;
  resume: boolean;
  autoplay: boolean;
  prewarm: boolean;
  audioLang: string;
  subLang: string;
  subFallback: string;
}

interface DiscordPrefs {
  enabled: boolean;
  spoilers: boolean;
  buttons: boolean;
  clientId: string;
}

interface LaunchingEpisode {
  anilistId: number;
  epKey: string;
}

interface Toast {
  id: number;
  kind: "info" | "warn" | "error";
  text: string;
  anilistId?: number;
}

interface AppAlert {
  id: string;
  anilistId: number;
  title: string;
  episode: string | number;
  kind: "episode" | "jimaku_sub" | "episode_and_sub" | string;
  message: string;
  at: number;
  read: boolean;
}

export interface DownloadModalTarget {
  anilistId: number;
  title: string;
  episodeNumber: number | null;
  epKey: string | null;
  detail?: MediaDetail | null;
}

export interface EpisodeLiveDownloadState {
  download: QbitDownloadLive;
  progress: number;
  priority: number;
  isMaxPriority: boolean;
  isPaused: boolean;
  dlspeed: number;
}

export interface MobileModalTarget {
  anilistId: number;
  title: string;
  detail: MediaDetail;
}

class AppStore {
  libraries = $state<Library[]>([]);
  cards = $state<MediaCard[]>([]);
  unmatched = $state<UnmatchedGroup[]>([]);
  indexers = $state<IndexerRow[]>([]);
  qbitDownloads = $state<QbitDownloadLive[]>([]);
  loaded = $state(false);
  scanning = $state(false);
  progress = $state<ScanProgress | null>(null);
  lastError = $state<string | null>(null);
  version = $state(0);
  groupSeasons = $state(true);
  japaneseAccents = $state(true);
  query = $state("");

  playback = $state<PlaybackPrefs>({
    threshold: 90,
    resume: true,
    autoplay: true,
    prewarm: true,
    audioLang: "jpn",
    subLang: "jpn",
    subFallback: "eng",
  });

  onboardingDone = $state(false);
  onboardingModalOpen = $state(false);

  autoUpdate = $state(true);
  airingNotifications = $state(true);
  minimizeToTray = $state(true);
  anilist = $state<AnilistAccount | null>(null);
  folderWatcher = $state(true);
  fanartApiKey = $state("");
  jimakuApiKey = $state("");
  jimakuAutoSync = $state(true);
  jimakuAutoRetime = $state(true);

  // Downloader preferences
  qbitUrl = $state("http://127.0.0.1:8080");
  qbitAutoLaunch = $state(true);
  smartDownloadPriority = $state(true);
  seadexBadges = $state(true);
  preferredResolution = $state<"1080p" | "2160p" | "720p" | "any">("1080p");
  preferredGroups = $state("");
  excludeDubOnly = $state(true);

  discord = $state<DiscordPrefs>({
    enabled: true,
    spoilers: false,
    buttons: true,
    clientId: "",
  });

  launching = $state<LaunchingEpisode | null>(null);
  nowPlaying = $state<PlaybackEvent | null>(null);
  downloadTarget = $state<DownloadModalTarget | null>(null);
  mobileTarget = $state<MobileModalTarget | null>(null);
  toasts = $state<Toast[]>([]);
  alerts = $state<AppAlert[]>([]);

  #refreshTimer: ReturnType<typeof setTimeout> | null = null;
  #launchTimer: ReturnType<typeof setTimeout> | null = null;
  #initialised = false;
  #needsRefreshOnWake = false;
  #toastId = 0;

  async init() {
    if (this.#initialised) return;
    this.#initialised = true;

    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", () => {
        if (!document.hidden && this.#needsRefreshOnWake) {
          this.#needsRefreshOnWake = false;
          this.scheduleRefresh();
        }
      });
    }

    if (typeof localStorage !== "undefined") {
      const localJa = localStorage.getItem("kyomi-ja-accents");
      if (localJa === "0" || localJa === "1") {
        this.japaneseAccents = localJa === "1";
      }
      this.#applyJapaneseAccents();
      try {
        const savedAlerts = localStorage.getItem("kyomi-alerts");
        if (savedAlerts) {
          this.alerts = JSON.parse(savedAlerts);
        }
      } catch {}
    }

    await events.onLibraryChanged(() => this.scheduleRefresh());
    await events.onScanProgress((p) => {
      this.scanning = p.phase !== "done";
      this.progress = p;
    });
    await events.onScanFinished(() => {
      this.scanning = false;
      setTimeout(() => {
        if (!this.scanning) this.progress = null;
      }, 2500);
      this.scheduleRefresh();
    });
    await events.onScanError((msg) => {
      this.lastError = msg;
      if (msg) this.toast(msg, "warn", 7000);
    });
    await events.onAiringNotification((n) => {
      this.recordAlert(n);
      this.toast(n.message, "info", 10000, n.anilistId);
      if (typeof window !== "undefined" && "Notification" in window) {
        if (Notification.permission === "granted") {
          try {
            new Notification(n.title, { body: n.message });
          } catch {}
        }
      }
    });
    await events.onQbitProgress((list) => {
      const prevCompleted = new Map(
        this.qbitDownloads.map((d) => [d.infoHash, { done: d.completed, eps: d.completedEpisodesCount ?? 0 }]),
      );
      const nextList = Array.isArray(list) ? list : [];
      this.qbitDownloads = nextList;
      let shouldRefresh = false;
      for (const item of nextList) {
        const prev = prevCompleted.get(item.infoHash);
        if ((item.completed && !prev?.done) || (item.completedEpisodesCount ?? 0) > (prev?.eps ?? 0)) {
          shouldRefresh = true;
        }
      }
      for (const [hash, prev] of prevCompleted) {
        if (!prev.done && !nextList.some((n) => n.infoHash === hash)) {
          shouldRefresh = true;
        }
      }
      if (shouldRefresh) {
        this.scheduleRefresh();
      }
    });
    api
      .qbitListDownloads()
      .then((list) => (this.qbitDownloads = Array.isArray(list) ? list : []))
      .catch(() => {});

    await events.onAnilistChanged((acct) => {
      const wasConnected = !!this.anilist?.connected;
      this.anilist = acct;
      if (!wasConnected && acct.connected) {
        this.toast(`Connected to AniList as ${acct.userName ?? "user"}!`, "info", 6000);
      }
      this.scheduleRefresh();
    });
    api
      .getAnilistAccount()
      .then((a) => (this.anilist = a))
      .catch(() => {});

    await events.onPlayback((p) => {
      if (p.state === "tracking") {
        this.nowPlaying = p;
        if (this.launching?.anilistId === p.anilistId && this.launching?.epKey === p.epKey) {
          this.launching = null;
          if (this.#launchTimer) clearTimeout(this.#launchTimer);
        }
      } else if (p.state === "stopped") {
        this.nowPlaying = null;
        if (this.launching?.anilistId === p.anilistId && this.launching?.epKey === p.epKey) {
          this.launching = null;
        }
        this.scheduleRefresh();
      } else {
        this.nowPlaying = null;
        this.launching = null;
        if (p.hint) this.toast(p.hint, "warn", 9000);
      }
    });

    this.scanning = await api.isScanning().catch(() => false);
    await this.loadPrefs();
    await this.refreshIndexers();
    await this.refresh();
    if (this.autoUpdate) setTimeout(() => updater.check(), 3000);
  }

  async loadPrefs() {
    try {
      const prefs = await api.getPrefs();
      this.groupSeasons = prefs.group_seasons !== "0";
      if (prefs.ja_accents === "0" || prefs.ja_accents === "1") {
        this.japaneseAccents = prefs.ja_accents === "1";
        this.#applyJapaneseAccents();
      }
      this.autoUpdate = prefs.auto_update !== "0";
      this.folderWatcher = prefs.folder_watcher !== "0";
      this.airingNotifications = prefs.airing_notifications !== "0";
      this.minimizeToTray = prefs.minimize_to_tray !== "0";
      this.fanartApiKey = prefs.fanart_api_key ?? "";
      this.jimakuApiKey = prefs.jimaku_api_key ?? "";
      this.jimakuAutoSync = prefs.jimaku_auto_sync !== "0";
      this.jimakuAutoRetime = prefs.jimaku_auto_retime !== "0";

      this.qbitUrl = prefs.qbit_url || "http://127.0.0.1:8080";
      this.qbitAutoLaunch = prefs.qbit_auto_launch !== "0";
      this.smartDownloadPriority = prefs.smart_download_priority !== "0";
      this.seadexBadges = prefs.seadex_badges !== "0";
      this.preferredResolution =
        prefs.preferred_resolution === "2160p" ||
        prefs.preferred_resolution === "720p" ||
        prefs.preferred_resolution === "any"
          ? prefs.preferred_resolution
          : "1080p";
      this.preferredGroups = prefs.preferred_groups ?? "";
      this.excludeDubOnly = prefs.exclude_dub_only !== "0";

      this.onboardingDone = prefs.onboarding_done === "1";

      const num = (v: string | undefined, d: number) => (v !== undefined && !isNaN(Number(v)) ? Number(v) : d);
      this.playback = {
        threshold: Math.min(100, Math.max(50, num(prefs.watched_threshold, 90))),
        resume: prefs.resume !== "0",
        autoplay: prefs.autoplay !== "0",
        prewarm: prefs.player_prewarm !== "0",
        audioLang: prefs.audio_lang ?? "jpn",
        subLang: prefs.sub_lang ?? "jpn",
        subFallback: prefs.sub_fallback ?? "eng",
      };
      this.discord = {
        enabled: prefs.discord_rpc !== "0",
        spoilers: prefs.discord_spoilers === "1",
        buttons: prefs.discord_buttons !== "0",
        clientId: prefs.discord_client_id ?? "",
      };
    } catch {
      /* keep defaults */
    }
  }

  async refreshIndexers() {
    try {
      this.indexers = await api.listIndexers();
    } catch {
      this.indexers = [];
    }
  }

  get hasEnabledIndexer(): boolean {
    return this.indexers.some((i) => i.enabled);
  }

  #matchesMediaDownload(d: QbitDownloadLive, anilistId: number): boolean {
    return d.anilistId === anilistId || (Array.isArray(d.relatedAnilistIds) && d.relatedAnilistIds.includes(anilistId));
  }

  /** Active (incomplete) qBittorrent download for a show (or single-episode torrent when `epKey` is passed). */
  activeDownloadFor(anilistId: number, epKey?: string | null): QbitDownloadLive | null {
    const matches = this.qbitDownloads.filter((d) => this.#matchesMediaDownload(d, anilistId) && !d.completed);
    if (matches.length === 0) return null;
    if (epKey) {
      return matches.find((d) => d.epKey === epKey) ?? null;
    }
    return matches[0] ?? null;
  }

  /** Live per-episode download state inside either a batch torrent or a single-episode torrent. */
  episodeDownloadState(
    anilistId: number,
    episodeNumber: number,
    epKey?: string | null,
  ): EpisodeLiveDownloadState | null {
    for (const d of this.qbitDownloads) {
      if (!this.#matchesMediaDownload(d, anilistId)) continue;
      if (Array.isArray(d.episodeProgress) && d.episodeProgress.length > 0) {
        const epEntry = d.episodeProgress.find(
          (ep) =>
            ep.episode === episodeNumber &&
            (ep.anilistId === anilistId || (ep.anilistId === 0 && d.anilistId === anilistId && ep.season === 1)),
        );
        if (epEntry && epEntry.progress < 0.9999) {
          if (d.completed && epEntry.priority > 0) continue;
          return {
            download: d,
            progress: Math.max(0, Math.min(1, epEntry.progress)),
            priority: epEntry.priority,
            isMaxPriority: epEntry.priority >= 7,
            isPaused: epEntry.priority === 0,
            dlspeed: d.dlspeed,
          };
        }
      } else if (!d.completed && epKey && d.epKey === epKey) {
        return {
          download: d,
          progress: Math.max(0, Math.min(1, d.progress)),
          priority: 7,
          isMaxPriority: true,
          isPaused: false,
          dlspeed: d.dlspeed,
        };
      }
    }
    return null;
  }

  /** Batch torrent in qBittorrent for this show (including multi-season packs) that has paused or active episodes. */
  batchDownloadFor(anilistId: number): QbitDownloadLive | null {
    return (
      this.qbitDownloads.find(
        (d) =>
          this.#matchesMediaDownload(d, anilistId) &&
          (d.pausedEpisodes?.length > 0 || d.activeEpisodes?.length > 0 || d.isBatch),
      ) ?? null
    );
  }

  /**
   * Smart unowned-episode handler:
   * - If the episode is paused (`priority = 0`) inside an existing partial batch torrent for this show,
   *   unpauses it immediately at Maximal priority in qBittorrent without re-searching indexers!
   * - If the episode is already downloading inside an active batch torrent, bumps it to Maximal priority to finish next!
   * - Otherwise opens the Download modal.
   */
  async requestOrDownloadEpisode(opts: {
    anilistId: number;
    title: string;
    episodeNumber: number;
    epKey: string;
    detail?: MediaDetail | null;
  }) {
    const batch = this.batchDownloadFor(opts.anilistId);
    if (batch) {
      const isPaused = batch.pausedEpisodes?.includes(opts.episodeNumber);
      const isActive = batch.activeEpisodes?.includes(opts.episodeNumber);
      if (isPaused || isActive) {
        try {
          await api.qbitExpandBatch({
            anilistId: opts.anilistId,
            infoHash: batch.infoHash,
            mode: "episodes",
            episodes: [opts.episodeNumber],
          });
          this.qbitDownloads = await api.qbitListDownloads().catch(() => this.qbitDownloads);
          this.toast(
            isPaused
              ? `Unpaused Episode ${opts.episodeNumber} in qBittorrent (set to finish first)!`
              : `Prioritized Episode ${opts.episodeNumber} to finish next in qBittorrent!`,
            "info",
            4500,
            opts.anilistId,
          );
          return;
        } catch {
          // Fall through to Download modal if qBittorrent torrent was removed externally
        }
      }
    }
    this.openDownloadModal(opts);
  }

  openDownloadModal(opts: {
    anilistId: number;
    title: string;
    episodeNumber?: number | null;
    epKey?: string | null;
    detail?: MediaDetail | null;
  }) {
    this.downloadTarget = {
      anilistId: opts.anilistId,
      title: opts.title,
      episodeNumber: opts.episodeNumber ?? null,
      epKey: opts.epKey ?? null,
      detail: opts.detail ?? null,
    };
  }

  closeDownloadModal() {
    this.downloadTarget = null;
  }

  openMobileModal(detail: MediaDetail, title: string) {
    this.mobileTarget = {
      anilistId: detail.anilistId,
      title,
      detail,
    };
  }

  closeMobileModal() {
    this.mobileTarget = null;
  }

  scheduleRefresh() {
    if (typeof document !== "undefined" && document.hidden && this.loaded) {
      this.#needsRefreshOnWake = true;
      return;
    }
    if (this.#refreshTimer) clearTimeout(this.#refreshTimer);
    this.#refreshTimer = setTimeout(() => this.refresh(), 300);
  }

  async refresh() {
    clearCachedMediaDetails();
    const [libraries, cards, unmatched] = await Promise.all([
      api.listLibraries(),
      api.getLibrary(null),
      api.getUnmatched(),
    ]);
    clearCachedMediaDetails();
    this.libraries = libraries;
    this.cards = cards;
    this.unmatched = unmatched;
    this.loaded = true;
    this.version++;
  }

  async scan(libraryId: number | null = null) {
    this.scanning = true;
    this.lastError = null;
    this.progress = { phase: "discover", current: 0, total: 0, message: "Starting scan…" };
    await api.startScan(libraryId);
  }

  async setGroupSeasons(on: boolean) {
    this.groupSeasons = on;
    await api.setPref("group_seasons", on ? "1" : "0");
  }

  async setJapaneseAccents(on: boolean) {
    this.japaneseAccents = on;
    this.#applyJapaneseAccents();
    await api.setPref("ja_accents", on ? "1" : "0");
  }

  #applyJapaneseAccents() {
    if (typeof document !== "undefined") {
      document.documentElement.classList.toggle("ja-off", !this.japaneseAccents);
    }
    if (typeof localStorage !== "undefined") {
      try {
        localStorage.setItem("kyomi-ja-accents", this.japaneseAccents ? "1" : "0");
      } catch {}
    }
  }

  async setAutoUpdate(on: boolean) {
    this.autoUpdate = on;
    await api.setPref("auto_update", on ? "1" : "0");
  }

  async setAiringNotifications(on: boolean) {
    this.airingNotifications = on;
    await api.setPref("airing_notifications", on ? "1" : "0");
  }

  async setMinimizeToTray(on: boolean) {
    this.minimizeToTray = on;
    await api.setPref("minimize_to_tray", on ? "1" : "0");
  }

  async setFolderWatcher(on: boolean) {
    this.folderWatcher = on;
    await api.setPref("folder_watcher", on ? "1" : "0");
  }

  async setFanartApiKey(key: string) {
    this.fanartApiKey = key.trim();
    await api.setPref("fanart_api_key", this.fanartApiKey);
  }

  async setJimakuApiKey(key: string) {
    this.jimakuApiKey = key.trim();
    await api.setPref("jimaku_api_key", this.jimakuApiKey);
  }

  async setJimakuAutoSync(on: boolean) {
    this.jimakuAutoSync = on;
    await api.setPref("jimaku_auto_sync", on ? "1" : "0");
  }

  async setJimakuAutoRetime(on: boolean) {
    this.jimakuAutoRetime = on;
    await api.setPref("jimaku_auto_retime", on ? "1" : "0");
  }

  async setQbitUrl(url: string) {
    this.qbitUrl = url.trim() || "http://127.0.0.1:8080";
    await api.setPref("qbit_url", this.qbitUrl);
  }

  async setQbitAutoLaunch(on: boolean) {
    this.qbitAutoLaunch = on;
    await api.setPref("qbit_auto_launch", on ? "1" : "0");
  }

  async setSmartDownloadPriority(on: boolean) {
    this.smartDownloadPriority = on;
    await api.setPref("smart_download_priority", on ? "1" : "0");
  }

  async setSeadexBadges(on: boolean) {
    this.seadexBadges = on;
    await api.setPref("seadex_badges", on ? "1" : "0");
  }

  async setPreferredResolution(res: "1080p" | "2160p" | "720p" | "any") {
    this.preferredResolution = res;
    await api.setPref("preferred_resolution", res);
  }

  async setPreferredGroups(groups: string) {
    this.preferredGroups = groups.trim();
    await api.setPref("preferred_groups", this.preferredGroups);
  }

  async setExcludeDubOnly(on: boolean) {
    this.excludeDubOnly = on;
    await api.setPref("exclude_dub_only", on ? "1" : "0");
  }

  async completeOnboarding() {
    this.onboardingDone = true;
    this.onboardingModalOpen = false;
    await api.setPref("onboarding_done", "1");
  }

  openOnboardingGuide() {
    this.onboardingModalOpen = true;
  }

  async setPlayback<K extends keyof PlaybackPrefs>(key: K, value: PlaybackPrefs[K]) {
    this.playback[key] = value;
    const names: Record<keyof PlaybackPrefs, string> = {
      threshold: "watched_threshold",
      resume: "resume",
      autoplay: "autoplay",
      prewarm: "player_prewarm",
      audioLang: "audio_lang",
      subLang: "sub_lang",
      subFallback: "sub_fallback",
    };
    const v = typeof value === "boolean" ? (value ? "1" : "0") : String(value);
    await api.setPref(names[key], v);
  }

  async setDiscord<K extends keyof DiscordPrefs>(key: K, value: DiscordPrefs[K]) {
    this.discord[key] = value;
    const names: Record<keyof DiscordPrefs, string> = {
      enabled: "discord_rpc",
      spoilers: "discord_spoilers",
      buttons: "discord_buttons",
      clientId: "discord_client_id",
    };
    const v = typeof value === "boolean" ? (value ? "1" : "0") : String(value);
    await api.setPref(names[key], v);
  }

  /** Play a local episode with Kyomi Player (or configured external player); if missing on disk, opens the Downloader modal. */
  async play(anilistId: number, epKey: string, path: string) {
    if (!path) {
      try {
        const detail = await getCachedOrLoadMediaDetail(anilistId);
        const epNum = Number(epKey.replace(/^\D+/, "")) || 1;
        await this.requestOrDownloadEpisode({
          anilistId,
          title: detail.titleEnglish || detail.titleRomaji || detail.titleNative || "Anime",
          episodeNumber: epNum,
          epKey,
          detail,
        });
      } catch (e) {
        this.toast(String(e), "error", 7000);
      }
      return;
    }

    if (this.#launchTimer) clearTimeout(this.#launchTimer);
    this.launching = { anilistId, epKey };
    this.#launchTimer = setTimeout(() => {
      if (this.launching?.anilistId === anilistId && this.launching?.epKey === epKey) {
        this.launching = null;
      }
    }, 12000);

    try {
      await api.playEpisode(anilistId, epKey, path);
    } catch (e) {
      this.launching = null;
      if (this.#launchTimer) clearTimeout(this.#launchTimer);
      this.toast(String(e), "error", 8000);
    }
  }

  isLaunching(anilistId?: number, epKey?: string): boolean {
    if (!this.launching) return false;
    if (anilistId !== undefined && epKey !== undefined) {
      return this.launching.anilistId === anilistId && this.launching.epKey === epKey;
    }
    if (anilistId !== undefined) {
      return this.launching.anilistId === anilistId;
    }
    return true;
  }

  isPlaying(anilistId?: number, epKey?: string): boolean {
    if (!this.nowPlaying) return false;
    if (anilistId !== undefined && epKey !== undefined) {
      return this.nowPlaying.anilistId === anilistId && this.nowPlaying.epKey === epKey;
    }
    if (anilistId !== undefined) {
      return this.nowPlaying.anilistId === anilistId;
    }
    return true;
  }

  toast(text: string, kind: Toast["kind"] = "info", ms = 5000, anilistId?: number) {
    const id = ++this.#toastId;
    this.toasts = [...this.toasts, { id, kind, text, anilistId }];
    setTimeout(() => this.dismissToast(id), ms);
  }

  dismissToast(id: number) {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  recordAlert(n: { anilistId: number; title: string; episode: string | number; kind?: string; message: string }) {
    const id = `${n.anilistId}-${n.episode}-${n.kind ?? "episode"}-${Date.now()}`;
    const next: AppAlert = {
      id,
      anilistId: n.anilistId,
      title: n.title,
      episode: n.episode,
      kind: n.kind ?? "episode",
      message: n.message,
      at: Date.now(),
      read: false,
    };
    this.alerts = [next, ...this.alerts].slice(0, 40);
    this.#saveAlerts();
  }

  markAllAlertsRead() {
    this.alerts = this.alerts.map((a) => ({ ...a, read: true }));
    this.#saveAlerts();
  }

  clearAlerts() {
    this.alerts = [];
    this.#saveAlerts();
  }

  #saveAlerts() {
    if (typeof localStorage !== "undefined") {
      try {
        localStorage.setItem("kyomi-alerts", JSON.stringify(this.alerts));
      } catch {}
    }
  }

  get unreadAlertCount() {
    return this.alerts.filter((a) => !a.read).length;
  }

  get reviewCount() {
    return this.unmatched.length + this.cards.filter((c) => c.needsReview).length;
  }
}

export const app = new AppStore();
