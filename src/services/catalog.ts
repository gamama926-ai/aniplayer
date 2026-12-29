import * as aniliberty from "../providers/aniliberty";
import * as anilist from "../providers/anilist";
import * as anizone from "../providers/anizone";
import * as shikimori from "../providers/shikimori";
import { isCyrillic, normalizeTitle, titleSimilarity } from "../utils/http";

export interface CatalogCard {
  uid: string;
  malId: number | null;
  anilibertyId: number | null;
  anilistId: number | null;
  anizoneSlug: string | null;
  titleRu: string | null;
  titleEn: string | null;
  titleRomaji: string | null;
  poster: string | null;
  year: number | null;
  type: string | null;
  rating: number | null;
  episodesCount: number | null;
  hasAniLiberty: boolean;
  hasAniZone: boolean;
}

export interface HomeFeed {
  latestRu: CatalogCard[];
  trending: CatalogCard[];
}

export interface ResolvedAnime {
  meta: {
    malId: number | null;
    anilibertyId: number | null;
    anilistId: number | null;
    anizoneSlug: string | null;
    titleRu: string | null;
    titleEn: string | null;
    titleRomaji: string | null;
    displayTitle: string;
    poster: string | null;
    banner: string | null;
    year: number | null;
    type: string | null;
    rating: number | null;
    genres: string[];
    descriptionRu: string | null;
    descriptionEn: string | null;
  };
  engQueryTitle: string;
  ruEpisodes: aniliberty.AniLibertyEpisode[];
  anizoneSlug: string | null;
  engEpisodes: anizone.AniZoneEpisode[];
  engTotalCount: number;
}

function cardFromAniLiberty(item: aniliberty.AniLibertySummary): CatalogCard {
  return {
    uid: item.malId ? `mal:${item.malId}` : `al:${item.id}`,
    malId: item.malId,
    anilibertyId: item.id,
    anilistId: null,
    anizoneSlug: null,
    titleRu: item.titleRu,
    titleEn: item.titleEn,
    titleRomaji: item.titleEn,
    poster: item.poster,
    year: item.year,
    type: item.type,
    rating: item.rating,
    episodesCount: item.episodesCount,
    hasAniLiberty: true,
    hasAniZone: false,
  };
}

function cardFromAniList(item: anilist.AniListMedia): CatalogCard {
  return {
    uid: item.idMal ? `mal:${item.idMal}` : `anilist:${item.id}`,
    malId: item.idMal,
    anilibertyId: null,
    anilistId: item.id,
    anizoneSlug: null,
    titleRu: null,
    titleEn: item.titleEn || item.titleRomaji,
    titleRomaji: item.titleRomaji,
    poster: item.poster,
    year: item.year,
    type: item.format,
    rating: item.rating,
    episodesCount: item.episodes,
    hasAniLiberty: false,
    hasAniZone: false,
  };
}

function cardFromShikimori(item: shikimori.ShikimoriAnime): CatalogCard {
  return {
    uid: `mal:${item.id}`,
    malId: item.id,
    anilibertyId: null,
    anilistId: null,
    anizoneSlug: null,
    titleRu: item.titleRu,
    titleEn: item.titleEn,
    titleRomaji: item.titleEn,
    poster: item.poster,
    year: item.year,
    type: item.type,
    rating: item.rating,
    episodesCount: item.episodesCount,
    hasAniLiberty: false,
    hasAniZone: false,
  };
}

function cardFromAniZone(item: anizone.AniZoneSearchResult): CatalogCard {
  const norm = normalizeTitle(item.titleEn);
  return {
    uid: `az:${item.slug || norm}`,
    malId: null,
    anilibertyId: null,
    anilistId: null,
    anizoneSlug: item.slug,
    titleRu: item.titleRu,
    titleEn: item.titleEn,
    titleRomaji: item.titleEn,
    poster: item.poster,
    year: item.year,
    type: item.type,
    rating: null,
    episodesCount: item.episodeCount,
    hasAniLiberty: false,
    hasAniZone: true,
  };
}

