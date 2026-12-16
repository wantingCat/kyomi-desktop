import { api, type EpisodeRow, type MediaDetail } from "./api";

const MAX_CACHE_ENTRIES = 32;
const detailLru = new Map<number, MediaDetail>();

export function getCachedMediaDetail(anilistId: number): MediaDetail | undefined {
  const hit = detailLru.get(anilistId);
  if (!hit) return undefined;
  detailLru.delete(anilistId);
  detailLru.set(anilistId, hit);
  return hit;
}

export function setCachedMediaDetail(detail: MediaDetail): void {
  if (detailLru.has(detail.anilistId)) {
    detailLru.delete(detail.anilistId);
  }
  detailLru.set(detail.anilistId, detail);
  while (detailLru.size > MAX_CACHE_ENTRIES) {
    const oldestKey = detailLru.keys().next().value;
    if (oldestKey === undefined) break;
    detailLru.delete(oldestKey);
  }
}

export function clearCachedMediaDetails(): void {
  detailLru.clear();
}

export function invalidateCachedMediaDetail(anilistId: number): void {
  detailLru.delete(anilistId);
}

export async function getCachedOrLoadMediaDetail(
  anilistId: number,
  forceRefresh = false,
): Promise<MediaDetail> {
  if (!forceRefresh) {
    const cached = getCachedMediaDetail(anilistId);
    if (cached) return cached;
  }
  const loaded = await api.getMediaDetail(anilistId);
  setCachedMediaDetail(loaded);
  return loaded;
}

/** An episode left part-way through wins over the first unwatched local episode, then first unwatched airing/missing episode. */
export function computeNextUp(
  detail: MediaDetail | null | undefined,
  includeMissing = false,
): EpisodeRow | null {
  if (!detail) return null;
  const regular = detail.episodeList.filter((e) => !e.isSpecial);
  if (detail.anilistStatus === "REPEATING") {
    const next = (detail.anilistProgress ?? 0) + 1;
    return regular.find((e) => e.number === next && (includeMissing || e.files.length > 0)) ?? null;
  }
  return (
    regular.find((e) => !e.watchedAt && e.files.length > 0 && (e.progressPos ?? 0) > 0) ??
    regular.find((e) => !e.watchedAt && e.files.length > 0) ??
    (includeMissing
      ? (regular.find((e) => !e.watchedAt && e.number > (detail.anilistProgress ?? 0)) ??
          regular[0] ??
          null)
      : null)
  );
}
