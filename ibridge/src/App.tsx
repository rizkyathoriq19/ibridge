
import { createElement, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import DeviceCard from "./components/DeviceCard";
import { useLiveSnapshot } from "./hooks/useLiveSnapshot";
import DeviceList from "./components/DeviceList";

import {
  Theme,
  Tile,
  InlineNotification,
} from "@carbon/react";

import {
  Dashboard, Music, Mobile, Settings, Bluetooth, PlayFilled, PauseFilled,
  SkipBackFilled, SkipForwardFilled, VolumeDown, VolumeUp,
} from "@carbon/icons-react";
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
  const [page, setPage] = useState<Page>("Overview");

  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const commandLock = useRef(false);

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

  const playing = media?.playbackStatus === "Playing";
  const reportedVolume = (media?.volume ?? 0) * 100;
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
    <Tile className="media-card">
      <div className="media-heading">
        <span className="section-label"><Music size={16} /> Now playing</span>
        <span className={`playback-pill ${playing ? "is-playing" : ""}`}>
          <span className="status-dot" />
          {mediaReady ? media?.playbackStatus || "Ready" : "Unavailable"}
        </span>
      </div>
      <div className="track-info">
        <div className="artwork" aria-hidden="true"><Music size={64} /></div>
        <div className="track-text">
          <h3>{media?.title || "Nothing playing"}</h3>
          <p className="track-artist">{media?.artist || "Play music on your iPhone"}</p>
          {media?.album && <p className="muted">{media.album}</p>}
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
          <div className="volume-track" role="progressbar" aria-label="Reported volume"
            aria-valuemin={0} aria-valuemax={100} aria-valuenow={mediaReady ? Math.round(volume) : undefined}>
            <div className="progress-value" style={{ width: `${mediaReady ? volume : 0}%` }} />
          </div>
          <button type="button" className="icon-control volume-button" aria-label="Volume up"
            title="Volume up" disabled={busy || !mediaReady}
            onClick={() => void control("volume-up")}><VolumeUp size={20} /></button>
        </div>
        <p className="muted">Relative volume control · iPhone audio output</p>
      </div>
    </Tile>
  );

  return (
    <Theme theme="g100" className="app">
      <header className="app-header">
        <div className="brand-mark"><Mobile size={20} /></div>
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
      </header>

      <div className="app-body">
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
          <div className="page-heading">
            <h1>{page}</h1>

            <p className="muted">
              Manage your iPhone from Linux.
            </p>
          </div>

          {error && (
            <InlineNotification
              kind="error"
              title="Media command failed"
              subtitle={error}
              onCloseButtonClick={() => setError("")}
            />
          )}

          {page === "Overview" && (
            <div className="overview-grid">
              {mediaCard}
              {serviceCard}
            </div>
          )}

          {page === "Media" && <div className="media-page">{mediaCard}</div>}

          {page === "Devices" && (
            <>
              {serviceCard}
              <DeviceList />
            </>
          )}

          {page === "Settings" && (
            <Tile>
              <h3>Application settings</h3>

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
      </div>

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