function mergeCard(target: CatalogCard, incoming: CatalogCard): CatalogCard {
  return {
    uid: target.malId ? `mal:${target.malId}` : incoming.malId ? `mal:${incoming.malId}` : target.uid,
    malId: target.malId ?? incoming.malId,
    anilibertyId: target.anilibertyId ?? incoming.anilibertyId,
    anilistId: target.anilistId ?? incoming.anilistId,
    anizoneSlug: target.anizoneSlug ?? incoming.anizoneSlug,
    titleRu: target.titleRu || incoming.titleRu,
    titleEn: target.titleEn || incoming.titleEn,
    titleRomaji: target.titleRomaji || incoming.titleRomaji,
    poster: target.poster || incoming.poster,
    year: target.year ?? incoming.year,
    type: target.type || incoming.type,
    rating: target.rating ?? incoming.rating,
    episodesCount: Math.max(target.episodesCount || 0, incoming.episodesCount || 0) || null,
    hasAniLiberty: target.hasAniLiberty || incoming.hasAniLiberty,
    hasAniZone: target.hasAniZone || incoming.hasAniZone,
  };
}

function bestAniZoneMatch(
  candidates: anizone.AniZoneSearchResult[],
  titles: (string | null | undefined)[],
  year?: number | null
): anizone.AniZoneSearchResult | null {
  const cleanTitles = titles.filter((t): t is string => Boolean(t && t.trim()));
  if (!candidates.length || !cleanTitles.length) return null;

  let best: anizone.AniZoneSearchResult | null = null;
  let bestScore = 0;

  for (const cand of candidates) {
    let score = 0;
    for (const qTitle of cleanTitles) {
      for (const cTitle of cand.allTitles) {
        const s = titleSimilarity(qTitle, cTitle);
        if (s > score) score = s;
      }
    }
    if (year && cand.year && Math.abs(year - cand.year) <= 1) {
      score += 0.08;
    }
    if (score > bestScore) {
      bestScore = score;
      best = cand;
    }
  }

  return bestScore >= 0.62 ? best : null;
}

export async function getHomeFeed(): Promise<HomeFeed> {
  const [ruRes, trRes] = await Promise.allSettled([
    aniliberty.getLatestReleases(16),
    anilist.getTrending(16),
  ]);

  const latestRu =
    ruRes.status === "fulfilled" ? ruRes.value.map(cardFromAniLiberty) : [];
  const trending =
    trRes.status === "fulfilled" ? trRes.value.map(cardFromAniList) : [];

  return { latestRu, trending };
}

