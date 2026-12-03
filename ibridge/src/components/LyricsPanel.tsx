import { useEffect, useMemo, useRef, useState } from "react";
import { Tile } from "@carbon/react";
import { Music } from "@carbon/icons-react";
import { activeLine, parseLrc } from "../lyrics";
import type { Lookup, Lyrics } from "../hooks/useTrackContent";

type Props = { defaultFollow: boolean; offset: number; onOffset: (value: number) => void; online: boolean; ready: boolean; lookup: Lookup<Lyrics>; position: number; trackKey: string; onEnable: () => void; onRetry: () => void };

export default function LyricsPanel({ defaultFollow, offset, onOffset, online, ready, lookup, position, trackKey, onEnable, onRetry }: Props) {
  const lines = useMemo(() => parseLrc(lookup.data?.syncedLyrics ?? ""), [lookup.data?.syncedLyrics]);
  const active = activeLine(lines, Math.max(0, position + offset));
  const container = useRef<HTMLDivElement>(null);
  const current = useRef<HTMLParagraphElement>(null);
  const [follow, setFollow] = useState(defaultFollow);
  useEffect(() => { setFollow(defaultFollow); if (container.current) container.current.scrollTop = 0; }, [trackKey, defaultFollow]);
  useEffect(() => {
    const parent = container.current, line = current.current;
    if (!follow || !parent || !line) return;
    const top = line.getBoundingClientRect().top - parent.getBoundingClientRect().top + parent.scrollTop - (parent.clientHeight - line.clientHeight) / 2;
    parent.scrollTo({ top: Math.max(0, top), behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth" });
  }, [active, follow, lines]);
  return (
    <Tile className="lyrics-card">
      <div className="lyrics-heading">
        <span className="section-label"><Music size={16} /> Lyrics</span>
        {lines.length > 0 && <button type="button" className="lyrics-follow" aria-pressed={follow} onClick={() => setFollow(v => !v)}>{follow ? "Following lyrics" : "Resume auto-scroll"}</button>}
      </div>
      {lines.length > 0 && <div className="lyrics-offset" aria-label="Lyrics timing adjustment">
        <span className="muted">Lyrics timing</span>
        <div className="lyrics-tools"><button type="button" className="lyrics-follow" aria-label="Delay lyrics by half a second" disabled={offset <= -10} onClick={() => onOffset(Math.max(-10, offset - .5))}>−0.5s</button>
        <span className="lyrics-offset-value muted">{offset > 0 ? "+" : ""}{offset.toFixed(1)}s</span>
        <button type="button" className="lyrics-follow" aria-label="Advance lyrics by half a second" disabled={offset >= 10} onClick={() => onOffset(Math.min(10, offset + .5))}>+0.5s</button>
        <button type="button" className="lyrics-follow" onClick={() => onOffset(0)}>Reset</button></div>
      </div>}
      {!online ? <div className="lyrics-empty"><span className="lyrics-empty-icon" aria-hidden="true"><Music size={24} /></span><h3>Bring the music to life</h3><p className="muted">Enable online lookup to find cover art and lyrics. Track title, artist, album and duration may be sent to LRCLIB and MusicBrainz.</p><button type="button" className="lyrics-empty-action" onClick={onEnable}>Enable online lookup</button></div>
        : !ready || lookup.status === "idle" ? <div className="lyrics-empty"><span className="lyrics-empty-icon" aria-hidden="true"><Music size={24} /></span><h3>Nothing playing</h3><p className="muted">Play a song on your iPhone.</p></div>
        : lookup.status === "loading" ? <div className="lyrics-empty" role="status">Finding lyrics…</div>
        : lookup.status === "error" ? <div className="lyrics-empty"><span className="lyrics-empty-icon" aria-hidden="true"><Music size={24} /></span><h3>Lyrics unavailable</h3><p className="muted">{lookup.error}</p><button type="button" className="lyrics-empty-action" onClick={onRetry}>Retry</button></div>
        : lookup.data?.instrumental ? <div className="lyrics-empty"><span className="lyrics-empty-icon" aria-hidden="true"><Music size={24} /></span><h3>Instrumental track</h3><p className="muted">No lyrics for this recording.</p></div>
        : lines.length > 0 ? <div ref={container} className="lyrics-scroll" tabIndex={0} aria-label="Synchronized lyrics" onWheel={() => setFollow(false)} onTouchMove={() => setFollow(false)} onKeyDown={e => { if (["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End"].includes(e.key)) setFollow(false); }}>
            {lines.map((line, i) => <p key={`${line.at}-${i}`} ref={i === active ? current : undefined} aria-current={i === active ? "true" : undefined} className={`lyric-line ${i === active ? "active" : i < active ? "past" : ""}`}>{line.text || "♪"}</p>)}
          </div>
        : lookup.data?.plainLyrics?.trim() ? <div className="lyrics-scroll plain-lyrics" tabIndex={0} aria-label="Plain lyrics">{lookup.data.plainLyrics}</div>
        : <div className="lyrics-empty"><span className="lyrics-empty-icon" aria-hidden="true"><Music size={24} /></span><h3>No lyrics found</h3><p className="muted">This recording may not be in the lyrics catalogue yet.</p><button type="button" className="lyrics-empty-action" onClick={onRetry}>Search again</button></div>}
      <div className="lyrics-footer muted">{lines.length > 0 ? "Line-synced" : lookup.data?.plainLyrics ? "Plain lyrics" : "Lyrics"} · LRCLIB</div>
    </Tile>
  );
}
