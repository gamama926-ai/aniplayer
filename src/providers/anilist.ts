import { TTLCache } from "../utils/cache";
import { fetchJson } from "../utils/http";

const ENDPOINT = "https://graphql.anilist.co";
const cache = new TTLCache<unknown>(200);

export interface AniListMedia {
  id: number;
  idMal: number | null;
  titleRomaji: string | null;
  titleEn: string | null;
  titleNative: string | null;
  poster: string | null;
  banner: string | null;
  year: number | null;
  format: string | null;
  episodes: number | null;
  rating: number | null;
  genres: string[];
  description: string | null;
}

interface RawMedia {
  id: number;
  idMal?: number | null;
  title?: { romaji?: string | null; english?: string | null; native?: string | null } | null;
  coverImage?: { extraLarge?: string | null; large?: string | null } | null;
  bannerImage?: string | null;
  seasonYear?: number | null;
  format?: string | null;
  episodes?: number | null;
  averageScore?: number | null;
  genres?: string[] | null;
  description?: string | null;
}

const MEDIA_FIELDS = `
  id
  idMal
  title { romaji english native }
  coverImage { extraLarge large }
  bannerImage
  seasonYear
  format
  episodes
  averageScore
  genres
  description(asHtml: false)
`;

function cleanDescription(text: string | null | undefined): string | null {
  if (!text) return null;
  return text.replace(/<[^>]+>/g, "").replace(/\n{3,}/g, "\n\n").trim();
}

function normalizeMedia(raw: RawMedia): AniListMedia {
  return {
    id: raw.id,
    idMal: raw.idMal ?? null,
    titleRomaji: raw.title?.romaji ?? null,
    titleEn: raw.title?.english ?? null,
    titleNative: raw.title?.native ?? null,
    poster: raw.coverImage?.extraLarge || raw.coverImage?.large || null,
    banner: raw.bannerImage || null,
    year: raw.seasonYear ?? null,
    format: raw.format || null,
    episodes: raw.episodes ?? null,
    rating: raw.averageScore ? Number((raw.averageScore / 10).toFixed(1)) : null,
    genres: raw.genres || [],
    description: cleanDescription(raw.description),
  };
}

async function queryAniList<T>(query: string, variables: Record<string, unknown>): Promise<T> {
  const res = await fetchJson<{ data: T }>(ENDPOINT, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ query, variables }),
    timeoutMs: 10000,
  });
  return res.data;
}

export async function getTrending(perPage = 16): Promise<AniListMedia[]> {
  return cache.getOrSet(`trending:${perPage}`, 10 * 60 * 1000, async () => {
    const data = await queryAniList<{ Page: { media: RawMedia[] } }>(
      `query ($perPage: Int) {
        Page(page: 1, perPage: $perPage) {
          media(type: ANIME, sort: TRENDING_DESC) {
            ${MEDIA_FIELDS}
          }
        }
      }`,
      { perPage }
    );
    return (data?.Page?.media || []).map(normalizeMedia);
  }) as Promise<AniListMedia[]>;
}

export async function searchAnime(query: string, perPage = 12): Promise<AniListMedia[]> {
  const q = query.trim();
  if (!q) return [];
  return cache.getOrSet(`search:${q.toLowerCase()}:${perPage}`, 5 * 60 * 1000, async () => {
    const data = await queryAniList<{ Page: { media: RawMedia[] } }>(
      `query ($search: String, $perPage: Int) {
        Page(page: 1, perPage: $perPage) {
          media(search: $search, type: ANIME, sort: POPULARITY_DESC) {
            ${MEDIA_FIELDS}
          }
        }
      }`,
      { search: q, perPage }
    );
    return (data?.Page?.media || []).map(normalizeMedia);
  }) as Promise<AniListMedia[]>;
}

export async function getAnimeByMalId(malId: number): Promise<AniListMedia | null> {
  return cache.getOrSet(`mal:${malId}`, 15 * 60 * 1000, async () => {
    const data = await queryAniList<{ Media: RawMedia | null }>(
      `query ($idMal: Int) {
        Media(idMal: $idMal, type: ANIME) {
          ${MEDIA_FIELDS}
        }
      }`,
      { idMal: malId }
    );
    return data?.Media ? normalizeMedia(data.Media) : null;
  }) as Promise<AniListMedia | null>;
}

export async function getAnimeById(id: number): Promise<AniListMedia | null> {
  return cache.getOrSet(`id:${id}`, 15 * 60 * 1000, async () => {
    const data = await queryAniList<{ Media: RawMedia | null }>(
      `query ($id: Int) {
        Media(id: $id, type: ANIME) {
          ${MEDIA_FIELDS}
        }
      }`,
      { id }
    );
    return data?.Media ? normalizeMedia(data.Media) : null;
  }) as Promise<AniListMedia | null>;
}

export async function checkAniListHealth(): Promise<boolean> {
  try {
    const list = await getTrending(1);
    return list.length > 0;
  } catch {
    return false;
  }
}
