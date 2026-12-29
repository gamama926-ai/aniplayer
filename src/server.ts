import { initNetwork } from "./utils/http";
initNetwork();

import path from "node:path";
import * as aniliberty from "./providers/aniliberty";
import * as anilist from "./providers/anilist";
import * as anizone from "./providers/anizone";
import * as shikimori from "./providers/shikimori";
import * as customConsumet from "./providers/custom-consumet";
import * as kodik from "./providers/kodik";
import { getHomeFeed, resolveAnime, unifiedSearch } from "./services/catalog";
import { handleHlsProxy, handleSubProxy } from "./services/proxy";
import { loadState, saveState } from "./services/state";

const ROOT = path.resolve(import.meta.dir, "..");
const PUBLIC_DIR = path.join(ROOT, "public");
const HLS_JS_PATH = path.join(ROOT, "node_modules/hls.js/dist/hls.min.js");
const HOST = process.env.HOST || "127.0.0.1";
const PORT = Number(process.env.PORT) || 43210;

const MIME_MAP: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".ico": "image/x-icon",
};

function json(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
    },
  });
}

function parseIntParam(value: string | null): number | null {
  if (!value) return null;
  const n = Number(value);
  return Number.isInteger(n) && n > 0 ? n : null;
}

async function serveStatic(pathname: string): Promise<Response> {
  if (pathname === "/vendor/hls.min.js") {
    const file = Bun.file(HLS_JS_PATH);
    if (await file.exists()) {
      return new Response(file, {
        headers: {
          "Content-Type": "application/javascript; charset=utf-8",
          "Cache-Control": "public, max-age=86400",
        },
      });
    }
    return new Response("hls.min.js not found", { status: 404 });
  }

  const safePath = pathname === "/" ? "/index.html" : pathname;
  const resolved = path.resolve(PUBLIC_DIR, "." + safePath);
  if (!resolved.startsWith(PUBLIC_DIR)) {
    return new Response("Forbidden", { status: 403 });
  }

  const file = Bun.file(resolved);
  if (await file.exists()) {
    const ext = path.extname(resolved).toLowerCase();
    return new Response(file, {
      headers: {
        "Content-Type": MIME_MAP[ext] || "application/octet-stream",
        "Cache-Control": ext === ".html" ? "no-cache" : "public, max-age=300",
      },
    });
  }

  // SPA fallback
  const indexFile = Bun.file(path.join(PUBLIC_DIR, "index.html"));
  return new Response(indexFile, {
    headers: { "Content-Type": "text/html; charset=utf-8" },
  });
}

