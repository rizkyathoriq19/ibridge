// UI preferences only. Bluetooth targets and online lookup consent remain separate.
export type StartupMode = "overview" | "media" | "mini";
export type NetworkMode = "auto" | "ipv4" | "ipv6";
export type Preferences = {
  networkMode: NetworkMode;
  startup: StartupMode;
  dynamicColors: boolean;
  miniLyrics: boolean;
  miniPin: boolean;
  followLyrics: boolean;
  lyricsOffset: number;
};
export const DEFAULT_PREFERENCES: Preferences = {
  networkMode: "auto",
  startup: "overview", dynamicColors: true, miniLyrics: false, miniPin: false,
  followLyrics: true, lyricsOffset: 0,
};
const KEY = "ibridge.preferences.v1";
export function normalizePreferences(value: unknown): Preferences {
  const raw = value && typeof value === "object" ? value as Record<string, unknown> : {};
  const bool = (key: keyof Preferences, fallback: boolean) => typeof raw[key] === "boolean" ? raw[key] as boolean : fallback;
  const offset = typeof raw.lyricsOffset === "number" && Number.isFinite(raw.lyricsOffset)
    ? Math.max(-10, Math.min(10, Math.round(raw.lyricsOffset * 2) / 2)) : 0;
  return {
    networkMode: raw.networkMode === "ipv4" || raw.networkMode === "ipv6" ? raw.networkMode : "auto",
    startup: raw.startup === "media" || raw.startup === "mini" ? raw.startup : "overview",
    dynamicColors: bool("dynamicColors", true), miniLyrics: bool("miniLyrics", false),
    miniPin: bool("miniPin", false), followLyrics: bool("followLyrics", true), lyricsOffset: offset,
  };
}
export function readPreferences(): Preferences {
  try { return normalizePreferences(JSON.parse(localStorage.getItem(KEY) ?? "null")); }
  catch { return { ...DEFAULT_PREFERENCES }; }
}
export function writePreferences(value: Preferences): boolean {
  try { localStorage.setItem(KEY, JSON.stringify(normalizePreferences(value))); return true; }
  catch { return false; }
}
