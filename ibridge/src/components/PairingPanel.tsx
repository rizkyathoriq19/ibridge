import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Tile, InlineNotification } from "@carbon/react";
import { Bluetooth } from "@carbon/icons-react";
import { useLiveSnapshot } from "../hooks/useLiveSnapshot";

type Candidate = { id: string; name: string; address: string; paired: boolean; selected: boolean; icon: string };
type PairStatus = { phase: "idle" | "starting" | "pairing" | "confirm" | "canceling"; name: string; passkey: string | null; promptId: number | null; message: string | null; error: string | null };
export default function PairingPanel() {
  const { snapshot: status, error, refresh } = useLiveSnapshot<PairStatus>("get_pairing_status", "pairing-changed", 1000);
  const { snapshot: devices } = useLiveSnapshot<Candidate[]>("list_devices", "device-changed", 30000);
  const [chosen, setChosen] = useState("");
  const [trust, setTrust] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState("");
  const active = !!status && status.phase !== "idle";
  const options = (devices ?? []).filter(d => !d.paired && !d.selected);
  const selected = options.find(d => d.id === chosen);
  async function action(command: string, args?: Record<string, unknown>) {
    if (busy) return;
    setBusy(true); setActionError("");
    try { await invoke(command, args); }
    catch (e) { setActionError(String(e)); }
    finally { setBusy(false); refresh(); }
  }
  return <Tile className="pairing-card">
    <div className="discovery-heading">
      <div className="discovery-icon"><Bluetooth size={24} /></div>
      <div className="discovery-copy"><h3>Pair a device</h3><p className="muted">Open Bluetooth settings on the iPhone. Scan first, then stop scanning before pairing.</p></div>
    </div>
    {!active && <>
      <label className="pairing-label" htmlFor="pairing-device">Unpaired devices</label>
      <select id="pairing-device" className="pairing-select" value={selected ? chosen : ""} disabled={busy || !status} onChange={e => setChosen(e.target.value)}>
        <option value="">Choose a device</option>
        {options.map(d => <option key={d.id} value={d.id}>{d.name} ({d.address})</option>)}
      </select>
      {!options.length && <p className="muted">No unpaired devices found. Scan for nearby devices first.</p>}
      <label className="pairing-trust"><input type="checkbox" checked={trust} onChange={e => setTrust(e.target.checked)} disabled={busy} /> Mark this device trusted after successful pairing</label>
      <p className="muted">Pair only your own device. Trust permits future connections without additional authorization. Pairing does not change the iBridge target; not all devices support AMS.</p>
      <button type="button" className="discovery-action" disabled={!selected || busy || !status} onClick={() => { if (selected) void action("start_pairing", { id: selected.id, trust }); }}>Pair device</button>
    </>}
    {active && <div className="pairing-prompt" role="status">
      <h4>{status.phase === "confirm" ? "Confirm pairing code" : status.phase === "canceling" ? "Canceling pairing…" : `Pairing with ${status.name}…`}</h4>
      {status.phase === "confirm" && status.promptId != null ? <>
        <p>Compare this code with the code on {status.name}. Confirm only if they match.</p>
        <div className="pairing-code">{status.passkey}</div>
        <div className="pairing-actions">
          <button type="button" className="discovery-action" disabled={busy} onClick={() => void action("answer_pairing", { promptId: status.promptId, accept: false })}>Reject</button>
          <button type="button" className="discovery-action pairing-primary" disabled={busy} onClick={() => void action("answer_pairing", { promptId: status.promptId, accept: true })}>Codes match</button>
        </div>
        <p className="muted">Confirmation expires after 30 seconds.</p>
      </> : <p className="muted">Check the iPhone screen for a Bluetooth pairing request.</p>}
      <button type="button" className="discovery-action" disabled={busy || status.phase === "canceling"} onClick={() => void action("cancel_pairing")}>Cancel pairing</button>
    </div>}
    {(actionError || error || status?.error) && <InlineNotification kind="warning" title="Bluetooth pairing" subtitle={actionError || error || status?.error || ""} lowContrast hideCloseButton />}
    {status?.message && !active && <InlineNotification kind="success" title="Pairing result" subtitle={status.message} lowContrast hideCloseButton />}
  </Tile>;
}