const server = Bun.serve({
  port: PORT,
  hostname: HOST,
  async fetch(req) {
    const url = new URL(req.url);
    const { pathname, searchParams } = url;

    try {
      if (pathname === "/api/ping") {
        return json({ ok: true });
      }
      if (pathname === "/api/state") {
        if (req.method === "GET") {
          return json(loadState());
        }
        if (req.method === "PUT" || req.method === "POST") {
          const body = await req.json().catch(() => null);
          if (!body || typeof body !== "object") {
            return json({ error: "Invalid state payload" }, 400);
          }
          return json(saveState(body));
        }
        return json({ error: "Method not allowed" }, 405);
      }
      if (pathname === "/api/proxy/hls") {
        return handleHlsProxy(req);
      }
      if (pathname === "/api/proxy/sub") {
        return handleSubProxy(req);
      }

      if (pathname === "/api/health") {
        const [ruOk, azOk, alOk, shikiOk] = await Promise.all([
          aniliberty.checkAniLibertyHealth(),
          anizone.checkAniZoneHealth(),
          anilist.checkAniListHealth(),
          shikimori.checkShikimoriHealth(),
        ]);
        const kodikToken = req.headers.get("X-Kodik-Token") || process.env.KODIK_TOKEN || "";
        const customConsumetUrl =
          req.headers.get("X-Consumet-Url") || process.env.CONSUMET_API_URL || "";

        return json({
          ok: true,
          providers: {
            aniliberty: { ok: ruOk, label: "AniLiberty (RU Дубляж HLS)" },
            anizone: { ok: azOk, label: "AniZone (ENG Dub / Multi-Audio / Сабы HLS)" },
            anilist: { ok: alOk, label: "AniList (Каталог и метаданные)" },
            shikimori: { ok: shikiOk, label: "Shikimori (RU названия и описания)" },
            kodik: {
              ok: Boolean(kodikToken.trim()),
              configured: Boolean(kodikToken.trim()),
              label: "Kodik (Все RU озвучки, нужен токен)",
            },
            customConsumet: {
              ok: Boolean(customConsumetUrl.trim()),
              configured: Boolean(customConsumetUrl.trim()),
              label: "Custom Consumet API (Опционально)",
            },
          },
        });
      }

      if (pathname === "/api/home") {
        return json(await getHomeFeed());
      }

      if (pathname === "/api/search") {
        const q = searchParams.get("q") || "";
        if (!q.trim()) return json({ results: [] });
        const results = await unifiedSearch(q);
        return json({ results });
      }

      if (pathname === "/api/anime/resolve") {
        const resolved = await resolveAnime({
          anilibertyId: parseIntParam(searchParams.get("anilibertyId")),
          anizoneSlug: searchParams.get("anizoneSlug") || null,
          malId: parseIntParam(searchParams.get("malId")),
          anilistId: parseIntParam(searchParams.get("anilistId")),
          titleEn: searchParams.get("titleEn") || null,
          titleRu: searchParams.get("titleRu") || null,
        });
        return json(resolved);
      }

      if (pathname === "/api/eng/episodes") {
        const slug = searchParams.get("slug");
        const title = searchParams.get("title") || "";
        const provider = searchParams.get("provider") || "anizone";
        const customUrl =
          req.headers.get("X-Consumet-Url") || process.env.CONSUMET_API_URL || "";

        if (provider === "custom-consumet" && customUrl) {
          return json(await customConsumet.getCustomConsumetEpisodes(customUrl, title));
        }

        if (slug) {
          const data = await anizone.getAniZoneEpisodes(slug);
          return json({ provider: "anizone", ...data });
        }

        if (!title.trim()) {
          return json({ error: "Missing title or slug" }, 400);
        }

        const hits = await anizone.searchAniZone(title);
        if (!hits.length) {
          if (customUrl) {
            return json(await customConsumet.getCustomConsumetEpisodes(customUrl, title));
          }
          return json({ provider: "anizone", slug: null, totalCount: 0, episodes: [] });
        }
        const data = await anizone.getAniZoneEpisodes(
          hits[0].slug,
          hits[0].episodeCount ?? undefined
        );
        return json({ provider: "anizone", matchedTitle: hits[0].titleEn, ...data });
      }

      if (pathname === "/api/eng/stream") {
        const provider = searchParams.get("provider") || "anizone";
        const mode = searchParams.get("mode") === "sub" ? "sub" : "dub";
        const customUrl =
          req.headers.get("X-Consumet-Url") || process.env.CONSUMET_API_URL || "";

        if (provider === "custom-consumet" && customUrl) {
          const episodeId = searchParams.get("episodeId") || "";
          if (!episodeId) return json({ error: "Missing episodeId" }, 400);
          return json(await customConsumet.getCustomConsumetStream(customUrl, episodeId, mode));
        }

        const slug = searchParams.get("slug");
        const ep = searchParams.get("ep") || "1";
        if (!slug) return json({ error: "Missing slug" }, 400);
        return json(await anizone.getAniZoneStream(slug, ep));
      }

      if (pathname === "/api/kodik/search") {
        const token = req.headers.get("X-Kodik-Token") || process.env.KODIK_TOKEN || "";
        const data = await kodik.searchKodik({
          malId: parseIntParam(searchParams.get("malId")),
          title: searchParams.get("title"),
          token,
        });
        return json(data);
      }

      if (pathname.startsWith("/api/")) {
        return json({ error: "Not found" }, 404);
      }

      return serveStatic(pathname);
    } catch (err) {
      console.error(`[server] Error on ${pathname}:`, err);
      return json(
        { error: (err as Error).message || "Internal server error" },
        500
      );
    }
  },
});

console.log(`[AniPlayer backend] Listening on http://${HOST}:${server.port}`);
