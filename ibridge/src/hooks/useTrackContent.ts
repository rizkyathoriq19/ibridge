import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { NetworkMode } from "../preferences";

export type Lyrics = { instrumental: boolean; plainLyrics: string | null; syncedLyrics: string | null };
export type Lookup<T> = { status: "idle" | "loading" | "ready" | "missing" | "error"; data: T | null; error?: string };
const lyricCache = new Map<string, Lyrics | null>();
const artCache = new Map<string, string | null>();
const missingArtUntil = new Map<string, number>();
const MISSING_ART_TTL = 5 * 60 * 1000;
function artworkKey(artist: string, album: string) {
  return album.trim() && artist.trim() ? JSON.stringify([artist.trim(), album.trim()]) : "";
}
function expireMissingArt(key: string) {
  if ((missingArtUntil.get(key) ?? 0) <= Date.now() && artCache.get(key) === null) {
    artCache.delete(key); missingArtUntil.delete(key);
  }
}
export function invalidateArtwork(artist: string, album: string) {
  const key = artworkKey(artist, album);
  artCache.delete(key); missingArtUntil.delete(key); void removeCover(key);
}
// Successful covers only; IndexedDB avoids localStorage's small quota.
const ART_DB = "ibridge-artwork-v1";
const ART_STORE = "covers";
let dbPromise: Promise<IDBDatabase> | undefined;
function openArtDb() {
  if (!dbPromise) dbPromise = new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open(ART_DB, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(ART_STORE, { keyPath: "key" });
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
    request.onblocked = () => reject(new Error("Artwork cache unavailable"));
  }).catch(error => { dbPromise = undefined; throw error; });
  return dbPromise;
}
async function readCover(key: string): Promise<string | null> {
  try {
    const db = await openArtDb();
    return await new Promise<string | null>((resolve, reject) => {
      const request = db.transaction(ART_STORE, "readonly").objectStore(ART_STORE).get(key);
      request.onsuccess = () => {
        const value: unknown = request.result?.data;
        resolve(typeof value === "string" && /^data:image\/(jpeg|png|webp);base64,/.test(value) && value.length <= 4200000 ? value : null);
      };
      request.onerror = () => reject(request.error);
    });
  } catch { return null; }
}
async function saveCover(key: string, data: string) {
  try {
    const db = await openArtDb();
    const tx = db.transaction(ART_STORE, "readwrite");
    const store = tx.objectStore(ART_STORE);
    store.put({ key, data, saved: Date.now() });
    const all = store.getAll();
    all.onsuccess = () => {
      const rows = all.result as {key: string; saved: number; data: string}[];
      rows.sort((a, b) => b.saved - a.saved);
      let size = 0;
      rows.forEach((row, i) => {
        size += row.data.length;
        if (i >= 48 || size > 32 * 1024 * 1024) store.delete(row.key);
      });
    };
  } catch { /* Cache is optional. */ }
}
async function removeCover(key: string) {
  try {
    const db = await openArtDb();
    db.transaction(ART_STORE, "readwrite").objectStore(ART_STORE).delete(key);
  } catch { /* Cache is optional. */ }
}

// Cache successful lyrics locally, not provider errors or missing results.
// The cache is optional and never consulted when online content is disabled.
const LYRICS_DB = "ibridge-lyrics-v1";
const LYRICS_STORE = "lyrics";
const LYRICS_TTL = 7 * 24 * 60 * 60 * 1000;
const LYRICS_MAX_ENTRIES = 64;
const LYRICS_MAX_TOTAL = 4 * 1024 * 1024; // UTF-16 byte estimate
const LYRICS_MAX_ITEM = 256 * 1024;
let lyricDbPromise: Promise<IDBDatabase> | undefined;
type LyricRow = { key: string; data: Lyrics; saved: number };

function validLyrics(value: unknown): value is Lyrics {
  if (typeof value !== "object" || value === null) return false;
  const row = value as Partial<Lyrics>;
  return typeof row.instrumental === "boolean"
    && (row.plainLyrics === null || typeof row.plainLyrics === "string")
    && (row.syncedLyrics === null || typeof row.syncedLyrics === "string")
    && (row.instrumental || Boolean(row.plainLyrics?.trim() || row.syncedLyrics?.trim()))
    && (JSON.stringify(row).length * 2 <= LYRICS_MAX_ITEM);
}

