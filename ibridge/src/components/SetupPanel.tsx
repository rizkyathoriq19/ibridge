import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Tile, InlineNotification } from "@carbon/react";
import { useLiveSnapshot } from "../hooks/useLiveSnapshot";

type Device = { id: string; name: string; address: string; icon: string; paired: boolean; trusted: boolean };
export default function SetupPanel({ onSaved }: { onSaved: () => void }) {
  const { snapshot: devices, error } = useLiveSnapshot<Device[]>("list_devices", "device-changed", 5000);
  const [chosen, setChosen] = useState("");
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState("");
  const options = (devices ?? []).filter(d => d.paired && d.trusted && d.icon.includes("phone"));
  const selected = options.find(d => d.id === chosen);
  async function save() {
    if (!selected || busy) return;
    setBusy(true); setActionError("");
    try { await invoke("configure_first_device", { id: selected.id }); onSaved(); }
    catch (e) { setActionError(String(e)); }
    finally { setBusy(false); }
  }
  return <Tile className="first-run-card">
    <div><h3>Welcome to iBridge</h3><p className="muted">Set up your iPhone without editing configuration files.</p></div>
    <ol className="setup-steps">
      <li>Scan for your iPhone below.</li>
      <li>Pair and mark the phone trusted. Stop scanning before pairing.</li>
      <li>Choose the paired phone here and save your target.</li>
      <li>Start the background service in Settings. Autostart is optional.</li>
    </ol>
    <label htmlFor="first-device">Choose your paired iPhone</label>
    <select id="first-device" className="pairing-select" value={selected ? chosen : ""} disabled={busy} onChange={e => setChosen(e.target.value)}>
      <option value="">Select a phone</option>
      {options.map(d => <option key={d.id} value={d.id}>{d.name} ({d.address})</option>)}
    </select>
    {!options.length && <p className="muted">No paired and trusted phone found yet. Use the discovery and pairing panels below.</p>}
    <p className="muted">Only your selected device is saved. Existing pairing records are not modified.</p>
    {(actionError || error) && <InlineNotification kind="warning" title="Setup" subtitle={actionError || error} lowContrast hideCloseButton />}
    <button type="button" className="discovery-action pairing-primary" disabled={!selected || busy} onClick={() => void save()}>{busy ? "Saving…" : "Save target and open Settings"}</button>
  </Tile>;
}
