import { fetchWithTimeout } from "../utils/http";
import { assToVtt } from "../utils/subtitles";

const CORS_HEADERS: Record<string, string> = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, HEAD, OPTIONS",
  "Access-Control-Allow-Headers": "Range, Content-Type",
};

function isPrivateOrLoopbackHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (
    host === "localhost" ||
    host === "::1" ||
    host === "0.0.0.0" ||
    host.endsWith(".local") ||
    host.endsWith(".internal")
  ) {
    return true;
  }
  const ipv4 = host.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/);
  if (ipv4) {
    const [a, b] = [Number(ipv4[1]), Number(ipv4[2])];
    if (a === 127 || a === 10 || a === 0) return true;
    if (a === 169 && b === 254) return true;
    if (a === 192 && b === 168) return true;
    if (a === 172 && b >= 16 && b <= 31) return true;
  }
  return false;
}

function validateUpstreamUrl(rawUrl: string | null): URL | null {
  if (!rawUrl) return null;
  try {
    const parsed = new URL(rawUrl);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
    if (isPrivateOrLoopbackHost(parsed.hostname)) return null;
    return parsed;
  } catch {
    return null;
  }
}

function makeProxyHref(targetUrl: string, referer?: string | null): string {
  const params = new URLSearchParams({ url: targetUrl });
  if (referer) params.set("referer", referer);
  return `/api/proxy/hls?${params.toString()}`;
}

function filterMasterPlaylist(
  playlist: string,
  audioIndexParam: string | null,
  qualityParam: string | null
): string {
  if (!playlist.includes("#EXT-X-STREAM-INF")) return playlist;

  const audioIdx =
    audioIndexParam !== null && audioIndexParam !== ""
      ? Number(audioIndexParam)
      : NaN;
  const wantedAudio = Number.isInteger(audioIdx) && audioIdx >= 0 ? audioIdx : -1;

  const qualityNum =
    qualityParam !== null && qualityParam !== "" ? Number(qualityParam) : NaN;
  const wantedQuality = Number.isInteger(qualityNum) && qualityNum > 0 ? qualityNum : -1;

  const lines = playlist.split(/\r?\n/);

  // Filter #EXT-X-MEDIA:TYPE=AUDIO lines if requested
  let totalAudio = 0;
  for (const l of lines) {
    if (l.trim().startsWith("#EXT-X-MEDIA:") && l.includes("TYPE=AUDIO")) {
      totalAudio++;
    }
  }
  const shouldFilterAudio = wantedAudio >= 0 && wantedAudio < totalAudio;

  // Check if wanted quality height actually exists before filtering streams
  let qualityExists = false;
  if (wantedQuality > 0) {
    const re = new RegExp(`RESOLUTION=\\d+x${wantedQuality}\\b`, "i");
    qualityExists = lines.some((l) => l.trim().startsWith("#EXT-X-STREAM-INF") && re.test(l));
  }

  const out: string[] = [];
  let currentAudio = 0;
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (shouldFilterAudio && trimmed.startsWith("#EXT-X-MEDIA:") && trimmed.includes("TYPE=AUDIO")) {
      if (currentAudio === wantedAudio) {
        let updated = line.replace(/DEFAULT=(YES|NO)/i, "DEFAULT=YES");
        if (!/DEFAULT=/i.test(updated)) updated += ",DEFAULT=YES";
        if (/AUTOSELECT=(YES|NO)/i.test(updated)) {
          updated = updated.replace(/AUTOSELECT=(YES|NO)/i, "AUTOSELECT=YES");
        } else {
          updated += ",AUTOSELECT=YES";
        }
        out.push(updated);
      }
      currentAudio++;
      i++;
      continue;
    }

    if (qualityExists && trimmed.startsWith("#EXT-X-STREAM-INF")) {
      const re = new RegExp(`RESOLUTION=\\d+x${wantedQuality}\\b`, "i");
      const matchesWanted = re.test(trimmed);
      // Pair #EXT-X-STREAM-INF with its following URI line
      let uriIdx = i + 1;
      while (uriIdx < lines.length && !lines[uriIdx].trim()) uriIdx++;
      if (matchesWanted) {
        out.push(line);
        if (uriIdx < lines.length) out.push(lines[uriIdx]);
      }
      i = uriIdx + 1;
      continue;
    }

    out.push(line);
    i++;
  }

  return out.join("\n");
}

function rewritePlaylist(
  playlist: string,
  baseUrl: string,
  referer?: string | null,
  audioIndexParam?: string | null,
  qualityParam?: string | null
): string {
  const filtered = filterMasterPlaylist(
    playlist,
    audioIndexParam ?? null,
    qualityParam ?? null
  );
  const resolveAndWrap = (rawUri: string) => {
    const trimmed = rawUri.trim();
    if (!trimmed || trimmed.startsWith("data:")) return trimmed;
    const abs = new URL(trimmed, baseUrl).toString();
    return makeProxyHref(abs, referer);
  };

  return filtered
    .split(/\r?\n/)
    .map((line) => {
      const trimmed = line.trim();
      if (!trimmed) return line;
      if (trimmed.startsWith("#")) {
        // Rewrite URI="..." inside #EXT-X-MEDIA, #EXT-X-KEY, #EXT-X-MAP, #EXT-X-I-FRAME-STREAM-INF
        return line.replace(/URI="([^"]+)"/g, (_m, uri: string) => {
          return `URI="${resolveAndWrap(uri)}"`;
        });
      }
      return resolveAndWrap(trimmed);
    })
    .join("\n");
}

