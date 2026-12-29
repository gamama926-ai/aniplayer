import { TTLCache } from "../utils/cache";
import { fetchJson } from "../utils/http";
import type { TimeRange } from "../utils/subtitles";

const BASE_URL = "https://anilibria.top/api/v1";
const ASSET_HOST = "https://anilibria.top";

const releaseCache = new TTLCache<AniLibertyRelease>(200);
const latestCache = new TTLCache<AniLibertySummary[]>(20);
const searchCache = new TTLCache<AniLibertySummary[]>(200);

export interface AniLibertySummary {
  id: number;
  malId: number | null;
  shikimoriId: number | null;
  titleRu: string;
  titleEn: string | null;
  alias: string | null;
  poster: string | null;
  year: number | null;
  type: string | null;
  rating: number | null;
  episodesCount: number | null;
  description: string | null;
  genres: string[];
}

export interface AniLibertyEpisode {
  ordinal: number;
  name: string | null;
  duration: number | null;
  preview: string | null;
  opening: TimeRange | null;
  ending: TimeRange | null;
  hls: {
    "1080": string | null;
    "720": string | null;
    "480": string | null;
  };
  proxiedHls: {
    "1080": string | null;
    "720": string | null;
    "480": string | null;
  };
}

export interface AniLibertyRelease extends AniLibertySummary {
  episodes: AniLibertyEpisode[];
}

interface RawPoster {
  src?: string | null;
  preview?: string | null;
  thumbnail?: string | null;
  optimized?: {
    src?: string | null;
    preview?: string | null;
    thumbnail?: string | null;
  } | null;
}

interface RawTimeRange {
  start?: number | null;
  stop?: number | null;
}

interface RawEpisode {
  ordinal?: number;
  sort_order?: number;
  name?: string | null;
  duration?: number | null;
  preview?: RawPoster | null;
  opening?: RawTimeRange | null;
  ending?: RawTimeRange | null;
  hls_1080?: string | null;
  hls_720?: string | null;
  hls_480?: string | null;
}

interface RawRelease {
  id: number;
  type?: { value?: string; description?: string } | null;
  year?: number | null;
  name?: { main?: string | null; english?: string | null; alternative?: string | null } | null;
  alias?: string | null;
  shikimori?: { id?: number | null; rating?: number | null } | null;
  mal?: { id?: number | null; rating?: number | null } | null;
  rating?: { average?: number | null } | null;
  poster?: RawPoster | null;
  description?: string | null;
  episodes_total?: number | null;
  genres?: { name?: string }[] | null;
  episodes?: RawEpisode[] | null;
}

function absAsset(path: string | null | undefined): string | null {
  if (!path) return null;
  if (/^https?:\/\//i.test(path)) return path;
  return `${ASSET_HOST}${path.startsWith("/") ? "" : "/"}${path}`;
}

function proxyUrl(url: string | null | undefined): string | null {
  if (!url) return null;
  return `/api/proxy/hls?url=${encodeURIComponent(url)}`;
}

function normalizeTimeRange(raw: RawTimeRange | null | undefined): TimeRange | null {
  if (!raw) return null;
  const start = Number(raw.start);
  const stop = Number(raw.stop);
  if (!Number.isFinite(start) || !Number.isFinite(stop) || stop <= start) return null;
  return { start, stop };
}

function normalizeSummary(raw: RawRelease): AniLibertySummary {
  const posterPath =
    raw.poster?.optimized?.src ||
    raw.poster?.src ||
    raw.poster?.optimized?.preview ||
    raw.poster?.preview;

  const rawRating = raw.shikimori?.rating || raw.mal?.rating || raw.rating?.average || null;
  return {
    id: raw.id,
    malId: raw.mal?.id ?? raw.shikimori?.id ?? null,
    shikimoriId: raw.shikimori?.id ?? raw.mal?.id ?? null,
    titleRu: raw.name?.main || raw.name?.english || "Без названия",
    titleEn: raw.name?.english || null,
    alias: raw.alias || null,
    poster: absAsset(posterPath),
    year: raw.year ?? null,
    type: raw.type?.value || raw.type?.description || null,
    rating: rawRating ? Number(rawRating.toFixed(1)) : null,
    episodesCount: raw.episodes?.length || raw.episodes_total || null,
    description: raw.description || null,
    genres: (raw.genres || []).map((g) => g.name || "").filter(Boolean),
  };
}

export async function getLatestReleases(limit = 16): Promise<AniLibertySummary[]> {
  return latestCache.getOrSet(`latest:${limit}`, 5 * 60 * 1000, async () => {
    const raw = await fetchJson<RawRelease[]>(
      `${BASE_URL}/anime/releases/latest?limit=${limit}`
    );
    return (Array.isArray(raw) ? raw : []).map(normalizeSummary);
  });
}

export async function searchReleases(query: string): Promise<AniLibertySummary[]> {
  const q = query.trim();
  if (!q) return [];
  return searchCache.getOrSet(`search:${q.toLowerCase()}`, 5 * 60 * 1000, async () => {
    const raw = await fetchJson<RawRelease[]>(
      `${BASE_URL}/app/search/releases?query=${encodeURIComponent(q)}`
    );
    return (Array.isArray(raw) ? raw : []).map(normalizeSummary);
  });
}

export async function getReleaseById(id: number): Promise<AniLibertyRelease> {
  return releaseCache.getOrSet(`release:${id}`, 5 * 60 * 1000, async () => {
    const raw = await fetchJson<RawRelease>(`${BASE_URL}/anime/releases/${id}`);
    const summary = normalizeSummary(raw);
    const episodes: AniLibertyEpisode[] = (raw.episodes || [])
      .map((ep) => {
        const previewPath =
          ep.preview?.optimized?.preview ||
          ep.preview?.optimized?.src ||
          ep.preview?.preview ||
          ep.preview?.src;
        const h1080 = ep.hls_1080 || null;
        const h720 = ep.hls_720 || null;
        const h480 = ep.hls_480 || null;
        return {
          ordinal: ep.ordinal ?? ep.sort_order ?? 1,
          name: ep.name || null,
          duration: ep.duration ?? null,
          preview: absAsset(previewPath),
          opening: normalizeTimeRange(ep.opening),
          ending: normalizeTimeRange(ep.ending),
          hls: { "1080": h1080, "720": h720, "480": h480 },
          proxiedHls: {
            "1080": proxyUrl(h1080),
            "720": proxyUrl(h720),
            "480": proxyUrl(h480),
          },
        };
      })
      .filter((ep) => ep.hls["1080"] || ep.hls["720"] || ep.hls["480"])
      .sort((a, b) => a.ordinal - b.ordinal);

    return {
      ...summary,
      episodesCount: episodes.length || summary.episodesCount,
      episodes,
    };
  });
}

export async function checkAniLibertyHealth(): Promise<boolean> {
  try {
    const res = await fetchJson<RawRelease[]>(`${BASE_URL}/anime/releases/latest?limit=1`, {
      timeoutMs: 6000,
    });
    return Array.isArray(res) && res.length > 0;
  } catch {
    return false;
  }
}
