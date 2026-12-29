import { TTLCache } from "../utils/cache";
import { fetchText } from "../utils/http";
import { parseChaptersVtt, type TimeRange } from "../utils/subtitles";

export const ANIZONE_BASE = "https://anizone.to";
const ANIZONE_REFERER = `${ANIZONE_BASE}/`;

const searchCache = new TTLCache<AniZoneSearchResult[]>(200);
const episodesCache = new TTLCache<AniZoneEpisodesResult>(200);
const streamCache = new TTLCache<AniZoneStreamResult>(300);

export interface AniZoneSearchResult {
  slug: string;
  titleEn: string;
  titleRu: string | null;
  allTitles: string[];
  poster: string | null;
  year: number | null;
  type: string | null;
  episodeCount: number | null;
}

export interface AniZoneEpisode {
  number: number;
  id: string;
  slug: string;
  title: string;
  summary: string | null;
  duration: string | null;
  snapshot: string | null;
}

export interface AniZoneEpisodesResult {
  slug: string;
  totalCount: number;
  episodes: AniZoneEpisode[];
}

export interface AniZoneAudioTrack {
  name: string;
  language: string;
  isDefault: boolean;
}

export interface AniZoneSubtitle {
  title: string;
  language: string;
  format: string;
  isDefault: boolean;
  isForced: boolean;
  url: string;
  proxiedUrl: string;
}

export interface AniZoneStreamResult {
  provider: "anizone";
  slug: string;
  epSlug: string;
  masterUrl: string;
  rawMasterUrl: string;
  snapshot: string | null;
  audioTracks: {
    hasEngDub: boolean;
    hasJapanese: boolean;
    tracks: AniZoneAudioTrack[];
  };
  qualities: number[];
  subtitles: AniZoneSubtitle[];
  opening: TimeRange | null;
  ending: TimeRange | null;
}

interface RawSearchItem {
  slug: string;
  cover?: string | null;
  main_title?: string | null;
  title_list?: Record<string, string> | null;
  type?: string | null;
  start_year?: number | null;
  episode_count?: number | null;
}

interface RawEpisodeItem {
  slug: string;
  title_list?: Record<string, string> | null;
  summary?: string | null;
  type?: string | null;
  duration?: string | null;
  snapshot?: string | null;
}

interface RawVidstackConfig {
  src?: string;
  snapshot?: string | null;
  chapter?: string | null;
  subtitles?: {
    title?: string;
    format?: string;
    language?: string;
    default?: boolean;
    forced?: string | boolean;
    file?: string;
  }[];
}

function decodeJsSingleQuotedJson<T>(literal: string): T {
  // Decode JS single-quoted string literal into raw JSON text, then parse JSON.
  const asDoubleQuoted =
    '"' +
    literal.replace(/\\(.)|"/g, (match, escaped: string | undefined) => {
      if (escaped === "'") return "'";
      if (match === '"') return '\\"';
      return match;
    }) +
    '"';
  const jsonText = JSON.parse(asDoubleQuoted) as string;
  return JSON.parse(jsonText) as T;
}

function extractJsonParseCall<T>(html: string, markerRegex: RegExp): T | null {
  const match = html.match(markerRegex);
  if (!match || !match[1]) return null;
  try {
    return decodeJsSingleQuotedJson<T>(match[1]);
  } catch (err) {
    console.error("[anizone] Failed to decode embedded JSON:", err);
    return null;
  }
}

