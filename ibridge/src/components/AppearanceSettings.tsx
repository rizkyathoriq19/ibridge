import { Tile } from "@carbon/react";
import { DEFAULT_PREFERENCES } from "../preferences";
import type { Preferences, StartupMode, NetworkMode } from "../preferences";

type Props = { value: Preferences; onChange: (patch: Partial<Preferences>) => void; storageError: boolean };
export default function AppearanceSettings({ value, onChange, storageError }: Props) {
  const toggle = (key: "dynamicColors" | "miniLyrics" | "miniPin" | "followLyrics", title: string, detail: string) => (
    <label className="pref-row">
      <span><strong>{title}</strong><small className="muted">{detail}</small></span>
      <input type="checkbox" checked={value[key]} onChange={e => onChange({ [key]: e.currentTarget.checked })} />
    </label>
  );
  return <Tile className="appearance-settings">
    <h3>Appearance &amp; playback</h3>
    <p className="muted">Preferences are saved locally on this desktop.</p>
    <label className="pref-row"><span><strong>Open app in</strong><small className="muted">Applied on next launch, after device setup.</small></span>
      <select className="pairing-select" value={value.startup} onChange={e => onChange({ startup: e.currentTarget.value as StartupMode })}>
        <option value="overview">Overview</option><option value="media">Media</option><option value="mini">Mini Player</option>
      </select>
    </label>
    {toggle("dynamicColors", "Dynamic artwork colors", "Adapt accent colors to the current artwork.")}
    {toggle("miniLyrics", "Mini Player lyrics", "Show lyrics when entering Mini Player.")}
    {toggle("miniPin", "Pin Mini Player", "Request always-on-top when entering Mini Player.")}
    {toggle("followLyrics", "Follow lyrics by default", "Resume automatic scrolling on a new track.")}
    <label className="pref-row"><span><strong>Default lyrics offset</strong><small className="muted">Global timing adjustment for all songs.</small></span>
      <select className="pairing-select" value={value.lyricsOffset} onChange={e => onChange({ lyricsOffset: Number(e.currentTarget.value) })}>
        {Array.from({ length: 41 }, (_, i) => (i - 20) / 2).map(n => <option key={n} value={n}>{n > 0 ? "+" : ""}{n.toFixed(1)} s</option>)}
      </select>
    </label>
    <label className="pref-row"><span><strong>Network mode</strong><small className="muted">Online artwork and lyrics only. Existing requests may finish; new requests use the selected mode.</small></span>
      <select className="pairing-select" value={value.networkMode} onChange={e => onChange({ networkMode: e.currentTarget.value as NetworkMode })}>
        <option value="auto">Automatic (recommended)</option><option value="ipv4">IPv4 only</option><option value="ipv6">IPv6 only</option>
      </select>
    </label>
    {storageError && <p role="alert">Preferences could not be saved. Changes apply to this session only.</p>}
    <button type="button" className="lyrics-follow" onClick={() => onChange({ ...DEFAULT_PREFERENCES, networkMode: value.networkMode })}>Reset appearance preferences</button>
  </Tile>;
}
