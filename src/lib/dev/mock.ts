import { mockIPC } from "@tauri-apps/api/mocks";

export function installMock() {
  mockIPC((cmd) => {
    switch (cmd) {
      case "list_libraries":
        return [];
      case "get_library":
        return [];
      case "get_unmatched":
        return [];
      case "is_scanning":
        return false;
      case "get_prefs":
        return {};
      case "list_indexers":
        return [];
      case "qbit_list_downloads":
        return [];
      case "qbit_status":
        return {
          installed: false,
          exePath: null,
          reachable: false,
          version: null,
          webuiUrl: "http://127.0.0.1:8080",
          authRequired: false,
          iniPath: null,
        };
      case "get_anilist_account":
        return {
          connected: false,
          userId: null,
          userName: null,
          avatarUrl: null,
          lastSyncAt: null,
          autoScrobble: true,
          queuedCount: 0,
          trackedCount: 0,
          clientId: "",
        };
      case "get_up_next":
      case "get_new_episodes":
      case "list_dictionaries":
      case "list_rss_subscriptions":
      case "backup_status":
      case "detect_players":
        return [];
      case "get_seasonal_calendar":
        return { season: "FALL", year: 2026, fetchedAt: 0, items: [] };
      case "browse_catalog":
        return [];
      case "get_immersion_overview":
        return {
          todayImmersionSec: 0,
          weekImmersionSec: 0,
          monthImmersionSec: 0,
          totalImmersionSec: 0,
          dailyGoalMinutes: 60,
          currentStreakDays: 0,
          bestStreakDays: 0,
          totalEpisodesCompleted: 0,
          totalLookups: 0,
          uniqueWordsCount: 0,
          learningWordsCount: 0,
          knownWordsCount: 0,
          ignoredWordsCount: 0,
          dailyActivity: [],
          topAnime: [],
          recentSessions: [],
          words: [],
          anilistImmersionList: null,
          anilistImmersionShowsCount: 0,
        };
      default:
        return null;
    }
  });
}