function parseMasterAudioTracks(m3u8Text: string): {
  hasEngDub: boolean;
  hasJapanese: boolean;
  tracks: AniZoneAudioTrack[];
} {
  const tracks: AniZoneAudioTrack[] = [];
  const lines = m3u8Text.split(/\r?\n/);

  for (const line of lines) {
    if (!line.startsWith("#EXT-X-MEDIA:") || !line.includes("TYPE=AUDIO")) continue;
    const nameMatch = line.match(/NAME="([^"]*)"/);
    const langMatch = line.match(/LANGUAGE="([^"]*)"/);
    const defaultMatch = line.match(/DEFAULT=(YES|NO)/i);
    tracks.push({
      name: nameMatch?.[1] || langMatch?.[1] || "Audio",
      language: (langMatch?.[1] || "").toLowerCase(),
      isDefault: defaultMatch?.[1]?.toUpperCase() === "YES",
    });
  }

  const hasEngDub = tracks.some(
    (t) =>
      t.language === "en" ||
      t.language.startsWith("en-") ||
      /\benglish\b/i.test(t.name)
  );
  const hasJapanese = tracks.some(
    (t) =>
      t.language === "ja" ||
      t.language === "jp" ||
      t.language.startsWith("ja-") ||
      /\bjapanese\b/i.test(t.name)
  );

  return { hasEngDub, hasJapanese, tracks };
}

function parseMasterQualities(m3u8Text: string): number[] {
  const heights = new Set<number>();
  const matches = m3u8Text.matchAll(/RESOLUTION=\d+x(\d+)/gi);
  for (const m of matches) {
    const h = Number(m[1]);
    if (Number.isInteger(h) && h > 0) heights.add(h);
  }
  return Array.from(heights).sort((a, b) => b - a);
}

export async function searchAniZone(query: string): Promise<AniZoneSearchResult[]> {
  const q = query.trim();
  if (!q) return [];
  return searchCache.getOrSet(`search:${q.toLowerCase()}`, 10 * 60 * 1000, async () => {
    const html = await fetchText(
      `${ANIZONE_BASE}/anime?search=${encodeURIComponent(q)}`,
      { timeoutMs: 12000 }
    );
    const items =
      extractJsonParseCall<RawSearchItem[]>(
        html,
        /items:\s*JSON\.parse\('((?:\\.|[^'\\])*)'\)/
      ) || [];

    return items
      .filter((item) => Boolean(item.slug))
      .map((item) => {
        const titleList = item.title_list || {};
        const allTitles = Array.from(
          new Set(
            [item.main_title, titleList["1"], titleList["5"], titleList["6"], ...Object.values(titleList)]
              .filter((t): t is string => Boolean(t && t.trim()))
              .map((t) => t.trim())
          )
        );
        return {
          slug: item.slug,
          titleEn: titleList["1"] || item.main_title || titleList["5"] || item.slug,
          titleRu: titleList["6"] || null,
          allTitles,
          poster: item.cover || null,
          year: item.start_year ?? null,
          type: item.type || null,
          episodeCount: item.episode_count ?? null,
        };
      });
  });
}

export async function getAniZoneEpisodes(
  slug: string,
  expectedCount?: number
): Promise<AniZoneEpisodesResult> {
  const cacheKey = `eps:${slug}:${expectedCount || 0}`;
  return episodesCache.getOrSet(cacheKey, 10 * 60 * 1000, async () => {
    const html = await fetchText(`${ANIZONE_BASE}/anime/${encodeURIComponent(slug)}`, {
      timeoutMs: 12000,
    });

    const rawItems =
      extractJsonParseCall<RawEpisodeItem[]>(
        html,
        /items:\s*JSON\.parse\('((?:\\.|[^'\\])*)'\)/
      ) || [];

    const countMatch = html.match(/(\d+)\s+Episodes?/i);
    const htmlCount = countMatch ? Number(countMatch[1]) : 0;

    const regularItems = rawItems.filter(
      (item) => !item.type || item.type === "Regular Episode"
    );
    const chosen = regularItems.length > 0 ? regularItems : rawItems;

    const epMap = new Map<number, AniZoneEpisode>();
    for (const item of chosen) {
      const num = parseFloat(item.slug);
      if (!Number.isFinite(num) || num <= 0) continue;
      const titleList = item.title_list || {};
      const title =
        titleList["1"] || titleList["5"] || titleList["6"] || `Episode ${item.slug}`;
      epMap.set(num, {
        number: num,
        id: `${slug}/${item.slug}`,
        slug: item.slug,
        title,
        summary: item.summary || null,
        duration: item.duration || null,
        snapshot: item.snapshot || null,
      });
    }

    const maxParsed = epMap.size ? Math.max(...epMap.keys()) : 0;
    const totalCount = Math.max(htmlCount, expectedCount || 0, Math.floor(maxParsed));

    // AniZone paginates episode listings at 24 items; fill remaining episode slugs 1..totalCount
    if (totalCount > 0 && totalCount <= 2000) {
      for (let i = 1; i <= totalCount; i++) {
        if (!epMap.has(i)) {
          epMap.set(i, {
            number: i,
            id: `${slug}/${i}`,
            slug: String(i),
            title: `Episode ${i}`,
            summary: null,
            duration: null,
            snapshot: null,
          });
        }
      }
    }

    const episodes = Array.from(epMap.values()).sort((a, b) => a.number - b.number);
    return {
      slug,
      totalCount: episodes.length || totalCount,
      episodes,
    };
  });
}

