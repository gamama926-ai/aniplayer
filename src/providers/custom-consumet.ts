import { fetchJson, titleSimilarity } from "../utils/http";

export interface CustomConsumetEpisodes {
  provider: "custom-consumet";
  animeId: string;
  matchedTitle: string;
  episodes: { number: number; id: string; title: string }[];
}

export interface CustomConsumetStream {
  provider: "custom-consumet";
  masterUrl: string;
  rawMasterUrl: string;
  subtitles: { title: string; language: string; proxiedUrl: string }[];
}

function cleanBaseUrl(url: string): string {
  return url.trim().replace(/\/+$/, "");
}

export async function getCustomConsumetEpisodes(
  baseUrl: string,
  title: string,
  providerPath = "anime/hianime"
): Promise<CustomConsumetEpisodes> {
  const base = cleanBaseUrl(baseUrl);
  const search = await fetchJson<{ results?: { id: string; title: string | { english?: string; romaji?: string } }[] }>(
    `${base}/${providerPath}/${encodeURIComponent(title)}`
  );
  const results = search.results || [];
  if (!results.length) {
    throw new Error(`No results from custom API for "${title}"`);
  }

  let best = results[0];
  let bestScore = -1;
  for (const item of results) {
    const label =
      typeof item.title === "string"
        ? item.title
        : item.title?.english || item.title?.romaji || "";
    const score = titleSimilarity(title, label);
    if (score > bestScore) {
      bestScore = score;
      best = item;
    }
  }

  const info = await fetchJson<{
    title?: string | { english?: string; romaji?: string };
    episodes?: { id: string; number?: number; title?: string }[];
  }>(`${base}/${providerPath}/info?id=${encodeURIComponent(best.id)}`);

  const matchedTitle =
    typeof info.title === "string"
      ? info.title
      : info.title?.english || info.title?.romaji || best.id;

  return {
    provider: "custom-consumet",
    animeId: best.id,
    matchedTitle,
    episodes: (info.episodes || []).map((ep, idx) => ({
      number: ep.number ?? idx + 1,
      id: ep.id,
      title: ep.title || `Episode ${ep.number ?? idx + 1}`,
    })),
  };
}

export async function getCustomConsumetStream(
  baseUrl: string,
  episodeId: string,
  mode: "dub" | "sub" = "dub",
  providerPath = "anime/hianime"
): Promise<CustomConsumetStream> {
  const base = cleanBaseUrl(baseUrl);
  const url = `${base}/${providerPath}/watch/${encodeURIComponent(episodeId)}?category=${mode}`;
  const data = await fetchJson<{
    headers?: Record<string, string>;
    sources?: { url: string; isM3U8?: boolean; quality?: string }[];
    subtitles?: { url: string; lang?: string }[];
  }>(url);

  const source =
    data.sources?.find((s) => s.isM3U8) || data.sources?.[0];
  if (!source?.url) {
    throw new Error("Custom Consumet API returned no playable sources");
  }

  const referer = data.headers?.Referer || data.headers?.referer || "";
  const refParam = referer ? `&referer=${encodeURIComponent(referer)}` : "";

  return {
    provider: "custom-consumet",
    rawMasterUrl: source.url,
    masterUrl: `/api/proxy/hls?url=${encodeURIComponent(source.url)}${refParam}`,
    subtitles: (data.subtitles || [])
      .filter((s) => s.url && !/thumbnails/i.test(s.lang || ""))
      .map((s) => ({
        title: s.lang || "Subtitle",
        language: (s.lang || "en").slice(0, 2).toLowerCase(),
        proxiedUrl: `/api/proxy/sub?url=${encodeURIComponent(s.url)}${refParam}`,
      })),
  };
}
