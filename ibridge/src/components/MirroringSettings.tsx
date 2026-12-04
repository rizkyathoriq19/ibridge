import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button, Tile } from "@carbon/react";

type Options = {
  decoder: "auto" | "vaapi" | "software";
  renderer: "wayland" | "opengl";
  quality: "hd" | "full-hd";
  frameRate: "fps30" | "fps60";
  sync: boolean;
};
type Status = { available: boolean; running: boolean; lastExit: string | null; logs: string[] };
const defaults: Options = { decoder: "auto", renderer: "wayland", quality: "hd", frameRate: "fps60", sync: true };

export default function MirroringSettings() {
  const [options, setOptions] = useState<Options>(defaults);
  const [status, setStatus] = useState<Status | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [pollError, setPollError] = useState("");
  useEffect(() => {
    if (busy) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const next = await invoke<Status>("get_mirroring_status");
        if (!disposed) { setStatus(next); setPollError(""); }
      } catch (e) { if (!disposed) setPollError(String(e)); }
      finally { if (!disposed) timer = setTimeout(poll, 1000); }
    }
    void poll();
    return () => { disposed = true; clearTimeout(timer); };
  }, [busy]);
  async function action(start: boolean) {
    setBusy(true); setError("");
    try {
      setStatus(await invoke<Status>(start ? "start_mirroring" : "stop_mirroring", start ? { options } : {}));
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }
  const locked = busy || !!status?.running;
  return <Tile className="appearance-settings">
    <h3>Screen mirroring <small className="muted">· Preview</small></h3>
    <p className="muted">AirPlay over a trusted local network. Video opens in a separate window. PIN required for every connection.</p>
    <p role="status">{!status ? "Checking receiver…" : status.running ? "Receiver process running" : status.available ? "Receiver stopped" : "UxPlay or GStreamer tools missing"}</p>
    {!status?.running && <>
    <label className="pref-row"><span>Resolution</span><select className="pairing-select" disabled={locked} value={options.quality} onChange={e => { const next = e.currentTarget.value as Options["quality"]; setOptions(v => ({ ...v, quality: next })); }}><option value="hd">720p</option><option value="full-hd">1080p</option></select></label>
    <label className="pref-row"><span>Frame rate</span><select className="pairing-select" disabled={locked} value={options.frameRate} onChange={e => { const next = e.currentTarget.value as Options["frameRate"]; setOptions(v => ({ ...v, frameRate: next })); }}><option value="fps30">30 FPS</option><option value="fps60">60 FPS</option></select></label>
    <label className="pref-row"><span>Decoder</span><select className="pairing-select" disabled={locked} value={options.decoder} onChange={e => { const next = e.currentTarget.value as Options["decoder"]; setOptions(v => ({ ...v, decoder: next })); }}><option value="auto">Automatic</option><option value="vaapi">VA-API (Intel/AMD)</option><option value="software">Software</option></select></label>
    <label className="pref-row"><span>Renderer</span><select className="pairing-select" disabled={locked} value={options.renderer} onChange={e => { const next = e.currentTarget.value as Options["renderer"]; setOptions(v => ({ ...v, renderer: next })); }}><option value="wayland">Wayland</option><option value="opengl">OpenGL</option></select></label>
    <label className="pref-row"><span>Timestamp synchronization</span><input type="checkbox" checked={options.sync} disabled={locked} onChange={e => { const next = e.currentTarget.checked; setOptions(v => ({ ...v, sync: next })); }}/></label>
    </>}
    <Button size="sm" kind={status?.running ? "danger" : "primary"} disabled={busy || !status || (!status.running && !status.available)} onClick={() => void action(!status?.running)}>{busy ? "Working…" : status?.running ? "Stop receiver" : "Start receiver"}</Button>
    <p className="muted">TCP/UDP 35000–35002. Start Avahi if required. No firewall changes are made by iBridge. Receiver audio is disabled.</p>
    {status?.running && <><p>Select iBridge in iPhone Control Center. Look for the PIN in the session output below.</p><pre className="mirror-output" aria-label="Receiver session output">{status.logs.join("\n") || "Waiting for receiver output…"}</pre><p className="muted">Output may contain a connection PIN or device information. Do not share it without redacting.</p></>}
    {status?.lastExit && <p role="alert">{status.lastExit}</p>}
    {(error || pollError) && <p role="alert">{error || pollError}</p>}
  </Tile>;
}
