import { fetchJson } from "../utils/http";

const KODIK_SEARCH_URL = "https://kodik-api.com/search";

export interface KodikResult {
  id: string;
  title: string;
  translation: string;
  translationType: string;
  link: string;
  episodesCount: number | null;
  quality: string | null;
}

export interface KodikSearchResponse {
  configured: boolean;
  results: KodikResult[];
}

interface RawKodikItem {
  id: string;
  title?: string;
  link?: string;
  quality?: string;
  episodes_count?: number;
  translation?: { title?: string; type?: string };
}

export async function searchKodik(params: {
  malId?: number | null;
  title?: string | null;
  token?: string | null;
}): Promise<KodikSearchResponse> {
  const token = (params.token || process.env.KODIK_TOKEN || "").trim();
  if (!token) {
    return { configured: false, results: [] };
  }

  const runQuery = async (extra: Record<string, string>) => {
    const sp = new URLSearchParams({
      token,
      with_episodes: "true",
      types: "anime,anime-serial",
      ...extra,
    });
    const data = await fetchJson<{ results?: RawKodikItem[] }>(
      `${KODIK_SEARCH_URL}?${sp.toString()}`,
      { timeoutMs: 10000 }
    );
    return data.results || [];
  };

  let items: RawKodikItem[] = [];
  if (params.malId) {
    items = await runQuery({ shikimori_id: String(params.malId) }).catch(() => []);
  }
  if (!items.length && params.title) {
    items = await runQuery({ title: params.title }).catch(() => []);
  }

  return {
    configured: true,
    results: items
      .filter((item) => Boolean(item.link))
      .map((item) => ({
        id: item.id,
        title: item.title || params.title || "",
        translation: item.translation?.title || "Неизвестная озвучка",
        translationType: item.translation?.type || "",
        link: item.link!.startsWith("//") ? `https:${item.link}` : item.link!,
        episodesCount: item.episodes_count ?? null,
        quality: item.quality || null,
      })),
  };
}