export async function getAniZoneStream(
  slug: string,
  epSlug: string
): Promise<AniZoneStreamResult> {
  const key = `stream:${slug}:${epSlug}`;
  return streamCache.getOrSet(key, 5 * 60 * 1000, async () => {
    const html = await fetchText(
      `${ANIZONE_BASE}/anime/${encodeURIComponent(slug)}/${encodeURIComponent(epSlug)}`,
      { timeoutMs: 12000 }
    );

    const cfg = extractJsonParseCall<RawVidstackConfig>(
      html,
      /vidstackPlayer\(JSON\.parse\('((?:\\.|[^'\\])*)'\)\)/
    );
    if (!cfg?.src) {
      throw new Error(`No stream found on AniZone for ${slug}/${epSlug}`);
    }

    const rawMasterUrl = cfg.src;
    const [m3u8Res, chapterRes] = await Promise.allSettled([
      fetchText(rawMasterUrl, {
        headers: { Referer: ANIZONE_REFERER },
        timeoutMs: 10000,
      }),
      cfg.chapter
        ? fetchText(cfg.chapter, {
            headers: { Referer: ANIZONE_REFERER },
            timeoutMs: 8000,
          })
        : Promise.resolve(""),
    ]);

    const audioTracks =
      m3u8Res.status === "fulfilled"
        ? parseMasterAudioTracks(m3u8Res.value)
        : { hasEngDub: false, hasJapanese: true, tracks: [] };
    const qualities =
      m3u8Res.status === "fulfilled"
        ? parseMasterQualities(m3u8Res.value)
        : [];

    const chapters =
      chapterRes.status === "fulfilled" && chapterRes.value
        ? parseChaptersVtt(chapterRes.value)
        : { opening: null, ending: null };

    const subtitles: AniZoneSubtitle[] = (cfg.subtitles || [])
      .filter((s) => Boolean(s.file))
      .map((s) => {
        const fileUrl = s.file!;
        const isForced =
          s.forced === true || String(s.forced || "").toLowerCase() === "yes";
        return {
          title: s.title || s.language || "Subtitle",
          language: (s.language || "und").toLowerCase(),
          format: (s.format || "ass").toLowerCase(),
          isDefault: Boolean(s.default),
          isForced,
          url: fileUrl,
          proxiedUrl: `/api/proxy/sub?url=${encodeURIComponent(fileUrl)}&referer=${encodeURIComponent(ANIZONE_REFERER)}`,
        };
      });

    return {
      provider: "anizone",
      slug,
      epSlug,
      masterUrl: `/api/proxy/hls?url=${encodeURIComponent(rawMasterUrl)}&referer=${encodeURIComponent(ANIZONE_REFERER)}`,
      rawMasterUrl,
      snapshot: cfg.snapshot || null,
      audioTracks,
      qualities,
      subtitles,
      opening: chapters.opening,
      ending: chapters.ending,
    };
  });
}

export async function checkAniZoneHealth(): Promise<boolean> {
  try {
    const html = await fetchText(`${ANIZONE_BASE}/anime?search=frieren`, {
      timeoutMs: 7000,
    });
    return html.includes("vidstack") || html.includes("items: JSON.parse");
  } catch {
    return false;
  }
}