function openLyricDb() {
  if (!lyricDbPromise) lyricDbPromise = new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open(LYRICS_DB, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(LYRICS_STORE, { keyPath: "key" });
    request.onsuccess = () => {
      const db = request.result;
      db.onversionchange = () => { db.close(); lyricDbPromise = undefined; };
      resolve(db);
    };
    request.onerror = () => reject(request.error);
    request.onblocked = () => reject(new Error("Lyrics cache unavailable"));
  }).catch(error => { lyricDbPromise = undefined; throw error; });
  return lyricDbPromise;
}

async function readLyrics(key: string): Promise<Lyrics | null> {
  try {
    const db = await openLyricDb();
    return await new Promise<Lyrics | null>((resolve, reject) => {
      const request = db.transaction(LYRICS_STORE, "readonly").objectStore(LYRICS_STORE).get(key);
      request.onsuccess = () => {
        const row = request.result as LyricRow | undefined;
        const age = Date.now() - (row?.saved ?? 0);
        resolve(row && Number.isFinite(age) && age >= 0 && age < LYRICS_TTL && validLyrics(row.data) ? row.data : null);
      };
      request.onerror = () => reject(request.error);
    });
  } catch { return null; }
}

async function saveLyrics(key: string, data: Lyrics) {
  if (!validLyrics(data)) return;
  try {
    const db = await openLyricDb();
    const tx = db.transaction(LYRICS_STORE, "readwrite");
    const store = tx.objectStore(LYRICS_STORE);
    const now = Date.now();
    store.put({ key, data, saved: now });
    const all = store.getAll();
    all.onsuccess = () => {
      const rows = all.result as LyricRow[];
      rows.sort((a, b) => b.saved - a.saved);
      let size = 0, count = 0;
      for (const row of rows) {
        const age = now - row.saved;
        if (!Number.isFinite(age) || age < 0 || age >= LYRICS_TTL || !validLyrics(row.data)) {
          store.delete(row.key); continue;
        }
        const bytes = (row.key.length + JSON.stringify(row.data).length) * 2;
        if (count >= LYRICS_MAX_ENTRIES || size + bytes > LYRICS_MAX_TOTAL) {
          store.delete(row.key); continue;
        }
        count++; size += bytes;
      }
    };
    // Quota and storage failures are intentionally non-fatal.
    tx.onerror = () => {};
  } catch { /* Cache is optional. */ }
}

const pendingLyrics = new Map<string, Promise<Lyrics | null>>();
const pendingArt = new Map<string, Promise<string | null>>();

function lookup<T>(key: string, requestKey: string, cache: Map<string, T | null>, pending: Map<string, Promise<T | null>>, request: () => Promise<T | null>, max: number) {
  if (cache.has(key)) return Promise.resolve(cache.get(key) ?? null);
  const existing = pending.get(requestKey);
  if (existing) return existing;
  const isArt = Object.is(cache, artCache);
  const source = async (): Promise<T | null> => {
    if (isArt) {
      const disk = await readCover(key);
      if (disk) return disk as T;
    } else if (Object.is(cache, lyricCache)) {
      const disk = await readLyrics(key);
      if (disk) return disk as T;
    }
    const value = await request();
    if (isArt && typeof value === "string") void saveCover(key, value);
    else if (Object.is(cache, lyricCache) && validLyrics(value)) void saveLyrics(key, value);
    return value;
  };
  const task = source().then(value => {
    const previous = cache.get(key);
    if (value === null && previous != null) return previous;
    cache.set(key, value);
    if (Object.is(cache, artCache)) {
      if (value === null) missingArtUntil.set(key, Date.now() + MISSING_ART_TTL);
      else missingArtUntil.delete(key);
      for (const k of missingArtUntil.keys()) if (!artCache.has(k)) missingArtUntil.delete(k);
    }
    if (cache.size > max) { const first = cache.keys().next(); if (!first.done) cache.delete(first.value); }
    return value;
  }).finally(() => pending.delete(requestKey));
  pending.set(requestKey, task);
  return task;
}

