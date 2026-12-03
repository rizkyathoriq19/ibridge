import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Tile, InlineNotification } from "@carbon/react";
import { Bluetooth, Search, Stop } from "@carbon/icons-react";
import { useLiveSnapshot } from "../hooks/useLiveSnapshot";

type DiscoveryStatus = {
  phase: "idle" | "starting" | "scanning" | "stopping";
  error: string | null;
};

export default function DiscoveryPanel() {
  const { snapshot, error, refresh } = useLiveSnapshot<DiscoveryStatus>(
    "get_discovery_status", "discovery-changed", 2000,
  );
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState("");
  const phase = snapshot?.phase;
  const active = phase === "starting" || phase === "scanning";
  async function toggle() {
    if (busy || !phase || phase === "stopping") return;
    setBusy(true);
    setActionError("");
    try {
      await invoke(active ? "stop_discovery" : "start_discovery");
    } catch (err) {
      setActionError(String(err));
    } finally {
      refresh();
      setBusy(false);
    }
  }
  const message = phase === "starting" ? "Preparing Bluetooth scan…" :
    phase === "scanning" ? "Searching for nearby LE devices…" :
    phase === "stopping" ? "Stopping scan…" : "Scan for 15 seconds. Results appear in Known devices.";
  const failure = actionError || error || snapshot?.error;
  return (
    <Tile className="discovery-card">
      <div className="discovery-heading">
        <div className="discovery-icon"><Bluetooth size={24} /></div>
        <div className="discovery-copy">
          <h3>Discover devices</h3>
          <p className="muted" role="status">{message}</p>
        </div>
        <button type="button" className="discovery-action" onClick={() => void toggle()}
          disabled={busy || !phase || phase === "stopping"}>
          {active ? <Stop size={16} /> : <Search size={16} />}
          {active ? "Stop scan" : phase === "stopping" ? "Stopping…" : "Scan for devices"}
        </button>
      </div>
      {active && <div className="discovery-progress" aria-hidden="true"><span /></div>}
      {failure && <InlineNotification kind="warning" title="Bluetooth discovery" subtitle={failure} lowContrast hideCloseButton />}
      <p className="muted">LE scan only. Devices are not paired or connected automatically. Not every iPhone is visible in a BLE scan.</p>
    </Tile>
  );
}
