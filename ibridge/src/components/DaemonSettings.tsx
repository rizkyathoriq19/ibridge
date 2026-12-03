import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Tile, InlineNotification } from "@carbon/react";
import { useLiveSnapshot } from "../hooks/useLiveSnapshot";

type Status = { loadState: string; activeState: string; subState: string; unitFileState: string; result: string };
type Action = "start" | "stop" | "restart" | "enable" | "disable";

export default function DaemonSettings({ mediaReady }: { mediaReady: boolean }) {
  const { snapshot: status, error, refresh } = useLiveSnapshot<Status>("get_daemon_status", "daemon-changed", 4000);
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const [confirm, setConfirm] = useState<"stop" | "restart" | null>(null);
  const [actionError, setActionError] = useState("");
  const loaded = status?.loadState === "loaded";
  const running = status?.activeState === "active";
  const stopped = status?.activeState === "inactive" || status?.activeState === "failed";
  const autostart = status?.unitFileState === "enabled";
  const canToggle = loaded && ["enabled", "disabled"].includes(status?.unitFileState ?? "");

  async function act(action: Action) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true); setActionError(""); setConfirm(null);
    try { await invoke("daemon_action", { action }); }
    catch (err) { setActionError(String(err)); }
    finally { refresh(); lock.current = false; setBusy(false); }
  }

  return <Tile className="daemon-settings">
    <div className="daemon-heading">
      <div><h3>Background service</h3><p className="muted">ibridge.service · systemd user service</p></div>
      <span className={`daemon-state ${running ? "running" : ""}`}><span className="status-dot" />{status?.activeState ?? "Unknown"}</span>
    </div>
    {error && <InlineNotification kind="warning" title="Service status unavailable" subtitle={error} lowContrast hideCloseButton />}
    {status && !loaded && <InlineNotification kind="warning" title="Service not loaded" subtitle={`Load state: ${status.loadState}. Install or repair the user service first.`} lowContrast hideCloseButton />}
    {actionError && <InlineNotification kind="error" title="Service action failed" subtitle={actionError} onCloseButtonClick={() => setActionError("")} />}
    <div className="details daemon-details">
      <div><span>Process state</span><span>{status?.subState || "Unknown"}</span></div>
      <div><span>Last service result</span><span>{status?.result || "Unknown"}</span></div>
      <div><span>Apple Media Service</span><span>{mediaReady ? "Ready" : running ? "Waiting for iPhone" : "Unavailable"}</span></div>
    </div>
    <div className="daemon-actions">
      <button type="button" className="lyrics-follow" disabled={busy || !loaded || !stopped} onClick={() => void act("start")}>Start</button>
      <button type="button" className="lyrics-follow" disabled={busy || !loaded || !running} onClick={() => setConfirm("stop")}>Stop</button>
      <button type="button" className="lyrics-follow" disabled={busy || !loaded || !running} onClick={() => setConfirm("restart")}>Restart</button>
      <button type="button" className="lyrics-follow" disabled={busy} onClick={refresh}>Refresh</button>
    </div>
    {confirm && <div className="daemon-confirm" role="group" aria-label="Confirm service action">
      <p>{confirm === "stop" ? "Stop" : "Restart"} the background service? iPhone media controls will be interrupted.</p>
      <div className="daemon-actions"><button type="button" className="lyrics-follow" onClick={() => setConfirm(null)}>Cancel</button><button type="button" className="lyrics-follow" onClick={() => void act(confirm)}>Confirm {confirm}</button></div>
    </div>}
    {busy && <p className="muted" role="status">Updating background service...</p>}
    <div className="daemon-autostart">
      <div><h4>Start at login</h4><p className="muted">Autostart state: {status?.unitFileState || "Unknown"}. Does not start or stop the current process.</p></div>
      <button type="button" role="switch" aria-label="Start at login" aria-checked={autostart} disabled={busy || !canToggle} className={`daemon-switch ${autostart ? "enabled" : ""}`} onClick={() => void act(autostart ? "disable" : "enable")}><span /></button>
    </div>
  </Tile>;
}