export async function unifiedSearch(query: string): Promise<CatalogCard[]> {
  const q = query.trim();
  if (!q) return [];

  const [ruRes, shikiRes, alRes, azRes] = await Promise.allSettled([
    aniliberty.searchReleases(q),
    shikimori.searchShikimori(q, 12),
    anilist.searchAnime(q, 12),
    anizone.searchAniZone(q),
  ]);

  const ruItems = ruRes.status === "fulfilled" ? ruRes.value : [];
  const shikiItems = shikiRes.status === "fulfilled" ? shikiRes.value : [];
  let alItems = alRes.status === "fulfilled" ? alRes.value : [];
  let azItems = azRes.status === "fulfilled" ? azRes.value : [];

  // If user searched in Cyrillic, AniList/AniZone may return fewer results; enrich via top English title.
  if (isCyrillic(q)) {
    const englishSeed =
      shikiItems[0]?.titleEn || ruItems[0]?.titleEn || null;
    if (englishSeed) {
      const followUps: Promise<void>[] = [];
      if (alItems.length === 0) {
        followUps.push(
          anilist
            .searchAnime(englishSeed, 8)
            .then((r) => {
              alItems = r;
            })
            .catch(() => {})
        );
      }
      if (azItems.length < 3) {
        followUps.push(
          anizone
            .searchAniZone(englishSeed)
            .then((r) => {
              const seen = new Set(azItems.map((x) => x.slug));
              for (const item of r) {
                if (!seen.has(item.slug)) {
                  seen.add(item.slug);
                  azItems.push(item);
                }
              }
            })
            .catch(() => {})
        );
      }
      await Promise.all(followUps);
    }
  }

  const byMal = new Map<number, CatalogCard>();
  const others: CatalogCard[] = [];

  const insertCard = (card: CatalogCard) => {
    if (card.malId) {
      const existing = byMal.get(card.malId);
      byMal.set(card.malId, existing ? mergeCard(existing, card) : card);
      return;
    }
    const existingIdx = others.findIndex((o) => {
      const simEn =
        o.titleEn && card.titleEn ? titleSimilarity(o.titleEn, card.titleEn) : 0;
      const simRu =
        o.titleRu && card.titleRu ? titleSimilarity(o.titleRu, card.titleRu) : 0;
      return Math.max(simEn, simRu) >= 0.9;
    });
    if (existingIdx !== -1) {
      others[existingIdx] = mergeCard(others[existingIdx], card);
    } else {
      others.push(card);
    }
  };

  for (const item of ruItems) insertCard(cardFromAniLiberty(item));
  for (const item of shikiItems) insertCard(cardFromShikimori(item));
  for (const item of alItems) insertCard(cardFromAniList(item));

  const merged: CatalogCard[] = [...byMal.values(), ...others];

  // Attach AniZone slug matches to merged cards
  const usedAz = new Set<string>();
  for (let i = 0; i < merged.length; i++) {
    const card = merged[i];
    if (card.anizoneSlug) continue;
    const match = bestAniZoneMatch(
      azItems,
      [card.titleEn, card.titleRomaji, card.titleRu],
      card.year
    );
    if (match) {
      merged[i] = { ...card, anizoneSlug: match.slug, hasAniZone: true };
      usedAz.add(match.slug);
    }
  }

  // Append AniZone-only hits that didn't merge
  for (const item of azItems) {
    if (usedAz.has(item.slug)) continue;
    const alreadyPresent = merged.some((c) => {
      if (c.anizoneSlug === item.slug) return true;
      const s1 = c.titleEn ? titleSimilarity(c.titleEn, item.titleEn) : 0;
      const s2 = c.titleRu && item.titleRu ? titleSimilarity(c.titleRu, item.titleRu) : 0;
      return Math.max(s1, s2) >= 0.88;
    });
    if (!alreadyPresent) {
      merged.push(cardFromAniZone(item));
    }
  }

  // Rank by query relevance, then dual-source availability, then rating
  merged.sort((a, b) => {
    const scoreOf = (c: CatalogCard) => {
      const sim = Math.max(
        c.titleRu ? titleSimilarity(q, c.titleRu) : 0,
        c.titleEn ? titleSimilarity(q, c.titleEn) : 0,
        c.titleRomaji ? titleSimilarity(q, c.titleRomaji) : 0
      );
      const sourceBonus = (c.hasAniLiberty ? 0.14 : 0) + (c.hasAniZone ? 0.12 : 0);
      const ratingBonus = c.rating ? c.rating / 100 : 0;
      return sim + sourceBonus + ratingBonus;
    };
    return scoreOf(b) - scoreOf(a);
  });

  return merged.slice(0, 32);
}

