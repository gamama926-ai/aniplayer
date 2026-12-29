export interface TimeRange {
  start: number;
  stop: number;
}

function assTimeToVtt(time: string): string | null {
  const match = time.trim().match(/^(\d+):(\d{2}):(\d{2})\.(\d{1,3})$/);
  if (!match) return null;
  const h = match[1].padStart(2, "0");
  const m = match[2];
  const s = match[3];
  const frac = match[4].padEnd(3, "0").slice(0, 3);
  return `${h}:${m}:${s}.${frac}`;
}

function assTimeToSeconds(time: string): number {
  const match = time.trim().match(/^(\d+):(\d{2}):(\d{2})\.(\d{1,3})$/);
  if (!match) return 0;
  const h = Number(match[1]);
  const m = Number(match[2]);
  const s = Number(match[3]);
  const frac = Number(match[4].padEnd(3, "0").slice(0, 3)) / 1000;
  return h * 3600 + m * 60 + s + frac;
}

function cleanAssText(text: string): string {
  return text
    .replace(/\{[^}]*\}/g, "")
    .replace(/\\N/g, "\n")
    .replace(/\\n/g, "\n")
    .replace(/\\h/g, " ")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n[ \t]+/g, "\n")
    .trim();
}

export function assToVtt(assText: string): string {
  const lines = assText.replace(/^\uFEFF/, "").split(/\r?\n/);
  let inEvents = false;
  let formatCols: string[] = [];
  let startIdx = 1;
  let endIdx = 2;
  let textIdx = 9;
  const cues: { startSec: number; start: string; end: string; text: string }[] = [];

  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) continue;

    if (/^\[.+\]$/.test(trimmed)) {
      inEvents = trimmed.toLowerCase() === "[events]";
      continue;
    }
    if (!inEvents) continue;

    if (trimmed.startsWith("Format:")) {
      formatCols = trimmed
        .slice("Format:".length)
        .split(",")
        .map((col) => col.trim().toLowerCase());
      const s = formatCols.indexOf("start");
      const e = formatCols.indexOf("end");
      const t = formatCols.indexOf("text");
      if (s !== -1) startIdx = s;
      if (e !== -1) endIdx = e;
      if (t !== -1) textIdx = t;
      continue;
    }

    if (!trimmed.startsWith("Dialogue:")) continue;
    const raw = trimmed.slice("Dialogue:".length).trimStart();
    const numSplits = Math.max(textIdx, formatCols.length ? formatCols.length - 1 : 9);
    const parts: string[] = [];
    let rest = raw;
    for (let i = 0; i < numSplits; i++) {
      const comma = rest.indexOf(",");
      if (comma === -1) break;
      parts.push(rest.slice(0, comma));
      rest = rest.slice(comma + 1);
    }
    parts.push(rest);

    const startRaw = parts[startIdx];
    const endRaw = parts[endIdx];
    const textRaw = parts[textIdx];
    if (!startRaw || !endRaw || !textRaw) continue;

    // Skip drawing/vector commands ({...p1...}) and pure positioning empty cues
    if (/\\p[1-9]/.test(textRaw)) continue;
    const cleaned = cleanAssText(textRaw);
    if (!cleaned) continue;

    const start = assTimeToVtt(startRaw);
    const end = assTimeToVtt(endRaw);
    if (!start || !end) continue;

    const startSec = assTimeToSeconds(startRaw);
    cues.push({ startSec, start, end, text: cleaned });
  }

  cues.sort((a, b) => a.startSec - b.startSec);

  const out = ["WEBVTT", ""];
  for (const cue of cues) {
    out.push(`${cue.start} --> ${cue.end}`);
    out.push(cue.text);
    out.push("");
  }
  return out.join("\n");
}

function vttTimeToSeconds(ts: string): number {
  const parts = ts.trim().replace(",", ".").split(":").map(Number);
  if (parts.length === 3) {
    return parts[0] * 3600 + parts[1] * 60 + parts[2];
  }
  if (parts.length === 2) {
    return parts[0] * 60 + parts[1];
  }
  return NaN;
}

export function parseChaptersVtt(vttText: string): {
  opening: TimeRange | null;
  ending: TimeRange | null;
} {
  const blocks = vttText.replace(/^\uFEFF/, "").split(/\r?\n\r?\n/);
  let opening: TimeRange | null = null;
  let ending: TimeRange | null = null;

  for (const block of blocks) {
    const lines = block
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter(Boolean);
    const arrowLineIdx = lines.findIndex((l) => l.includes("-->"));
    if (arrowLineIdx === -1) continue;

    const [startRaw, endRaw] = lines[arrowLineIdx].split("-->");
    const label = lines.slice(arrowLineIdx + 1).join(" ").trim();
    const start = Math.floor(vttTimeToSeconds(startRaw.trim()));
    const stop = Math.floor(vttTimeToSeconds(endRaw.trim().split(/\s+/)[0]));
    if (!Number.isFinite(start) || !Number.isFinite(stop) || stop <= start) continue;

    if (!opening && /\b(opening|op|intro)\b/i.test(label)) {
      opening = { start, stop };
    } else if (!ending && /\b(ending|ed|outro)\b/i.test(label)) {
      ending = { start, stop };
    }
  }

  return { opening, ending };
}
