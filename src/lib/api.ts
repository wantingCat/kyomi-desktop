import { Channel, convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// ---------------------------------------------------------------------------
// Library & Media Types
// ---------------------------------------------------------------------------

export interface Folder {
  id: number;
  path: string;
  exists: boolean;
}

export interface Library {
  id: number;
  name: string;
  kind: string;
  folders: Folder[];
  fileCount: number;
  mediaCount: number;
}

export interface MediaCard {
  anilistId: number;
  titleRomaji: string | null;
  titleEnglish: string | null;
  titleNative: string | null;
  synonyms: string[];
  format: string | null;
  status: string | null;
  episodes: number | null;
  season: string | null;
  seasonYear: number | null;
  genres: string[];
  tags: string[];
  studios: string[];
  averageScore: number | null;
  coverUrl: string | null;
  coverPath: string | null;
  coverColor: string | null;
  bannerUrl: string | null;
  bannerPath: string | null;
  logoUrl: string | null;
  logoPath: string | null;
  description: string | null;
  ownedCount: number;
  watchedCount: number;
  addedAt: number;
  lastWatchedAt: number | null;
  needsReview: boolean;
  libraryIds: number[];
  franchiseId: number;
  franchiseIndex: number;
  franchiseSize: number;
  anilistStatus: string | null;
}

export interface UnmatchedGroup {
  id: number;
  libraryId: number;
  displayName: string;
  folderPath: string | null;
  titleGuess: string;
  fileCount: number;
  confidence: number | null;
  attempted: boolean;
  sampleFiles: string[];
}

export interface FileRef {
  id: number;
  path: string;
  fileName: string;
  size: number;
}

export interface LinkedSubtitle {
  id: number;
  anilistId: number;
  epKey: string;
  path: string;
  fileName: string;
  lang: string;
  cc: boolean;
  source: string;
  retimed: boolean;
  offsetMs: number | null;
  exists: boolean;
}

export interface EpisodeRow {
  epKey: string;
  number: number;
  isSpecial: boolean;
  titleEn: string | null;
  titleJa: string | null;
  titleRomaji: string | null;
  overview: string | null;
  airDate: string | null;
  runtime: number | null;
  thumbUrl: string | null;
  thumbPath: string | null;
  filler: boolean;
  recap: boolean;
  files: FileRef[];
  watchedAt: number | null;
  progressPos: number | null;
  progressDur: number | null;
  subtitles: LinkedSubtitle[];
}

export interface RelationCard {
  relatedId: number;
  relationType: string;
  title: string | null;
  format: string | null;
  status: string | null;
  episodes: number | null;
  seasonYear: number | null;
  coverUrl: string | null;
  coverPath: string | null;
  ownedCount: number;
}

export interface GroupRef {
  id: number;
  displayName: string;
  folderPath: string | null;
  confidence: number | null;
  manual: boolean;
}

export interface FranchiseEntry {
  anilistId: number;
  titleRomaji: string | null;
  titleEnglish: string | null;
  titleNative: string | null;
  format: string | null;
  status: string | null;
  season: string | null;
  seasonYear: number | null;
  episodes: number | null;
  ownedCount: number;
  watchedCount: number;
}

export interface ExtraFile {
  id: number;
  path: string;
  fileName: string;
  title: string;
  kind: "opening" | "ending" | "trailer" | "pv" | "bonus" | "other" | string;
  size: number;
}

export interface MediaTrackPref {
  audioPref: string;
  subPref: string;
  subFallback: string;
}

export interface CharacterCard {
  characterId: number;
  role: string;
  nameFull: string;
  nameNative: string | null;
  imageUrl: string | null;
  vaId: number | null;
  vaNameFull: string | null;
  vaNameNative: string | null;
  vaImageUrl: string | null;
}

export interface StaffCard {
  staffId: number;
  role: string;
  nameFull: string;
  nameNative: string | null;
  imageUrl: string | null;
}

export interface RssSubscriptionRow {
  anilistId: number;
  libraryId: number;
  targetFolder: string;
  queryTerm: string;
  releaseGroup: string | null;
  resolution: string;
  excludeDub: boolean;
  lastEpisodeQueued: number;
  enabled: boolean;
  updatedAt: number;
}

export interface MediaDetail {
  anilistId: number;
  idMal: number | null;
  titleRomaji: string | null;
  titleEnglish: string | null;
  titleNative: string | null;
  synonyms: string[];
  format: string | null;
  status: string | null;
  episodes: number | null;
  duration: number | null;
  season: string | null;
  seasonYear: number | null;
  startDate: string | null;
  endDate: string | null;
  description: string | null;
  genres: string[];
  tags: string[];
  studios: string[];
  coverUrl: string | null;
  coverPath: string | null;
  coverColor: string | null;
  bannerUrl: string | null;
  bannerPath: string | null;
  logoUrl: string | null;
  logoPath: string | null;
  averageScore: number | null;
  nextAiringEpisode: number | null;
  nextAiringAt: number | null;
  episodesSource: string | null;
  episodeList: EpisodeRow[];
  relations: RelationCard[];
  extras: ExtraFile[];
  otherFiles: FileRef[];
  groups: GroupRef[];
  franchise: FranchiseEntry[];
  trackPref: MediaTrackPref | null;
  anilistStatus: string | null;
  anilistProgress: number | null;
  anilistScore: number | null;
  characters: CharacterCard[];
  staff: StaffCard[];
  rssSubscription: RssSubscriptionRow | null;
}

export interface SearchResult {
  anilistId: number;
  titleRomaji: string | null;
  titleEnglish: string | null;
  titleNative: string | null;
  format: string | null;
  status: string | null;
  episodes: number | null;
  seasonYear: number | null;
  coverUrl: string | null;
}

export interface UpNextItem {
  anilistId: number;
  epKey: string;
  number: number;
  path: string;
  titleRomaji: string | null;
  titleEnglish: string | null;
  titleNative: string | null;
  format: string | null;
  episodes: number | null;
  coverUrl: string | null;
  coverPath: string | null;
  coverColor: string | null;
  bannerUrl: string | null;
  bannerPath: string | null;
  logoUrl: string | null;
  logoPath: string | null;
  episodeTitle: string | null;
  thumbUrl: string | null;
  thumbPath: string | null;
  runtime: number | null;
  position: number;
  duration: number;
  ownedCount: number;
  watchedCount: number;
  at: number;
  newCount: number;
}

// ---------------------------------------------------------------------------
// Catalog & Calendar Types
// ---------------------------------------------------------------------------

export interface SeasonalItem {
  anilistId: number;
  linkId: number;
  titleRomaji: string | null;
  titleEnglish: string | null;
  titleNative: string | null;
  format: string | null;
  status: string | null;
  episodes: number | null;
  duration: number | null;
  season: string | null;
  seasonYear: number | null;
  averageScore: number | null;
  genres: string[];
  studios: string[];
  startDate: string | null;
  coverUrl: string | null;
  coverPath: string | null;
  coverColor: string | null;
  bannerUrl: string | null;
  nextAiringEpisode: number | null;
  nextAiringAt: number | null;
  inLibrary: boolean;
  ownedCount: number;
  watchedCount: number;
  anilistStatus: string | null;
  anilistProgress: number | null;
}

export interface SeasonalCalendar {
  season: string;
  year: number;
  fetchedAt: number;
  items: SeasonalItem[];
}

export interface PersonSearchResult {
  staffId: number;
  nameFull: string;
  nameNative: string | null;
  imageUrl: string | null;
  occupations: string[];
}

export interface PersonWorkItem {
  anilistId: number;
  titleRomaji: string | null;
  titleEnglish: string | null;
  titleNative: string | null;
  format: string | null;
  seasonYear: number | null;
  coverUrl: string | null;
  coverPath: string | null;
  role: string;
  characterName: string | null;
  characterImage: string | null;
  inLibrary: boolean;
  ownedCount: number;
}

export interface PersonDetail {
  staffId: number;
  nameFull: string;
  nameNative: string | null;
  imageUrl: string | null;
  occupations: string[];
  works: PersonWorkItem[];
}

// ---------------------------------------------------------------------------
// Playback & Subtitle Types
// ---------------------------------------------------------------------------

export type PlayerKind = "kyomi";

export interface DetectedPlayer {
  kind: PlayerKind;
  path: string;
}

export interface PlaybackEvent {
  state: "tracking" | "stopped" | "untracked";
  player: string;
  anilistId: number;
  epKey: string;
  hint: string | null;
}

export interface ScanProgress {
  phase: string;
  current: number;
  total: number;
  message: string;
}

export interface AiringNotificationPayload {
  anilistId: number;
  title: string;
  episode: string | number;
  kind?: string;
  message: string;
}

export interface SubtitleMatchItem {
  sourcePath: string;
  sourceName: string;
  epKey: string;
  episodeNumber: number;
  videoPath: string;
  videoName: string;
  lang: string;
  cc: boolean;
  targetPath: string;
  targetName: string;
  alreadyLinked: boolean;
  resolutionNote: string | null;
}

export interface SubtitleSkippedItem {
  sourcePath: string;
  sourceName: string;
  reason: string;
}

export interface SubtitleMatchPreview {
  matches: SubtitleMatchItem[];
  skipped: SubtitleSkippedItem[];
}

export interface SubtitleApplyReport {
  linked: number;
  renamed: number;
  retimed: number;
}

export interface RetimeReport {
  outputPath: string;
  offsetMs: number;
  driftRatio: number;
  matchedCues: number;
  segments: number;
  referenceTrack: string;
  loadedIntoMpv: boolean;
}

export interface JimakuEntry {
  id: number;
  name: string;
  englishName: string | null;
  japaneseName: string | null;
}

export interface JimakuFileItem {
  name: string;
  url: string;
  size: number;
  lastModified: string | null;
  detectedEpisode: number | null;
  isArchive: boolean;
  isRar: boolean;
  isBilingual: boolean;
  matchScore: number;
}

export interface JimakuSearchResponse {
  configured: boolean;
  entry: JimakuEntry | null;
  files: JimakuFileItem[];
}

export interface JimakuDownloadResult {
  savedPaths: string[];
  linkedCount: number;
  strippedBilingualLines: number;
  retimeReport: RetimeReport | null;
  loadedIntoMpv: boolean;
}

export interface LocalSubtitleFolderStats {
  path: string;
  exists: boolean;
  titleCount: number;
  fileCount: number;
}

// ---------------------------------------------------------------------------
// Downloader (qBittorrent + RSS/Torznab + SeaDex) & Kyomi Mobile Sync Types
// ---------------------------------------------------------------------------

export interface QbitStatus {
  installed: boolean;
  exePath: string | null;
  reachable: boolean;
  version: string | null;
  webuiUrl: string;
  authRequired: boolean;
  iniPath: string | null;
}

export interface QbitEpisodeProgress {
  anilistId: number;
  season: number;
  episode: number;
  progress: number;
  size: number;
  priority: number;
}

export interface QbitDownloadLive {
  infoHash: string;
  anilistId: number;
  relatedAnilistIds: number[];
  epKey: string | null;
  name: string;
  state: string;
  progress: number;
  dlspeed: number;
  upspeed: number;
  eta: number;
  size: number;
  numSeeds: number;
  numLeechs: number;
  savePath: string;
  completed: boolean;
  isBatch: boolean;
  batchMode: "all" | "range" | string;
  epStart: number | null;
  epEnd: number | null;
  totalEpisodesInTorrent: number;
  selectedEpisodesCount: number;
  completedEpisodesCount: number;
  pausedEpisodes: number[];
  activeEpisodes: number[];
  nextPriorityEpisode: number | null;
  nextPrioritySeason: number | null;
  episodeProgress: QbitEpisodeProgress[];
}

export interface AddDownloadReq {
  anilistId: number;
  epKey?: string | null;
  title: string;
  magnetOrUrl: string;
  fallbackMagnet?: string | null;
  infoHash?: string | null;
  libraryId?: number | null;
  customSaveFolder?: string | null;
  batchMode?: "all" | "range" | null;
  epStart?: number | null;
  epEnd?: number | null;
  selectedEpisodes?: number[] | null;
}

export interface ExpandBatchReq {
  anilistId: number;
  infoHash?: string | null;
  mode: "next_n" | "all_remaining" | "episodes";
  count?: number | null;
  episodes?: number[] | null;
}

export interface ExpandBatchReport {
  infoHash: string;
  unpausedEpisodes: number[];
  prioritizedEpisode: number | null;
  batchMode: string;
}

export interface IndexerRow {
  id: number;
  name: string;
  kind: "rss" | "torznab" | string;
  searchUrl: string;
  rssLatestUrl: string | null;
  hasApiKey: boolean;
  enabled: boolean;
  createdAt: number;
}

export interface SaveIndexerInput {
  id?: number | null;
  name: string;
  kind: string;
  searchUrl: string;
  rssLatestUrl?: string | null;
  apiKey?: string | null;
  enabled?: boolean;
}

export interface ReleaseCandidate {
  title: string;
  indexerName: string;
  downloadUrl: string;
  magnetUri: string | null;
  infoHash: string | null;
  size: number;
  seeders: number;
  leechers: number;
  pubDate: string | null;
  group: string | null;
  resolution: string | null;
  codec: string | null;
  isBatch: boolean;
  isDualAudio: boolean;
  isDubOnly: boolean;
  episode: number | null;
  version: number;
  isSeadexBest: boolean;
  isSeadexAlt: boolean;
  score: number;
}

export interface UpsertRssSubInput {
  anilistId: number;
  libraryId: number;
  targetFolder?: string | null;
  queryTerm: string;
  releaseGroup?: string | null;
  resolution?: string | null;
  excludeDub?: boolean;
  lastEpisodeQueued?: number;
  enabled?: boolean;
}

export interface MobileRemoteEpisode {
  videoName: string;
  episodeNumber: number | null;
  videoSizeBytes: number | null;
  subtitleName: string | null;
  subtitleSizeBytes: number | null;
  positionMs: number;
  durationMs: number;
  completed: boolean;
  updatedAt: number;
}

export interface MobileRemoteSeries {
  name: string;
  anilistId: number | null;
  episodes: MobileRemoteEpisode[];
}

export interface MobileStatus {
  reachable: boolean;
  baseUrl: string;
  protocolVersion: number;
  platform: string | null;
  deviceName: string | null;
  anilistConnected: boolean;
  totalFormatted: string;
  seriesCount: number;
  dictionaryCount: number;
  dictionaries: string[];
  series: MobileRemoteSeries[];
}

export interface MobileTransferProgress {
  fileName: string;
  seriesName: string;
  fileIndex: number;
  totalFiles: number;
  bytesSent: number;
  totalBytes: number;
  pct: number;
  batchBytesSent: number;
  batchTotalBytes: number;
  batchPct: number;
  mbps: number;
  etaSecs: number | null;
  epKey: string | null;
  deviceName: string | null;
  kind: "episodes" | "dictionaries" | string;
  stage:
    | "preparing"
    | "uploading"
    | "completed"
    | "skipped"
    | "syncing"
    | "done"
    | "cancelled"
    | "error"
    | string;
  message: string | null;
}

export interface MobileEpisodeTransferItem {
  epKey: string;
  videoPath: string;
  subtitlePath?: string | null;
}

export interface MobileSyncStateReport {
  protocolVersion: number;
  pulledProgress: number;
  pushedProgress: number;
  pulledWords: number;
  pushedWords: number;
  linkedAnilist: boolean;
  anilistWarning: string | null;
  syncError: string | null;
}

export interface MobileTransferReport {
  uploadedFiles: number;
  skippedFiles: number;
  syncError: string | null;
  syncReport: MobileSyncStateReport | null;
}

// ---------------------------------------------------------------------------
// Immersion, Dictionaries, AniList, Backup & Diagnostics Types
// ---------------------------------------------------------------------------

export interface FuriganaSegment {
  text: string;
  reading: string | null;
}

export interface PitchAccent {
  reading: string;
  downstep: number;
}

export interface DictionaryInfo {
  id: number;
  title: string;
  revision: string;
  kind: string;
  termCount: number;
  kanjiCount: number;
  metaCount: number;
  importedAt: number;
}

export interface DictProgressPayload {
  stage: string;
  message: string;
  percent: number;
}

export interface TermHit {
  expression: string;
  reading: string;
  furigana: FuriganaSegment[];
  matchedText: string;
  matchLen: number;
  deinflectionReasons: string[];
  definitionTags: string[];
  termTags: string[];
  rules: string[];
  glossaries: string[];
  dictionaryTitle: string;
  score: number;
  frequencies: string[];
  pitches: PitchAccent[];
  wordStatus: string | null;
  lookupCount: number;
}

export interface KanjiHit {
  character: string;
  onyomi: string[];
  kunyomi: string[];
  meanings: string[];
  tags: string[];
  stats: Record<string, string>;
  dictionaryTitle: string;
}

export interface LookupResult {
  matchedText: string;
  matchLen: number;
  terms: TermHit[];
  kanji: KanjiHit[];
}

export interface QuickDictOpenPayload {
  shortcut: string;
  corner: "bottom-right" | "top-right" | string;
  hideOnBlur: boolean;
}

export interface ImmersionContextItem {
  id: number;
  anilistId: number | null;
  epKey: string | null;
  animeTitle: string | null;
  coverUrl: string | null;
  coverPath: string | null;
  sentence: string;
  matchedSurface: string;
  positionSec: number | null;
  subStartSec: number | null;
  subEndSec: number | null;
  audioTrackIdx: number | null;
  videoPath: string | null;
  createdAt: number;
}

export interface ImmersionWordItem {
  id: number;
  expression: string;
  reading: string;
  matchedForms: string[];
  status: "learning" | "known" | "ignored" | string;
  lookupCount: number;
  firstSeenAt: number;
  lastSeenAt: number;
  furigana: FuriganaSegment[];
  glossaries: string[];
  pitches: PitchAccent[];
  frequencies: string[];
  posTags: string;
  srsIntervalDays: number;
  srsReps: number;
  nextReviewAt: number | null;
  lastReviewedAt: number | null;
  ankiNoteId: number | null;
  ankiMinedAt: number | null;
  contexts: ImmersionContextItem[];
}

export interface ImmersionDayPoint {
  dayKey: string;
  label: string;
  activeSeconds: number;
  lookupCount: number;
  wordsTracked: number;
  episodesCompleted: number;
}

export interface ImmersionAnimeSummary {
  anilistId: number;
  title: string;
  coverUrl: string | null;
  coverPath: string | null;
  activeSeconds: number;
  episodesWatched: number;
  wordsLookedUp: number;
}

export interface ImmersionSessionItem {
  id: number;
  dayKey: string;
  anilistId: number;
  epKey: string;
  sourceLabel: string;
  coverUrl: string | null;
  coverPath: string | null;
  activeSeconds: number;
  updatedAt: number;
}

export interface ImmersionOverview {
  todayImmersionSec: number;
  weekImmersionSec: number;
  monthImmersionSec: number;
  totalImmersionSec: number;
  dailyGoalMinutes: number;
  currentStreakDays: number;
  bestStreakDays: number;
  totalEpisodesCompleted: number;
  totalLookups: number;
  uniqueWordsCount: number;
  learningWordsCount: number;
  knownWordsCount: number;
  ignoredWordsCount: number;
  dueWordsCount: number;
  ankiMinedCount: number;
  dailyActivity: ImmersionDayPoint[];
  topAnime: ImmersionAnimeSummary[];
  recentSessions: ImmersionSessionItem[];
  words: ImmersionWordItem[];
  anilistImmersionList: string | null;
  anilistImmersionShowsCount: number;
}

export interface AnilistListOption {
  name: string;
  isCustomList: boolean;
  entryCount: number;
  totalEpisodes: number;
  estimatedHours: number;
}

export interface AnilistImmersionListsResponse {
  selectedList: string | null;
  syncedShowCount: number;
  syncedHours: number;
  lists: AnilistListOption[];
}

export interface AnilistAccount {
  connected: boolean;
  userId: number | null;
  userName: string | null;
  avatarUrl: string | null;
  lastSyncAt: number | null;
  autoScrobble: boolean;
  queuedCount: number;
  trackedCount: number;
  clientId: string;
}

export interface AnilistSyncReport {
  pulledSeries: number;
  pulledEpisodes: number;
  pushedSeries: number;
  flushedQueue: number;
  totalRemote: number;
}

export interface AnilistRemoteEntry {
  anilistId: number;
  status: string;
  progress: number;
  score: number | null;
  updatedAt: number;
}

export interface BackupLibrarySummary {
  name: string;
  folders: number;
}

export interface BackupSummary {
  path: string;
  createdAt: number;
  appVersion: string;
  format: number;
  settings: number;
  libraries: BackupLibrarySummary[];
  watched: number;
  showsWatched: number;
  progress: number;
  trackPrefs: number;
  manualMatches: number;
  indexers: number;
}

export interface ImportOptions {
  settings: boolean;
  libraries: boolean;
  history: boolean;
  trackPrefs: boolean;
  matches: boolean;
  indexers: boolean;
}

export interface ImportReport {
  settings: number;
  librariesAdded: number;
  foldersAdded: number;
  watchedAdded: number;
  progressAdded: number;
  trackPrefs: number;
  matches: number;
  matchesSkipped: number;
  indexersAdded: number;
}

export interface SafetyCopy {
  path: string;
  modified: number | null;
}

export interface Diagnostics {
  report: string;
  logPath: string;
  players: DetectedPlayer[];
  logTail: string[];
}

export interface DriveStorage {
  label: string;
  freeBytes: number;
  totalBytes: number;
  libraryBytes: number;
  folderCount: number;
}

export interface ShowStorageSummary {
  anilistId: number;
  titleEnglish: string | null;
  titleRomaji: string | null;
  titleNative: string | null;
  coverPath: string | null;
  coverUrl: string | null;
  totalBytes: number;
  watchedBytes: number;
  watchedCount: number;
  unwatchedBytes: number;
  unwatchedCount: number;
  extrasBytes: number;
  extrasCount: number;
  otherBytes: number;
  otherCount: number;
  protected: boolean;
}

export interface PendingAutoDeleteItem {
  fileId: number;
  anilistId: number;
  showTitle: string;
  epKey: string;
  fileName: string;
  size: number;
  deleteAfter: number;
  queuedAt: number;
}

export interface StorageOverview {
  drives: DriveStorage[];
  totalLibraryBytes: number;
  unwatchedBytes: number;
  watchedBytes: number;
  reclaimableWatchedBytes: number;
  reclaimableWatchedCount: number;
  extrasBytes: number;
  reclaimableExtrasBytes: number;
  reclaimableExtrasCount: number;
  otherBytes: number;
  artworkCacheBytes: number;
  shows: ShowStorageSummary[];
  pendingAutoDelete: PendingAutoDeleteItem[];
}

export interface ShowStorageDetail {
  anilistId: number;
  totalBytes: number;
  totalCount: number;
  watchedBytes: number;
  watchedCount: number;
  unwatchedBytes: number;
  unwatchedCount: number;
  extrasBytes: number;
  extrasCount: number;
  otherBytes: number;
  otherCount: number;
  protected: boolean;
  pendingAutoDelete: PendingAutoDeleteItem[];
}

export type DeleteScope =
  | { kind: "files"; fileIds: number[] }
  | { kind: "showWatched"; anilistId: number }
  | { kind: "showExtras"; anilistId: number }
  | { kind: "showAll"; anilistId: number }
  | { kind: "allWatched" }
  | { kind: "allExtras" };

export interface AffectedTorrent {
  infoHash: string;
  name: string;
  state: string;
  isComplete: boolean;
  partialBatch: boolean;
  matchedFileCount: number;
  totalFileCount: number;
}

export interface DeletePreview {
  videoCount: number;
  sidecarCount: number;
  totalBytes: number;
  deleteMode: "trash" | "permanent" | string;
  affectedTorrents: AffectedTorrent[];
  skippedProtectedShows: number;
  activePlaybackSkipped: number;
  sampleFiles: string[];
}

export interface DeleteReport {
  deletedVideos: number;
  deletedSidecars: number;
  freedBytes: number;
  prunedDirs: number;
  torrentsUpdated: number;
  failedPaths: string[];
  deleteMode: "trash" | "permanent" | string;
}

export interface ArtworkCacheClearReport {
  deletedFiles: number;
  freedBytes: number;
}

export interface JapaneseAudioResult {
  path: string;
  source: "cache" | "native" | "tts" | string;
}

export interface WordReviewResult {
  wordId: number;
  status: "learning" | "known" | string;
  srsReps: number;
  srsIntervalDays: number;
  nextReviewAt: number | null;
  lastReviewedAt: number;
}

export type StudyGameMode = "kana_full" | "kana_blitz" | "rush_kana" | "rush_vocab";

export interface SubmitStudyScoreInput {
  gameMode: StudyGameMode;
  presetKey: string;
  script: string;
  score: number;
  accuracyPct: number;
  totalItems: number;
  wrongCount: number;
  durationMs: number;
  avgMs: number;
  bestStreak?: number;
  waveReached?: number;
}

export interface StudyScoreRow {
  id: number;
  gameMode: StudyGameMode | string;
  presetKey: string;
  script: string;
  score: number;
  accuracyPct: number;
  totalItems: number;
  wrongCount: number;
  durationMs: number;
  avgMs: number;
  bestStreak: number;
  waveReached: number;
  createdAt: number;
}

export interface SubmitStudyScoreResult {
  entry: StudyScoreRow;
  isNewHighScore: boolean;
  rank: number;
  previousBest: number | null;
  leaderboard: StudyScoreRow[];
}

export interface StudyPersonalBest {
  gameMode: StudyGameMode | string;
  presetKey: string;
  bestScore: number;
  bestAccuracyPct: number;
  bestDurationMs: number;
  plays: number;
}

export interface StorageAutoDeleteEvent {
  anilistId: number;
  showTitle: string;
  epKey: string;
  freedBytes: number;
  deleteMode: "trash" | "permanent" | string;
}

export interface AnkiConfig {
  enabled: boolean;
  url: string;
  apiKey: string;
  deck: string;
  model: string;
  cardStyle: "vocab" | "sentence" | string;
  fieldMap: Record<string, string>;
  tags: string;
  allowDuplicates: boolean;
  includeScreenshot: boolean;
  includeSentenceAudio: boolean;
  includeWordAudio: boolean;
  audioPadMs: number;
  screenshotWidth: number;
  ffmpegPath: string;
  recapAfterSession: boolean;
}

export interface FfmpegInfo {
  path: string | null;
  source: "custom" | "managed" | "system" | "missing" | string;
  version: string | null;
}

export interface FfmpegProgressPayload {
  percent: number;
  downloadedMb: number;
  totalMb: number;
  stage: string;
}

export interface AnkiStatus {
  connected: boolean;
  version: number | null;
  error: string | null;
  decks: string[];
  models: string[];
  modelFields: string[];
  hasKyomiModel: boolean;
  ffmpeg: FfmpegInfo;
  config: AnkiConfig;
}

export interface MineCardRequest {
  wordId?: number | null;
  sessionId?: number | null;
  expression: string;
  reading: string;
  matchedSurface?: string | null;
  furigana?: FuriganaSegment[];
  glossaries?: string[];
  pitches?: PitchAccent[];
  frequencies?: string[];
  sentence?: string | null;
  anilistId?: number | null;
  epKey?: string | null;
  showTitle?: string | null;
  videoPath?: string | null;
  positionSec?: number | null;
  subStartSec?: number | null;
  subEndSec?: number | null;
  audioTrackIdx?: number | null;
  cardStyleOverride?: "vocab" | "sentence" | null;
  isTestCard?: boolean;
}

export interface MineCardResult {
  noteId: number;
  cardId: number;
  duplicate: boolean;
  cardStyle: "vocab" | "sentence" | string;
  deckName: string;
  modelName: string;
  hasScreenshot: boolean;
  hasSentenceAudio: boolean;
  hasWordAudio: boolean;
  warning: string | null;
}

export interface AnkiMinedCardItem {
  id: number;
  sessionId: number;
  wordId: number | null;
  ankiNoteId: number;
  deckName: string;
  modelName: string;
  cardStyle: "vocab" | "sentence" | string;
  expression: string;
  reading: string;
  sentence: string;
  meaning: string;
  anilistId: number | null;
  epKey: string | null;
  showTitle: string;
  screenshotFile: string | null;
  sentenceAudioFile: string | null;
  wordAudioFile: string | null;
  reviewed: boolean;
  createdAt: number;
}

export interface UpdateMinedCardInput {
  cardId: number;
  expression: string;
  reading: string;
  sentence: string;
  meaning: string;
  cardStyle: "vocab" | "sentence";
}

export interface CreateTemplateResult {
  deck: string;
  model: string;
  createdModel: boolean;
  fieldMap: Record<string, string>;
}

export interface AnkiSessionRecapEvent {
  sessionId: number;
  anilistId: number;
  epKey: string;
  count: number;
}

// ---------------------------------------------------------------------------
// Image helper
// ---------------------------------------------------------------------------

export function img(localPath: string | null | undefined, remoteUrl: string | null | undefined): string | null {
  if (localPath && isTauri()) {
    try {
      return convertFileSrc(localPath);
    } catch {
      /* fall back to remoteUrl */
    }
  }
  return remoteUrl ?? null;
}

// ---------------------------------------------------------------------------
// Tauri Command Client
// ---------------------------------------------------------------------------

export const api = {
  // Library & Playback
  listLibraries: () => invoke<Library[]>("list_libraries"),
  createLibrary: (name: string, folders: string[]) => invoke<number>("create_library", { name, folders }),
  renameLibrary: (id: number, name: string) => invoke<void>("rename_library", { id, name }),
  deleteLibrary: (id: number) => invoke<void>("delete_library", { id }),
  addFolder: (libraryId: number, path: string) => invoke<void>("add_folder", { libraryId, path }),
  removeFolder: (folderId: number) => invoke<void>("remove_folder", { folderId }),
  startScan: (libraryId: number | null = null) => invoke<void>("start_scan", { libraryId }),
  isScanning: () => invoke<boolean>("is_scanning"),
  getLibrary: (libraryId: number | null = null) => invoke<MediaCard[]>("get_library", { libraryId }),
  getUnmatched: () => invoke<UnmatchedGroup[]>("get_unmatched"),
  getMediaDetail: (anilistId: number) => invoke<MediaDetail>("get_media_detail", { anilistId }),
  setWatched: (anilistId: number, epKeys: string[], watched: boolean) =>
    invoke<void>("set_watched", { anilistId, epKeys, watched }),
  searchAnilist: (query: string) => invoke<SearchResult[]>("search_anilist", { query }),
  fixMatch: (newAnilistId: number, opts: { groupId?: number; fromAnilistId?: number }) =>
    invoke<void>("fix_match", {
      newAnilistId,
      groupId: opts.groupId ?? null,
      fromAnilistId: opts.fromAnilistId ?? null,
    }),
  refreshMedia: (anilistId: number) => invoke<void>("refresh_media", { anilistId }),
  openFile: (path: string) => invoke<void>("open_file", { path }),
  revealFile: (path: string) => invoke<void>("reveal_file", { path }),
  detectPlayers: () => invoke<DetectedPlayer[]>("detect_players"),
  playEpisode: (anilistId: number, epKey: string, path: string, startSec?: number | null) =>
    invoke<void>("play_episode", { anilistId, epKey, path, startSec: startSec ?? null }),
  getUpNext: (limit = 14) => invoke<UpNextItem[]>("get_up_next", { limit }),
  getNewEpisodes: (limit = 14) => invoke<UpNextItem[]>("get_new_episodes", { limit }),

  // Catalog & Calendar
  getSeasonalCalendar: (opts: { season?: string; year?: number; refresh?: boolean } = {}) =>
    invoke<SeasonalCalendar>("get_seasonal_calendar", {
      season: opts.season ?? null,
      year: opts.year ?? null,
      refresh: opts.refresh ?? false,
    }),
  browseCatalog: (opts: {
    search?: string | null;
    genre?: string | null;
    format?: string | null;
    status?: string | null;
    season?: string | null;
    year?: number | null;
    sort?: string | null;
    page?: number;
  }) => invoke<SeasonalItem[]>("browse_catalog", opts),
  searchPeople: (query: string) => invoke<PersonSearchResult[]>("search_people", { query }),
  getPersonWorks: (staffId: number) => invoke<PersonDetail>("get_person_works", { staffId }),

  // Subtitles & Jimaku
  previewSubtitleMatches: (anilistId: number, defaultLang = "ja") =>
    invoke<SubtitleMatchPreview>("preview_subtitle_matches", { anilistId, defaultLang }),
  applySubtitleMatches: (opts: {
    anilistId: number;
    mode: "link" | "rename";
    items: SubtitleMatchItem[];
    autoRetime: boolean;
  }) => invoke<SubtitleApplyReport>("apply_subtitle_matches", opts),
  retimeEpisodeSubtitle: (opts: { anilistId: number; epKey: string; subtitlePath: string }) =>
    invoke<RetimeReport>("retime_episode_subtitle", opts),
  removeLinkedSubtitle: (id: number) => invoke<void>("remove_linked_subtitle", { id }),
  jimakuSearch: (anilistId: number, episode: number | null = null, forceRefresh = false) =>
    invoke<JimakuSearchResponse>("jimaku_search", { anilistId, episode, forceRefresh }),
  jimakuDownload: (opts: {
    anilistId: number;
    epKey: string;
    fileName: string;
    fileUrl: string;
    autoRetime: boolean;
    stripBilingual?: boolean;
  }) => invoke<JimakuDownloadResult>("jimaku_download", opts),
  inspectLocalSubtitleFolder: (path: string) =>
    invoke<LocalSubtitleFolderStats>("inspect_local_subtitle_folder", { path }),
  syncLibrarySubtitles: () => invoke<number>("sync_library_subtitles"),

  // Immersion & Shared Yomitan Dictionaries
  lookupJapaneseAt: (text: string, charOffset: number) =>
    invoke<LookupResult>("lookup_japanese_at", { text, charOffset }),
  listDictionaries: () => invoke<DictionaryInfo[]>("list_dictionaries"),
  importYomitanDictionary: (zipPath: string) =>
    invoke<DictionaryInfo>("import_yomitan_dictionary", { zipPath }),
  downloadRecommendedDictionaries: () =>
    invoke<DictionaryInfo[]>("download_recommended_dictionaries"),
  removeDictionary: (id: number) => invoke<void>("remove_dictionary", { id }),
  recordWordLookup: (input: Record<string, unknown>) =>
    invoke<{ id: number; status: string; lookupCount: number }>("record_word_lookup", { input }),
  setWordStatus: (input: {
    expression: string;
    reading: string;
    status: string;
    matchedText?: string;
    furigana?: FuriganaSegment[];
    glossaries?: string[];
    pitches?: PitchAccent[];
    frequencies?: string[];
    posTags?: string;
    anilistId?: number | null;
    epKey?: string | null;
    sentence?: string | null;
    positionSec?: number | null;
  }) => invoke<{ id: number; status: string; lookupCount: number }>("set_word_status", { input }),
  deleteImmersionWord: (id: number) => invoke<void>("delete_immersion_word", { id }),
  getTrackedSurfaceForms: () => invoke<string[]>("get_tracked_surface_forms"),
  setImmersionDailyGoal: (minutes: number) =>
    invoke<number>("set_immersion_daily_goal", { minutes }),
  logManualImmersion: (opts: {
    minutes: number;
    label: string;
    anilistId?: number | null;
    epKey?: string | null;
  }) =>
    invoke<void>("log_manual_immersion", {
      minutes: opts.minutes,
      label: opts.label,
      anilistId: opts.anilistId ?? null,
      epKey: opts.epKey ?? null,
    }),
  getImmersionOverview: () => invoke<ImmersionOverview>("get_immersion_overview"),
  getAnilistImmersionLists: () =>
    invoke<AnilistImmersionListsResponse>("get_anilist_immersion_lists"),
  setAnilistImmersionList: (listName: string | null) =>
    invoke<AnilistImmersionListsResponse>("set_anilist_immersion_list", { listName }),

  // Settings, AniList, Backup & Diagnostics
  getPrefs: () => invoke<Record<string, string>>("get_prefs"),
  setPref: (key: string, value: string) => invoke<void>("set_pref", { key, value }),
  setMediaTrackPref: (anilistId: number, pref: MediaTrackPref | null) =>
    invoke<void>("set_media_track_pref", { anilistId, pref }),
  rebuildMetadata: () => invoke<void>("rebuild_metadata"),
  exportBackup: (path: string) => invoke<BackupSummary>("export_backup", { path }),
  previewBackup: (path: string) => invoke<BackupSummary>("preview_backup", { path }),
  importBackup: (path: string, options: ImportOptions) =>
    invoke<ImportReport>("import_backup", { path, options }),
  backupStatus: () => invoke<SafetyCopy[]>("backup_status"),
  getDiagnostics: () => invoke<Diagnostics>("get_diagnostics"),
  getAnilistAccount: () => invoke<AnilistAccount>("get_anilist_account"),
  anilistUpdateEntry: (opts: {
    anilistId: number;
    status?: string | null;
    progress?: number | null;
    score?: number | null;
  }) =>
    invoke<AnilistRemoteEntry>("anilist_update_entry", {
      anilistId: opts.anilistId,
      status: opts.status ?? null,
      progress: opts.progress ?? null,
      score: opts.score ?? null,
    }),
  anilistStartOauth: (clientId?: string | null) =>
    invoke<string>("anilist_start_oauth", { clientId: clientId ?? null }),
  anilistDisconnect: () => invoke<AnilistAccount>("anilist_disconnect"),
  anilistSyncNow: () => invoke<AnilistSyncReport>("anilist_sync_now"),
  setQuickDictShortcut: (enabled: boolean, shortcut: string) =>
    invoke<void>("set_quick_dict_shortcut", { enabled, shortcut }),
  toggleQuickDict: () => invoke<void>("toggle_quick_dict"),
  hideQuickDict: () => invoke<void>("hide_quick_dict"),

  // Downloader (qBittorrent + RSS/Torznab + SeaDex)
  qbitStatus: () => invoke<QbitStatus>("qbit_status"),
  qbitAutoConfigure: (port?: number) => invoke<QbitStatus>("qbit_auto_configure", { port: port ?? null }),
  qbitLaunch: () => invoke<QbitStatus>("qbit_launch"),
  qbitAddDownload: (req: AddDownloadReq) => invoke<string>("qbit_add_download", { req }),
  qbitListDownloads: () => invoke<QbitDownloadLive[]>("qbit_list_downloads"),
  qbitExpandBatch: (req: ExpandBatchReq) => invoke<ExpandBatchReport>("qbit_expand_batch", { req }),
  qbitDismissTracking: (infoHash: string) => invoke<void>("qbit_dismiss_tracking", { infoHash }),
  listIndexers: () => invoke<IndexerRow[]>("list_indexers"),
  saveIndexer: (input: SaveIndexerInput) => invoke<IndexerRow[]>("save_indexer", { input }),
  toggleIndexer: (id: number, enabled: boolean) => invoke<IndexerRow[]>("toggle_indexer", { id, enabled }),
  deleteIndexer: (id: number) => invoke<IndexerRow[]>("delete_indexer", { id }),
  testIndexer: (id: number) => invoke<number>("test_indexer", { id }),
  searchReleases: (anilistId: number, episode: number | null = null, customQuery: string | null = null) =>
    invoke<ReleaseCandidate[]>("search_releases", { anilistId, episode, customQuery }),
  listRssSubscriptions: () => invoke<RssSubscriptionRow[]>("list_rss_subscriptions"),
  upsertRssSubscription: (input: UpsertRssSubInput) =>
    invoke<RssSubscriptionRow>("upsert_rss_subscription", { input }),
  deleteRssSubscription: (anilistId: number) =>
    invoke<void>("delete_rss_subscription", { anilistId }),
  pollRssSubscriptionsNow: () => invoke<number>("poll_rss_subscriptions_now"),

  // 1-Click Send & Two-Way Sync with Kyomi Mobile (iOS & Android)
  mobileDiscover: (manualHint?: string | null) =>
    invoke<MobileStatus | null>("mobile_discover", { manualHint: manualHint ?? null }),
  mobileDiscoverAll: (manualHint?: string | null, onDevices?: (found: MobileStatus[]) => void) =>
    invoke<MobileStatus[]>("mobile_discover_all", {
      manualHint: manualHint ?? null,
      onDevices: new Channel<MobileStatus[]>(onDevices),
    }),
  mobileStatus: (overrideUrl?: string | null) =>
    invoke<MobileStatus | null>("mobile_status", { overrideUrl: overrideUrl ?? null }),
  mobileTransferEpisodes: (opts: {
    baseUrl: string;
    anilistId?: number | null;
    seriesTitle: string;
    items: MobileEpisodeTransferItem[];
    skipExisting?: boolean;
  }) => invoke<MobileTransferReport>("mobile_transfer_episodes", opts),
  mobileTransferDictionaries: (baseUrl: string) =>
    invoke<number>("mobile_transfer_dictionaries", { baseUrl }),
  mobileSyncState: (baseUrl: string) =>
    invoke<MobileSyncStateReport>("mobile_sync_state", { baseUrl }),
  mobileCancelTransfer: () => invoke<void>("mobile_cancel_transfer"),

  // Study Hub & Pronunciation Audio
  getJapaneseAudio: (text: string, reading?: string | null) =>
    invoke<JapaneseAudioResult>("get_japanese_audio", { text, reading: reading ?? null }),
  recordWordReview: (wordId: number, rating: "again" | "good" | "known") =>
    invoke<WordReviewResult>("record_word_review", { wordId, rating }),
  submitStudyScore: (input: SubmitStudyScoreInput) =>
    invoke<SubmitStudyScoreResult>("submit_study_score", { input }),
  getStudyLeaderboard: (gameMode: StudyGameMode, presetKey: string, limit = 10) =>
    invoke<StudyScoreRow[]>("get_study_leaderboard", { gameMode, presetKey, limit }),
  getStudyPersonalBests: (gameMode?: StudyGameMode | null) =>
    invoke<StudyPersonalBest[]>("get_study_personal_bests", { gameMode: gameMode ?? null }),

  // AnkiConnect Mining & Post-Session Recap
  ankiStatus: () => invoke<AnkiStatus>("anki_status"),
  ankiInstallFfmpeg: () => invoke<FfmpegInfo>("anki_install_ffmpeg"),
  ankiCreateKyomiTemplate: (cardStyle?: "vocab" | "sentence" | null) =>
    invoke<CreateTemplateResult>("anki_create_kyomi_template", { cardStyle: cardStyle ?? null }),
  ankiGetModelFields: (modelName: string) =>
    invoke<[string[], Record<string, string>]>("anki_get_model_fields", { modelName }),
  ankiMineWord: (req: MineCardRequest) => invoke<MineCardResult>("anki_mine_word", { req }),
  ankiGetSessionRecap: (sessionId: number) =>
    invoke<AnkiMinedCardItem[]>("anki_get_session_recap", { sessionId }),
  ankiGetRecentMined: (limit = 30) =>
    invoke<AnkiMinedCardItem[]>("anki_get_recent_mined", { limit }),
  ankiGetMediaDataUrl: (filename: string) =>
    invoke<string | null>("anki_get_media_data_url", { filename }),
  ankiUpdateMinedCard: (input: UpdateMinedCardInput) =>
    invoke<AnkiMinedCardItem>("anki_update_mined_card", { input }),
  ankiDeleteMinedCard: (cardId: number) =>
    invoke<void>("anki_delete_mined_card", { cardId }),
  ankiMarkRecapReviewed: (sessionId: number) =>
    invoke<void>("anki_mark_recap_reviewed", { sessionId }),
  ankiOpenInBrowser: (query: string) => invoke<void>("anki_open_in_browser", { query }),

  // Storage Management
  getStorageOverview: () => invoke<StorageOverview>("get_storage_overview"),
  getShowStorage: (anilistId: number) => invoke<ShowStorageDetail>("get_show_storage", { anilistId }),
  previewStorageDelete: (scope: DeleteScope) =>
    invoke<DeletePreview>("preview_storage_delete", { scope }),
  executeStorageDelete: (scope: DeleteScope, handleQbit: boolean) =>
    invoke<DeleteReport>("execute_storage_delete", { scope, handleQbit }),
  setMediaProtected: (anilistId: number, protectedFlag: boolean) =>
    invoke<void>("set_media_protected", { anilistId, protected: protectedFlag }),
  cancelPendingAutoDelete: (fileId: number | null = null) =>
    invoke<number>("cancel_pending_auto_delete", { fileId }),
  clearArtworkCache: () => invoke<ArtworkCacheClearReport>("clear_artwork_cache"),
};

// ---------------------------------------------------------------------------
// Tauri Event Listeners
// ---------------------------------------------------------------------------

async function safeListen<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  try {
    return await listen<T>(event, (ev) => cb(ev.payload));
  } catch {
    return () => {};
  }
}

