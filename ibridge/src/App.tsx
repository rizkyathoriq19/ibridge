
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

import {
  Theme,
  Button,
  Tile,
  Tag,
  InlineNotification,
} from "@carbon/react";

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
};

type Page = "Overview" | "Media" | "Devices" | "Settings";

const pages: Page[] = [
  "Overview",
  "Media",
  "Devices",
  "Settings",
];

function formatTime(seconds: number) {
  const safe = Math.max(0, Math.floor(seconds || 0));

  return `${Math.floor(safe / 60)}:${String(
    safe % 60
  ).padStart(2, "0")}`;
}

function App() {
  const [page, setPage] = useState<Page>("Overview");
  const [media, setMedia] =
    useState<MediaSnapshot | null>(null);

  const [available, setAvailable] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;

    async function refresh() {
      try {
        const snapshot = await invoke<MediaSnapshot>(
          "get_media"
        );

        if (!disposed) {
          setMedia(snapshot);
          setAvailable(true);
        }
      } catch {
        if (!disposed) {
          setMedia(null);
          setAvailable(false);
        }
      } finally {
        if (!disposed) {
          timer = setTimeout(refresh, 1000);
        }
      }
    }

    void refresh();

    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, []);

  async function control(action: string) {
    if (busy) return;

    setBusy(true);
    setError("");

    try {
      await invoke("media_control", { action });
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  const playing = media?.playbackStatus === "Playing";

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
            (media.position / media.duration) * 100
          )
        )
      : 0;

  const serviceCard = (
    <Tile className="service-card">
      <div className="section-label">
        MEDIA SERVICE
      </div>

      <div className="service-heading">
        <h3>Apple iPhone</h3>

        <Tag type={mediaReady ? "green" : "gray"}>
          {mediaReady
            ? "Available"
            : "Waiting for media"}
        </Tag>
      </div>

      <p className="muted">
        Apple Media Service
      </p>

      <div className="details">
        <div>
          <span>Connection policy</span>
          <span>BLE-first</span>
        </div>

        <div>
          <span>MPRIS interface</span>
          <span>
            {available ? "Available" : "Unavailable"}
          </span>
        </div>

        <div>
          <span>Audio transport</span>
          <span>Not managed by iBridge</span>
        </div>
      </div>
    </Tile>
  );

  const mediaCard = (
    <Tile className="media-card">
      <div className="section-label">
        NOW PLAYING
      </div>

      <div className="track-info">
        <div className="artwork">♫</div>

        <div className="track-text">
          <h3>
            {media?.title || "Nothing playing"}
          </h3>

          <p>
            {media?.artist || "Unknown artist"}
          </p>

          <p className="muted">
            {media?.album || "—"}
          </p>
        </div>
      </div>

      <div
        className="progress-track"
        role="progressbar"
        aria-label="Playback progress"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(progress)}
      >
        <div
          className="progress-value"
          style={{ width: `${progress}%` }}
        />
      </div>

      <div className="time-labels">
        <span>
          {formatTime(media?.position ?? 0)}
        </span>

        <span>
          {formatTime(media?.duration ?? 0)}
        </span>
      </div>

      <div className="media-controls">
        <Button
          kind="tertiary"
          disabled={busy || !media?.canGoPrevious}
          onClick={() => void control("previous")}
        >
          Previous
        </Button>

        <Button
          disabled={
            busy ||
            !(playing
              ? media?.canPause
              : media?.canPlay)
          }
          onClick={() =>
            void control(playing ? "pause" : "play")
          }
        >
          {playing ? "Pause" : "Play"}
        </Button>

        <Button
          kind="tertiary"
          disabled={busy || !media?.canGoNext}
          onClick={() => void control("next")}
        >
          Next
        </Button>
      </div>

      <div className="details">
        <div>
          <span>Playback</span>
          <span>
            {media?.playbackStatus || "Unavailable"}
          </span>
        </div>

        <div>
          <span>Volume</span>
          <span>
            {media
              ? `${Math.round(media.volume * 100)}%`
              : "—"}
          </span>
        </div>
      </div>
    </Tile>
  );

  return (
    <Theme theme="g100" className="app">
      <header className="app-header">
        <div className="brand">
          i<span>Bridge</span>
        </div>

        <span className="muted">
          Desktop
        </span>
      </header>

      <div className="app-body">
        <aside className="sidebar">
          <div className="section-label">
            WORKSPACE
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
                onClick={() => setPage(item)}
              >
                {item}
              </button>
            ))}
          </nav>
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
            <>
              {serviceCard}
              {mediaCard}
            </>
          )}

          {page === "Media" && mediaCard}

          {page === "Devices" && (
            <>
              {serviceCard}

              <Tile>
                <h4>Device management</h4>
                <p className="muted">
                  Discovery and pairing will be
                  available in a future version.
                </p>
              </Tile>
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