function buildUpstreamHeaders(req: Request, referer?: string | null): Headers {
  const headers = new Headers();
  if (referer) {
    headers.set("Referer", referer);
    try {
      headers.set("Origin", new URL(referer).origin);
    } catch {
      // Ignore invalid referer origin
    }
  }
  const range = req.headers.get("Range");
  if (range) {
    headers.set("Range", range);
  }
  return headers;
}

export async function handleHlsProxy(req: Request): Promise<Response> {
  if (req.method === "OPTIONS") {
    return new Response(null, { status: 204, headers: CORS_HEADERS });
  }

  const reqUrl = new URL(req.url);
  const rawTarget = reqUrl.searchParams.get("url");
  const referer = reqUrl.searchParams.get("referer");
  const audioIndexParam = reqUrl.searchParams.get("audioIndex");
  const qualityParam = reqUrl.searchParams.get("quality");
  const target = validateUpstreamUrl(rawTarget);

  if (!target) {
    return new Response("Invalid or disallowed URL", { status: 400, headers: CORS_HEADERS });
  }

  try {
    const signal =
      typeof AbortSignal.any === "function"
        ? AbortSignal.any([AbortSignal.timeout(15000), req.signal])
        : AbortSignal.timeout(15000);
    const upstream = await fetchWithTimeout(target.toString(), {
      method: req.method === "HEAD" ? "HEAD" : "GET",
      headers: buildUpstreamHeaders(req, referer),
      signal,
    });

    if (!upstream.ok && upstream.status !== 206) {
      return new Response(`Upstream error: ${upstream.status}`, {
        status: upstream.status,
        headers: CORS_HEADERS,
      });
    }

    const finalUrl = upstream.url || target.toString();
    const contentType = upstream.headers.get("content-type") || "";
    const looksLikeM3u8 =
      /\.m3u8(\?|$)/i.test(finalUrl) ||
      /mpegurl/i.test(contentType);

    if (req.method !== "HEAD" && looksLikeM3u8) {
      const text = await upstream.text();
      if (text.trimStart().startsWith("#EXTM3U")) {
        const rewritten = rewritePlaylist(
          text,
          finalUrl,
          referer,
          audioIndexParam,
          qualityParam
        );
        return new Response(rewritten, {
          status: 200,
          headers: {
            ...CORS_HEADERS,
            "Content-Type": "application/vnd.apple.mpegurl; charset=utf-8",
            "Cache-Control": "no-cache",
          },
        });
      }
      return new Response(text, {
        status: upstream.status,
        headers: {
          ...CORS_HEADERS,
          "Content-Type": contentType || "text/plain; charset=utf-8",
        },
      });
    }

    // Stream binary segments / AES keys / mp4 directly
    const outHeaders = new Headers(CORS_HEADERS);
    if (contentType) outHeaders.set("Content-Type", contentType);
    const len = upstream.headers.get("content-length");
    if (len) outHeaders.set("Content-Length", len);
    const acceptRanges = upstream.headers.get("accept-ranges");
    if (acceptRanges) outHeaders.set("Accept-Ranges", acceptRanges);
    const contentRange = upstream.headers.get("content-range");
    if (contentRange) outHeaders.set("Content-Range", contentRange);
    outHeaders.set("Cache-Control", "public, max-age=3600");

    return new Response(upstream.body, {
      status: upstream.status,
      headers: outHeaders,
    });
  } catch (err) {
    if (req.signal.aborted || (err as Error)?.name === "AbortError") {
      return new Response(null, { status: 499, headers: CORS_HEADERS });
    }
    return new Response(`Proxy fetch failed: ${(err as Error).message}`, {
      status: 502,
      headers: CORS_HEADERS,
    });
  }
}

export async function handleSubProxy(req: Request): Promise<Response> {
  if (req.method === "OPTIONS") {
    return new Response(null, { status: 204, headers: CORS_HEADERS });
  }

  const reqUrl = new URL(req.url);
  const rawTarget = reqUrl.searchParams.get("url");
  const referer = reqUrl.searchParams.get("referer");
  const audioIndexParam = reqUrl.searchParams.get("audioIndex");
  const qualityParam = reqUrl.searchParams.get("quality");
  const target = validateUpstreamUrl(rawTarget);

  if (!target) {
    return new Response("Invalid or disallowed URL", { status: 400, headers: CORS_HEADERS });
  }

  try {
    const upstream = await fetchWithTimeout(target.toString(), {
      headers: buildUpstreamHeaders(req, referer),
      timeoutMs: 12000,
    });
    if (!upstream.ok) {
      return new Response(`Upstream subtitle error: ${upstream.status}`, {
        status: upstream.status,
        headers: CORS_HEADERS,
      });
    }

    const text = await upstream.text();
    const isAss =
      /\.ass(\?|$)/i.test(target.toString()) ||
      /^\uFEFF?\[Script Info\]/i.test(text);

    const vtt = isAss ? assToVtt(text) : text.startsWith("WEBVTT") ? text : `WEBVTT\n\n${text}`;
    return new Response(vtt, {
      status: 200,
      headers: {
        ...CORS_HEADERS,
        "Content-Type": "text/vtt; charset=utf-8",
        "Cache-Control": "public, max-age=3600",
      },
    });
  } catch (err) {
    return new Response(`Subtitle proxy failed: ${(err as Error).message}`, {
      status: 502,
      headers: CORS_HEADERS,
    });
  }
}
