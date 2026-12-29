import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export interface AppSettings {
  defaultMode: "ru_dub" | "eng_dub" | "eng_sub";
  kodikToken: string;
  consumetUrl: string;
}

export interface HistoryItem {
  key: string;
  malId?: number | null;
  anilibertyId?: number | null;
  anilistId?: number | null;
  anizoneSlug?: string | null;
  titleRu?: string | null;
  titleEn?: string | null;
  title: string;
  poster?: string | null;
  episode: number;
  mode: string;
  time: number;
  duration: number;
  updatedAt: number;
}

export interface AppState {
  settings: AppSettings;
  history: HistoryItem[];
  watched: Record<string, number[]>;
}

const DATA_ROOT =
  process.env.XDG_DATA_HOME || path.join(os.homedir(), ".local", "share");
const STATE_DIR = path.join(DATA_ROOT, "aniplayer");
const STATE_PATH = path.join(STATE_DIR, "state.json");

const DEFAULT_STATE: AppState = {
  settings: {
    defaultMode: "ru_dub",
    kodikToken: "",
    consumetUrl: "",
  },
  history: [],
  watched: {},
};

export function getStatePath(): string {
  return STATE_PATH;
}

export function loadState(): AppState {
  try {
    if (!fs.existsSync(STATE_PATH)) {
      return structuredClone(DEFAULT_STATE);
    }
    const raw = fs.readFileSync(STATE_PATH, "utf-8");
    const parsed = JSON.parse(raw) as Partial<AppState>;
    return {
      settings: {
        defaultMode:
          parsed.settings?.defaultMode === "eng_dub" ||
          parsed.settings?.defaultMode === "eng_sub"
            ? parsed.settings.defaultMode
            : "ru_dub",
        kodikToken:
          typeof parsed.settings?.kodikToken === "string"
            ? parsed.settings.kodikToken
            : "",
        consumetUrl:
          typeof parsed.settings?.consumetUrl === "string"
            ? parsed.settings.consumetUrl
            : "",
      },
      history: Array.isArray(parsed.history) ? parsed.history.slice(0, 100) : [],
      watched:
        parsed.watched && typeof parsed.watched === "object"
          ? parsed.watched
          : {},
    };
  } catch (err) {
    console.error("[state] Failed to read state.json:", err);
    return structuredClone(DEFAULT_STATE);
  }
}

export function saveState(partial: Partial<AppState>): AppState {
  const current = loadState();
  const next: AppState = {
    settings: partial.settings
      ? {
          defaultMode:
            partial.settings.defaultMode === "eng_dub" ||
            partial.settings.defaultMode === "eng_sub"
              ? partial.settings.defaultMode
              : "ru_dub",
          kodikToken:
            typeof partial.settings.kodikToken === "string"
              ? partial.settings.kodikToken
              : current.settings.kodikToken,
          consumetUrl:
            typeof partial.settings.consumetUrl === "string"
              ? partial.settings.consumetUrl
              : current.settings.consumetUrl,
        }
      : current.settings,
    history: Array.isArray(partial.history)
      ? partial.history.slice(0, 100)
      : current.history,
    watched:
      partial.watched && typeof partial.watched === "object"
        ? partial.watched
        : current.watched,
  };

  fs.mkdirSync(STATE_DIR, { recursive: true });
  const tmpPath = `${STATE_PATH}.tmp.${process.pid}.${Date.now()}`;
  fs.writeFileSync(tmpPath, JSON.stringify(next, null, 2), "utf-8");
  fs.renameSync(tmpPath, STATE_PATH);
  return next;
}