export const events = {
  onLibraryChanged: (cb: () => void) => safeListen<void>("library-changed", cb),
  onScanProgress: (cb: (p: ScanProgress) => void) => safeListen<ScanProgress>("scan-progress", cb),
  onScanFinished: (cb: () => void) => safeListen<void>("scan-finished", cb),
  onScanError: (cb: (msg: string) => void) => safeListen<string>("scan-error", cb),
  onPlayback: (cb: (p: PlaybackEvent) => void) => safeListen<PlaybackEvent>("playback", cb),
  onAiringNotification: (cb: (n: AiringNotificationPayload) => void) =>
    safeListen<AiringNotificationPayload>("airing-notification", cb),
  onAnilistChanged: (cb: (acct: AnilistAccount) => void) =>
    safeListen<AnilistAccount>("anilist-changed", cb),
  onDictionaryProgress: (cb: (p: DictProgressPayload) => void) =>
    safeListen<DictProgressPayload>("dictionary-progress", cb),
  onImmersionChanged: (cb: () => void) => safeListen<void>("immersion-changed", cb),
  onQbitProgress: (cb: (list: QbitDownloadLive[]) => void) =>
    safeListen<QbitDownloadLive[]>("qbit-progress", cb),
  onMobileTransferProgress: (cb: (p: MobileTransferProgress) => void) =>
    safeListen<MobileTransferProgress>("mobile-transfer-progress", cb),
  onPrefsChanged: (cb: () => void) => safeListen<void>("prefs-changed", cb),
  onOpenSettings: (cb: (tab: string) => void) => safeListen<string>("open-settings", cb),
  onQuickDictOpen: (cb: (p: QuickDictOpenPayload) => void) =>
    safeListen<QuickDictOpenPayload>("quick-dict-open", cb),
  onQuickDictPrefs: (cb: (p: QuickDictOpenPayload) => void) =>
    safeListen<QuickDictOpenPayload>("quick-dict-prefs", cb),
  onQuickDictBlur: (cb: () => void) => safeListen<void>("quick-dict-blur", cb),
  onStorageAutoDeleted: (cb: (e: StorageAutoDeleteEvent) => void) =>
    safeListen<StorageAutoDeleteEvent>("storage-auto-deleted", cb),
  onAnkiSessionRecap: (cb: (e: AnkiSessionRecapEvent) => void) =>
    safeListen<AnkiSessionRecapEvent>("anki-session-recap", cb),
  onAnkiFfmpegProgress: (cb: (e: FfmpegProgressPayload) => void) =>
    safeListen<FfmpegProgressPayload>("anki-ffmpeg-progress", cb),
};
