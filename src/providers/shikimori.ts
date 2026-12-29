import { TTLCache } from "../utils/cache";
import { fetchJson } from "../utils/http";

const BASE_URL = "https://shikimori.io/api";
const ASSET_HOST = "https://shikimori.io";
const SHIKI_UA = "AnimePlayerLocal/1.0";

const cache = new TTLCache<unknown>(200);

export interface ShikimoriAnime {
  id: number;
  titleEn: string;
  titleRu: string | null;
  poster: string | null;
  year: number | null;
  type: string | null;
  rating: number | null;
  episodesCount: number | null;
  description: string | null;
  genres: string[];
}

interface RawShikimori {
  id: number;
  name: string;
  russian?: string | null;
  image?: { original?: string | null; preview?: string | null } | null;
  kind?: string | null;
  score?: string | number | null;
  episodes?: number | null;
  episodes_aired?: number | null;
  aired_on?: string | null;
  description?: string | null;
  genres?: { russian?: string; name?: string }[] | null;
}

function absImage(path: string | null | undefined): string | null {
  if (!path) return null;
  if (/^https?:\/\//i.test(path)) return path;
  return `${ASSET_HOST}${path.startsWith("/") ? "" : "/"}${path}`;
}

function cleanBbcode(text: string | null | undefined): string | null {
  if (!text) return null;
  return text
    .replace(/\[character=\d+\](.*?)\[\/character\]/gi, "$1")
    .replace(/\[anime=\d+\](.*?)\[\/anime\]/gi, "$1")
    .replace(/\[url=[^\]]*\](.*?)\[\/url\]/gi, "$1")
    .replace(/\[\/?[a-z]+(?:=[^\]]*)?\]/gi, "")
    .trim();
}

function normalize(raw: RawShikimori): ShikimoriAnime {
  const yearMatch = raw.aired_on?.match(/^(\d{4})/);
  const scoreNum = raw.score ? Number(raw.score) : 0;
  return {
    id: raw.id,
    titleEn: raw.name,
    titleRu: raw.russian || null,
    poster: absImage(raw.image?.original || raw.image?.preview),
    year: yearMatch ? Number(yearMatch[1]) : null,
    type: raw.kind ? raw.kind.toUpperCase() : null,
    rating: scoreNum > 0 ? Number(scoreNum.toFixed(1)) : null,
    episodesCount: raw.episodes || raw.episodes_aired || null,
    description: cleanBbcode(raw.description),
    genres: (raw.genres || [])
      .map((g) => g.russian || g.name || "")
      .filter(Boolean),
  };
}

export async function searchShikimori(query: string, limit = 12): Promise<ShikimoriAnime[]> {
  const q = query.trim();
  if (!q) return [];
  return cache.getOrSet(`search:${q.toLowerCase()}:${limit}`, 10 * 60 * 1000, async () => {
    const raw = await fetchJson<RawShikimori[]>(
      `${BASE_URL}/animes?search=${encodeURIComponent(q)}&limit=${limit}&order=popularity`,
      { headers: { "User-Agent": SHIKI_UA }, timeoutMs: 8000 }
    );
    return (Array.isArray(raw) ? raw : []).map(normalize);
  }) as Promise<ShikimoriAnime[]>;
}

export async function getShikimoriById(id: number): Promise<ShikimoriAnime | null> {
  return cache.getOrSet(`id:${id}`, 15 * 60 * 1000, async () => {
    const raw = await fetchJson<RawShikimori>(`${BASE_URL}/animes/${id}`, {
      headers: { "User-Agent": SHIKI_UA },
      timeoutMs: 8000,
    });
    return raw?.id ? normalize(raw) : null;
  }) as Promise<ShikimoriAnime | null>;
}

export async function checkShikimoriHealth(): Promise<boolean> {
  try {
    const res = await searchShikimori("naruto", 1);
    return res.length > 0;
  } catch {
    return false;
  }
}