export async function resolveAnime(params: {
  anilibertyId?: number | null;
  anizoneSlug?: string | null;
  malId?: number | null;
  anilistId?: number | null;
  titleEn?: string | null;
  titleRu?: string | null;
}): Promise<ResolvedAnime> {
  const [ruDirectRes, alRes, shikiRes] = await Promise.allSettled([
    params.anilibertyId
      ? aniliberty.getReleaseById(params.anilibertyId)
      : Promise.resolve(null),
    params.anilistId
      ? anilist.getAnimeById(params.anilistId)
      : params.malId
        ? anilist.getAnimeByMalId(params.malId)
        : Promise.resolve(null),
    params.malId
      ? shikimori.getShikimoriById(params.malId)
      : Promise.resolve(null),
  ]);

  let ruRelease = ruDirectRes.status === "fulfilled" ? ruDirectRes.value : null;
  let alMedia = alRes.status === "fulfilled" ? alRes.value : null;
  let shikiMedia = shikiRes.status === "fulfilled" ? shikiRes.value : null;

  const malId =
    params.malId ||
    ruRelease?.malId ||
    alMedia?.idMal ||
    shikiMedia?.id ||
    null;

  // Fill missing metadata once we discover malId from AniLiberty/AniList
  const metaFill: Promise<void>[] = [];
  if (!alMedia && malId) {
    metaFill.push(
      anilist
        .getAnimeByMalId(malId)
        .then((m) => {
          alMedia = m;
        })
        .catch(() => {})
    );
  }
  if (!shikiMedia && malId) {
    metaFill.push(
      shikimori
        .getShikimoriById(malId)
        .then((m) => {
          shikiMedia = m;
        })
        .catch(() => {})
    );
  }
  await Promise.all(metaFill);

  const titleEn =
    alMedia?.titleEn ||
    ruRelease?.titleEn ||
    shikiMedia?.titleEn ||
    params.titleEn ||
    alMedia?.titleRomaji ||
    null;
  const titleRomaji = alMedia?.titleRomaji || titleEn || null;
  const titleRu =
    ruRelease?.titleRu ||
    shikiMedia?.titleRu ||
    params.titleRu ||
    null;
  const year = alMedia?.year || ruRelease?.year || shikiMedia?.year || null;

  // Auto-match AniLiberty release if not provided directly
  if (!ruRelease && (titleRu || titleEn || malId)) {
    try {
      const searchQuery = titleRu || titleEn || "";
      if (searchQuery) {
        let candidates = await aniliberty.searchReleases(searchQuery);
        if (!candidates.length && titleEn && titleEn !== searchQuery) {
          candidates = await aniliberty.searchReleases(titleEn);
        }
        const match =
          (malId && candidates.find((c) => c.malId === malId || c.shikimoriId === malId)) ||
          candidates.find((c) => {
            const s1 = titleEn ? titleSimilarity(titleEn, c.titleEn || "") : 0;
            const s2 = titleRu ? titleSimilarity(titleRu, c.titleRu || "") : 0;
            return Math.max(s1, s2) >= 0.85;
          });
        if (match) {
          ruRelease = await aniliberty.getReleaseById(match.id);
        }
      }
    } catch {
      // Non-fatal: continue without AniLiberty RU dub
    }
  }

  // Match & fetch AniZone slug + episodes list
  let anizoneSlug = params.anizoneSlug || null;
  let anizoneExpectedCount: number | undefined;
  const engQueryTitle = titleEn || titleRomaji || titleRu || "";

  if (!anizoneSlug && engQueryTitle) {
    try {
      const queries = Array.from(
        new Set([titleEn, titleRomaji].filter((x): x is string => Boolean(x && x.trim())))
      );
      if (!queries.length && titleRu) queries.push(titleRu);

      for (const q of queries) {
        const candidates = await anizone.searchAniZone(q);
        const match = bestAniZoneMatch(
          candidates,
          [titleEn, titleRomaji, titleRu],
          year
        );
        if (match) {
          anizoneSlug = match.slug;
          anizoneExpectedCount = match.episodeCount ?? undefined;
          break;
        }
      }
    } catch {
      // Non-fatal
    }
  }

  let engEpisodes: anizone.AniZoneEpisode[] = [];
  let engTotalCount = 0;
  if (anizoneSlug) {
    try {
      const azInfo = await anizone.getAniZoneEpisodes(
        anizoneSlug,
        anizoneExpectedCount || alMedia?.episodes || undefined
      );
      engEpisodes = azInfo.episodes;
      engTotalCount = azInfo.totalCount;
    } catch {
      // Keep anizoneSlug null if fetch failed completely
      anizoneSlug = null;
    }
  }

  const genres = Array.from(
    new Set([
      ...(shikiMedia?.genres || []),
      ...(ruRelease?.genres || []),
      ...(alMedia?.genres || []),
    ])
  ).slice(0, 10);

  return {
    meta: {
      malId,
      anilibertyId: ruRelease?.id ?? params.anilibertyId ?? null,
      anilistId: alMedia?.id ?? params.anilistId ?? null,
      anizoneSlug,
      titleRu,
      titleEn,
      titleRomaji,
      displayTitle: titleRu || titleEn || titleRomaji || "Аниме",
      poster: alMedia?.poster || ruRelease?.poster || shikiMedia?.poster || null,
      banner: alMedia?.banner || alMedia?.poster || ruRelease?.poster || null,
      year,
      type: alMedia?.format || ruRelease?.type || shikiMedia?.type || null,
      rating: shikiMedia?.rating || ruRelease?.rating || alMedia?.rating || null,
      genres,
      descriptionRu: ruRelease?.description || shikiMedia?.description || null,
      descriptionEn: alMedia?.description || null,
    },
    engQueryTitle,
    ruEpisodes: ruRelease?.episodes || [],
    anizoneSlug,
    engEpisodes,
    engTotalCount,
  };
}