function useLookup<T>(enabled: boolean, key: string, command: string, args: Record<string, unknown>, cache: Map<string, T | null>, pending: Map<string, Promise<T | null>>, max: number, retry: number): Lookup<T> {
  const [state, setState] = useState<{ key: string; value: Lookup<T> }>({ key: "", value: { status: "idle", data: null } });
  // args are deterministically derived from key; use the serialized key to avoid a 250ms render loop.
  const argsJson = JSON.stringify(args);
  useEffect(() => {
    if (!enabled || !key) return;
    let disposed = false;
    if (Object.is(cache, artCache)) expireMissingArt(key);
    if (cache.has(key)) {
      const data = cache.get(key) ?? null;
      setState({ key, value: { status: data === null ? "missing" : "ready", data } });
      return;
    }
    setState({ key, value: { status: "loading", data: null } });
    let timer: number;
    let attempt = 0;
    const isArt = Object.is(cache, artCache);
    const delays = [60000, 120000, 240000, 300000];
    function schedule() {
      if (!isArt || disposed || attempt >= delays.length) return false;
      timer = window.setTimeout(run, delays[attempt++]);
      return true;
    }
    async function run() {
      if (disposed) return;
      try {
        const data = await lookup(key, JSON.stringify([key, args.networkMode]), cache, pending, () => invoke<T | null>(command, JSON.parse(argsJson)), max);
        if (!disposed) setState({ key, value: { status: data === null ? "missing" : "ready", data } });
      } catch (error) {
        if (disposed) return;
        const retrying = schedule();
        setState({ key, value: { status: "error", data: null, error: retrying ? "Artwork temporarily unavailable · retrying automatically" : "Artwork unavailable" } });
        if (!isArt) setState({ key, value: { status: "error", data: null, error: String(error) } });
      }
    }
    // Shared track snapshot already debounced the initial request.
    timer = window.setTimeout(run, 0);
    return () => { disposed = true; window.clearTimeout(timer); };
  }, [enabled, key, command, argsJson, cache, pending, max, retry]);
  if (!enabled || !key) return { status: "idle", data: null };
  return state.key === key ? state.value : { status: "loading", data: null };
}

// AMS sends track fields separately. Commit a single quiet snapshot for online lookups.
const TRACK_SETTLE_MS = 750;
const DURATION_TOLERANCE_SECONDS = 1;
type ContentTrack = { title: string; artist: string; album: string; duration: number };

function sameContentTrack(a: ContentTrack | null, b: ContentTrack): boolean {
  return a !== null && a.title === b.title && a.artist === b.artist && a.album === b.album
    && (a.duration === b.duration || (a.duration > 0 && b.duration > 0
      && Math.abs(a.duration - b.duration) <= DURATION_TOLERANCE_SECONDS));
}

export function useTrackContent(enabled: boolean, title: string, artist: string, album: string, duration: number, retry: number, networkMode: NetworkMode) {
  const trackTitle = title.trim();
  const trackArtist = artist.trim();
  const trackAlbum = album.trim();
  const trackDuration = Number.isFinite(duration) && duration > 0 ? duration : 0;
  const valid = enabled && Boolean(trackTitle && trackArtist);
  const [settled, setSettled] = useState<ContentTrack | null>(null);
  const current: ContentTrack = { title: trackTitle, artist: trackArtist, album: trackAlbum, duration: trackDuration };
  const stable = valid && sameContentTrack(settled, current);

  useEffect(() => {
    if (!valid) {
      setSettled(null);
      return;
    }
    if (sameContentTrack(settled, { title: trackTitle, artist: trackArtist, album: trackAlbum, duration: trackDuration })) return;
    const timer = window.setTimeout(() => {
      setSettled({ title: trackTitle, artist: trackArtist, album: trackAlbum, duration: trackDuration });
    }, TRACK_SETTLE_MS);
    return () => window.clearTimeout(timer);
  }, [valid, trackTitle, trackArtist, trackAlbum, trackDuration, settled]);

  // Hide old results immediately; cancel pending timers when the metadata changes.
  // Already-dispatched Tauri requests may finish and populate their original cache key.
  const track = stable ? settled : null;
  const lyricKey = track ? JSON.stringify([track.title, track.artist, track.album, Math.round(track.duration)]) : "";
  const artKey = track ? artworkKey(track.artist, track.album) : "";
  const lyrics = useLookup(Boolean(track), lyricKey, "get_track_lyrics", {
    networkMode, title: track?.title ?? "", artist: track?.artist ?? "", album: track?.album ?? "", duration: Math.round(track?.duration ?? 0),
  }, lyricCache, pendingLyrics, 64, retry);
  const artwork = useLookup(Boolean(track), artKey, "get_album_artwork", {
    networkMode, artist: track?.artist ?? "", album: track?.album ?? "", title: track?.title ?? "",
  }, artCache, pendingArt, 12, retry);
  if (valid && !track) {
    const loading = { status: "loading" as const, data: null };
    return { lyrics: loading, artwork: loading, lyricKey };
  }
  return { lyrics, artwork, lyricKey };
}

export function clearMissingTrackContent() {
  for (const [key, value] of lyricCache) if (value === null) lyricCache.delete(key);
  for (const [key, value] of artCache) if (value === null) { artCache.delete(key); missingArtUntil.delete(key); }
}
