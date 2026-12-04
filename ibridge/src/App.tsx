
import { createElement, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import DeviceCard from "./components/DeviceCard";
import { useLiveSnapshot } from "./hooks/useLiveSnapshot";
import DeviceList from "./components/DeviceList";
import DiscoveryPanel from "./components/DiscoveryPanel";
import PairingPanel from "./components/PairingPanel";
import SetupPanel from "./components/SetupPanel";
import DaemonSettings from "./components/DaemonSettings";

import {
  Theme,
  Tile,
  InlineNotification,
} from "@carbon/react";

import {
  Dashboard, Music, Mobile, Settings, Bluetooth, PlayFilled, PauseFilled,
  SkipBackFilled, SkipForwardFilled, VolumeDown, VolumeUp,
} from "@carbon/icons-react";
import LyricsPanel from "./components/LyricsPanel";
import DeviceSummary from "./components/DeviceSummary";
import { useArtworkAccent } from "./hooks/useArtworkAccent";
import type { CSSProperties } from "react";
import VolumeSlider from "./components/VolumeSlider";
import { useTrackContent, clearMissingTrackContent, invalidateArtwork } from "./hooks/useTrackContent";
import { readPreferences, writePreferences } from "./preferences";
import type { Preferences } from "./preferences";
import AppearanceSettings from "./components/AppearanceSettings";
import MirroringSettings from "./components/MirroringSettings";
import "./App.scss";

type MediaSnapshot = {
  title: string;
  artist: string;
  album: string;
  playbackStatus: string;
  position: number;
  duration: number;
  volume: number;
  canPlay: boolean;
  canPause: boolean;
  canGoNext: boolean;
  canGoPrevious: boolean;
  rate: number;
};

type Page = "Overview" | "Media" | "Devices" | "Settings";

const pages: Page[] = [
  "Overview",
  "Media",
  "Devices",
  "Settings",
];

const navIcons = { Overview: Dashboard, Media: Music, Devices: Mobile, Settings };

function formatTime(seconds: number) {
  const safe = Math.max(0, Math.floor(seconds || 0));

  return `${Math.floor(safe / 60)}:${String(
    safe % 60
  ).padStart(2, "0")}`;
}

function App() {
  const [preferences, setPreferences] = useState(readPreferences);
  const [preferencesError, setPreferencesError] = useState(false);
  const startupHandled = useRef(false);
  const startupMode = useRef(preferences.startup);
  function updatePreferences(patch: Partial<Preferences>) {
    setPreferences(previous => ({ ...previous, ...patch }));
  }
  useEffect(() => { setPreferencesError(!writePreferences(preferences)); }, [preferences]);
  const [page, setPage] = useState<Page>("Overview");
  const { snapshot: setup, error: setupError, refresh: refreshSetup } = useLiveSnapshot<{ configured: boolean }>("get_setup_status", "setup-changed", 15000);
  const needsSetup = setup?.configured === false;
  useEffect(() => {
    if (needsSetup) setPage("Devices");
  }, [needsSetup]);
  const [focusMode, setFocusMode] = useState(false);
  const [miniMode, setMiniMode] = useState(false);

  const [miniPin, setMiniPin] = useState(false);
  const [windowBusy, setWindowBusy] = useState(false);
  const [windowError, setWindowError] = useState("");

  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const commandLock = useRef(false);
  const [volumeTarget, setVolumeTarget] = useState(false);
  const [confirmedVolume, setConfirmedVolume] = useState<{value: number; at: number} | null>(null);
  const latestVolume = useRef<number | null>(null);
  const volumeRunning = useRef(false);
  const [onlineContent, setOnlineContent] = useState(() => {
    try { return localStorage.getItem("ibridge.onlineContent") === "true"; }
    catch { return false; }
  });
  const [lookupRetry, setLookupRetry] = useState(0);
  function changeOnline(enabled: boolean) {
    setOnlineContent(enabled);
    try { localStorage.setItem("ibridge.onlineContent", String(enabled)); } catch { /* optional storage */ }
  }
  function retryContent() {
    clearMissingTrackContent();
    setLookupRetry(n => n + 1);
  }

  const {
    snapshot: media,
    sampledAt,
    error: mediaError,
    refresh: refreshMedia,
  } = useLiveSnapshot<MediaSnapshot>(
    "get_media",
    "media-changed",
    15000,
  );

  const available = media !== null;

  const [clock, setClock] = useState(
    () => performance.now()
  );

  async function changeMini(enabled: boolean) {
    if (windowBusy || commandLock.current) return;
    setWindowBusy(true);
    setWindowError("");
    startupHandled.current = true;
    try {
      let pinned = await invoke<boolean>("set_mini_window", { enabled });
      setMiniMode(enabled);
      setMiniPin(pinned);
      if (enabled && pinned !== preferences.miniPin) {
        pinned = await invoke<boolean>("set_mini_pin", { enabled: preferences.miniPin });
        setMiniPin(pinned);
      }
    } catch (err) {
      setWindowError(String(err));
    } finally {
      setWindowBusy(false);
    }
  }

  useEffect(() => {
    if (startupHandled.current || !setup) return;
    startupHandled.current = true;
    if (!setup.configured) return;
    if (startupMode.current === "media") setPage("Media");
    if (startupMode.current === "mini") void changeMini(true);
  }, [setup]);

  async function changePin() {
    if (windowBusy) return;
    setWindowBusy(true);
    setWindowError("");
    try {
      const requested = !miniPin;
      const pinned = await invoke<boolean>("set_mini_pin", { enabled: requested });
      setMiniPin(pinned);
      updatePreferences({ miniPin: pinned });
    } catch (err) {
      setWindowError(String(err));
    } finally {
      setWindowBusy(false);
    }
  }

  async function control(action: string) {
    if (commandLock.current) return;
    commandLock.current = true;

    setBusy(true);
    setError("");

    try {
      await invoke("media_control", { action });
      refreshMedia();
    } catch (err) {
      setError(String(err));
    } finally {
      commandLock.current = false;
      setBusy(false);
    }
  }

  async function adjustVolume(percent: number) {
    if (commandLock.current && !volumeRunning.current) return;
    latestVolume.current = Math.max(0, Math.min(100, percent));
    if (volumeRunning.current) return;
    volumeRunning.current = true;
    commandLock.current = true;
    setBusy(true);
    setError("");
    setVolumeTarget(true);
    setConfirmedVolume(null);
    let owner: string | null = null;
    let stepHint: number | null = null;
    const started = performance.now();
    try {
      for (let i = 0; i < 32 && performance.now() - started < 25000; i++) {
        const target: number | null = latestVolume.current;
        if (target === null) break;
        const result: { actual: number; before: number; owner: string } = await invoke("set_volume_target", {
          target: target / 100, expectedOwner: owner, stepHint,
        });
        owner = result.owner;
        setConfirmedVolume({ value: result.actual * 100, at: performance.now() });
        const step = Math.abs(result.actual - result.before);
        if (step > 0.001) stepHint = step;
        refreshMedia();
        // Re-evaluate the latest drag target, not a queue of stale targets.
        if (latestVolume.current !== target) continue;
        const desired = target / 100;
        const crossed = (result.before < desired && result.actual >= desired) || (result.before > desired && result.actual <= desired);
        if (step <= 0.001 || crossed || Math.abs(result.actual - desired) <= 0.015) break;
      }
    } catch (err) {
      setError(String(err));
    } finally {
      latestVolume.current = null;
      volumeRunning.current = false;
      commandLock.current = false;
      setBusy(false);
      setVolumeTarget(false);
      refreshMedia();
    }
  }


  const playing = media?.playbackStatus === "Playing";
  const reportedVolume = confirmedVolume && sampledAt < confirmedVolume.at ? confirmedVolume.value : (media?.volume ?? 0) * 100;
  const volume = Number.isFinite(reportedVolume)
    ? Math.max(0, Math.min(100, reportedVolume)) : 0;
  
  useEffect(() => {
    if (!playing) return;
    setClock(performance.now());

    const timer = window.setInterval(() => {
      setClock(performance.now());
    }, 250);

    return () => {
      window.clearInterval(timer);
    };
  }, [playing]);

  const estimatedPosition =
    (media?.position ?? 0) +
    (playing
      ? Math.max(0, clock - sampledAt) /
        1000 *
        (media?.rate ?? 1)
      : 0);

  const position =
    media && media.duration > 0
      ? Math.min(
          media.duration,
          Math.max(0, estimatedPosition),
        )
      : Math.max(0, estimatedPosition);

  const mediaReady = Boolean(
    media?.canPlay ||
    media?.canPause ||
    media?.canGoNext ||
    media?.canGoPrevious
  );

  const { lyrics, artwork, lyricKey } = useTrackContent(
    onlineContent && mediaReady,
    media?.title ?? "", media?.artist ?? "", media?.album ?? "", media?.duration ?? 0,
    lookupRetry, preferences.networkMode,
  );
  const [brokenArtwork, setBrokenArtwork] = useState<string | null>(null);
  const cover = artwork.data && artwork.data !== brokenArtwork ? artwork.data : null;
  const palette = useArtworkAccent(preferences.dynamicColors ? cover : null);
  const progress =
    media && media.duration > 0
      ? Math.min(
          100,
          Math.max(
            0,
            (position / media.duration) * 100,
          ),
        )
      : 0;

  const serviceCard = (
    <DeviceCard
      mediaReady={mediaReady}
      available={available}
    />
  );

  const mediaCard = (
    <Tile className={`media-card ${busy && mediaReady ? "is-command-busy" : ""}`}>
      <div className="media-heading">
        <span className="section-label"><Music size={16} /> Now playing</span>
        <span className={`playback-pill ${playing ? "is-playing" : ""}`}>
          <span className="status-dot" />
          {mediaReady ? media?.playbackStatus || "Ready" : "Unavailable"}
        </span>
      </div>
      <div className="track-info">
        <div className={`artwork ${cover ? "has-cover" : ""}`}>
          {cover ? <img key={cover} src={cover} alt="Album cover" onError={() => { setBrokenArtwork(cover); invalidateArtwork(media?.artist ?? "", media?.album ?? ""); }} /> : <Music size={64} aria-hidden="true" />}
        </div>
        <div className="track-text">
          <h3>{media?.title || "Nothing playing"}</h3>
          <p className="track-artist">{media?.artist || "Play music on your iPhone"}</p>
          {media?.album && <p className="muted">{media.album}</p>}
          {cover && <p className="artwork-credit">Artwork · Cover Art Archive</p>}
          {!cover && onlineContent && mediaReady && <div className="artwork-status" role="status">
            <span className="muted">{artwork.status === "loading" ? "Finding artwork…" : artwork.status === "error" ? artwork.error || "Artwork lookup failed" : artwork.data ? "Image could not be displayed" : artwork.status === "idle" ? "Waiting for album metadata" : "Cover not found"}</span>
          </div>}
        </div>
      </div>
      <div className="progress-track" role="progressbar" aria-label="Playback progress"
        aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress)}>
        <div className="progress-value" style={{ width: `${progress}%` }} />
      </div>
      <div className="time-labels">
        <span>{formatTime(position)}</span><span>{formatTime(media?.duration ?? 0)}</span>
      </div>
      <div className="media-controls">
        <button type="button" className="icon-control" aria-label="Previous track"
          title="Previous track" disabled={busy || !media?.canGoPrevious}
          onClick={() => void control("previous")}><SkipBackFilled size={24} /></button>
        <button type="button" className="icon-control primary-control"
          aria-label={playing ? "Pause" : "Play"} title={playing ? "Pause" : "Play"}
          disabled={busy || !(playing ? media?.canPause : media?.canPlay)}
          onClick={() => void control(playing ? "pause" : "play")}>
          {playing ? <PauseFilled size={28} /> : <PlayFilled size={28} />}
        </button>
        <button type="button" className="icon-control" aria-label="Next track"
          title="Next track" disabled={busy || !media?.canGoNext}
          onClick={() => void control("next")}><SkipForwardFilled size={24} /></button>
      </div>
      <div className="volume-section">
        <div className="volume-heading">
          <span>iPhone volume</span>
          <strong>{mediaReady ? `${Math.round(volume)}%` : "—"}</strong>
        </div>
        <div className="volume-controls">
          <button type="button" className="icon-control volume-button" aria-label="Volume down"
            title="Volume down" disabled={busy || !mediaReady}
            onClick={() => void control("volume-down")}><VolumeDown size={20} /></button>
          <VolumeSlider value={volume} disabled={(busy && !volumeTarget) || !mediaReady}
            onChange={percent => void adjustVolume(percent)} />
          <button type="button" className="icon-control volume-button" aria-label="Volume up"
            title="Volume up" disabled={busy || !mediaReady}
            onClick={() => void control("volume-up")}><VolumeUp size={20} /></button>
        </div>
        <p className="muted" role="status">{volumeTarget ? "Adjusting iPhone volume…" : "Drag or click to adjust iPhone volume"}</p>
      </div>
    </Tile>
  );

  const mediaLayout = (
    <div className="media-experience-grid">
      {mediaCard}
      <LyricsPanel defaultFollow={preferences.followLyrics} offset={preferences.lyricsOffset} onOffset={value => updatePreferences({ lyricsOffset: value })} online={onlineContent} ready={mediaReady} lookup={lyrics} position={position}
        trackKey={lyricKey} onEnable={() => changeOnline(true)} onRetry={retryContent} />
    </div>
  );

  return (
    <Theme theme="g100" className={`app ${miniMode ? "mini-mode" : focusMode ? "focus-mode" : ""}`} style={{ "--ib-accent": palette.accent, "--ib-tint": palette.tint } as CSSProperties}>
      <header className="app-header">
        <div className="brand-mark"><img src="/ibridge.svg" alt="" width={32} height={32} /></div>
        <div className="brand">
          i<span>Bridge</span>
        </div>

        <span className="muted">
          Desktop
        </span>
        <span className="header-status">
          <span className={`status-dot ${mediaReady ? "online" : ""}`} />
          {mediaReady ? "Media available" : available ? "Waiting for media" : "Service unavailable"}
        </span>
        <div className="mini-toolbar">
          {miniMode && <>
            <button type="button" className="lyrics-follow" aria-pressed={preferences.miniLyrics} onClick={() => updatePreferences({ miniLyrics: !preferences.miniLyrics })}>Lyrics</button>
            <button type="button" className="lyrics-follow" aria-pressed={miniPin} disabled={windowBusy} onClick={() => void changePin()}>{miniPin ? "Unpin" : "Pin"}</button>
          </>}
          <button type="button" className="lyrics-follow" disabled={windowBusy || busy} onClick={() => void changeMini(!miniMode)}>{miniMode ? "Expand" : "Mini player"}</button>
        </div>
      </header>

      {miniMode ? <main className="main-content">
        {windowError && <p className="mini-message" role="status">{windowError}</p>}
        {error && <p className="mini-message" role="alert">{error}</p>}
        {mediaError && <p className="mini-message" role="status">{mediaError}</p>}
        <div className="media-experience-grid">
          {mediaCard}
          {preferences.miniLyrics && <LyricsPanel defaultFollow={preferences.followLyrics} offset={preferences.lyricsOffset} onOffset={value => updatePreferences({ lyricsOffset: value })} online={onlineContent} ready={mediaReady} lookup={lyrics} position={position}
            trackKey={lyricKey} onEnable={() => changeOnline(true)} onRetry={retryContent} />}
        </div>
        <DeviceSummary mediaReady={mediaReady} onDetails={() => { setFocusMode(false); setPage("Devices"); void changeMini(false); }} />
      </main> : <div className="app-body">
        <aside className="sidebar">
          <div className="section-label">
            Workspace
          </div>

          <nav aria-label="Main navigation">
            {pages.map((item) => (
              <button
                key={item}
                className={`nav-item ${
                  page === item ? "active" : ""
                }`}
                aria-current={
                  page === item ? "page" : undefined
                }
                aria-label={item}
                title={item}
                disabled={volumeTarget}
                onClick={() => setPage(item)}
              >
                {createElement(navIcons[item], { size: 20 })}
                <span>{item}</span>
              </button>
            ))}
          </nav>
          <div className="sidebar-note">
            <Bluetooth size={20} />
            <div><strong>BLE-first</strong><p className="muted">Native iPhone integration</p></div>
          </div>
        </aside>

        <main className="main-content">
          {windowError && <p className="mini-message" role="status">{windowError}</p>}
          <div className="page-heading">
            <div><h1>{focusMode ? "Now playing" : page}</h1>
              <p className="muted">{focusMode ? "Focus on the music" : "Your iPhone, on your desktop."}</p></div>
            {(page === "Overview" || page === "Media") && <button type="button" className="lyrics-follow" aria-pressed={focusMode} onClick={() => setFocusMode(v => !v)}>{focusMode ? "Exit focus mode" : "Focus mode"}</button>}
          </div>

          {error && (
            <InlineNotification
              kind="error"
              title="Media command failed"
              subtitle={error}
              onCloseButtonClick={() => setError("")}
            />
          )}

          {setupError && <InlineNotification kind="warning" title="Unable to check setup" subtitle={setupError} lowContrast hideCloseButton />}
          {page === "Overview" && needsSetup && <Tile className="first-run-card"><h3>Set up your iPhone</h3><p className="muted">Choose a phone before starting the service.</p><button type="button" className="discovery-action" onClick={() => { setFocusMode(false); setPage("Devices"); }}>Open device setup</button></Tile>}
          {page === "Overview" && !needsSetup && (
            <>
              <DeviceSummary mediaReady={mediaReady} onDetails={() => { setFocusMode(false); setPage("Devices"); }} />
              {mediaLayout}
            </>
          )}

          {page === "Media" && mediaLayout}

          {page === "Devices" && (
            <>
              {needsSetup ? <SetupPanel onSaved={() => { refreshSetup(); setPage("Settings"); }} /> : serviceCard}
              <DiscoveryPanel />
              <PairingPanel />
              <DeviceList />
            </>
          )}

          {page === "Settings" && (
            <>
            <DaemonSettings mediaReady={mediaReady} />
            <AppearanceSettings value={preferences} onChange={updatePreferences} storageError={preferencesError} />
            <MirroringSettings />
            <Tile>
              <h3>Application settings</h3>
              <div className="online-setting">
                <div><h4>Online artwork &amp; lyrics</h4><p className="muted">Sends track metadata to LRCLIB and MusicBrainz. No Bluetooth address is sent. Successful artwork is cached locally; lyrics are cached in memory.</p></div>
                <button type="button" className="lyrics-follow" aria-pressed={onlineContent} onClick={() => changeOnline(!onlineContent)}>{onlineContent ? "Disable online lookup" : "Enable online lookup"}</button>
              </div>

              <div className="details">
                <div>
                  <span>Theme</span>
                  <span>Carbon G100</span>
                </div>

                <div>
                  <span>Backend</span>
                  <span>Native Rust</span>
                </div>

                <div>
                  <span>Communication</span>
                  <span>D-Bus / MPRIS</span>
                </div>

                <div>
                  <span>Version</span>
                  <span>0.1.0-dev</span>
                </div>
              </div>
            </Tile>
            </>
          )}

          {mediaError && (
            <InlineNotification
              kind="warning"
              title="Media service unavailable"
              subtitle={mediaError}
              lowContrast
              hideCloseButton
            />
          )}
        </main>
      </div>}

      <footer className="statusbar">
        <span
          className={`status-dot ${
            available ? "online" : ""
          }`}
        />

        <span>
          {available
            ? "MPRIS available"
            : "MPRIS unavailable"}
        </span>

        <span className="status-version">
          iBridge v0.1.0-dev
        </span>
      </footer>
    </Theme>
  );
}

export default App;

