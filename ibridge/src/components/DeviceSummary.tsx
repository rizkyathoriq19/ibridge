import { Mobile, BatteryFull } from "@carbon/icons-react";
import { useLiveSnapshot } from "../hooks/useLiveSnapshot";

type Device = { name: string; connected: boolean | null; battery: number | null };
export default function DeviceSummary({ mediaReady, onDetails }: { mediaReady: boolean; onDetails: () => void }) {
  const { snapshot: device, error } = useLiveSnapshot<Device>("get_device", "device-changed", 30000);
  return <section className="device-summary" aria-label="iPhone status">
    <span className="summary-icon"><Mobile size={24} /></span>
    <div className="summary-name"><strong>{device?.name || "iPhone"}</strong><span className="muted">{error ? "Device information unavailable" : device?.connected === true ? "Bluetooth connected" : device?.connected === false ? "Disconnected" : "Checking connection"}</span></div>
    <span className="summary-media"><span className={`status-dot ${mediaReady ? "online" : ""}`} />{mediaReady ? "Media ready" : "Waiting for media"}</span>
    <span className="summary-battery"><BatteryFull size={20} />{device?.battery != null ? `${device.battery}%` : "—"}</span>
    <button type="button" className="lyrics-follow" onClick={onDetails}>Device details</button>
  </section>;
}
