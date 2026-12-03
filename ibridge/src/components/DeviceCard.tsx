
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

import {
  Tile,
  Tag,
  InlineNotification,
} from "@carbon/react";

import {
  Mobile,
  BatteryFull,
} from "@carbon/icons-react";

type DeviceSnapshot = {
  name: string;
  address: string;
  connected: boolean | null;
  paired: boolean | null;
  bonded: boolean | null;
  trusted: boolean | null;
  servicesResolved: boolean | null;
  battery: number | null;
};

type Props = {
  mediaReady: boolean;
  available: boolean;
};

function status(
  value: boolean | null | undefined,
  yes = "Yes",
  no = "No"
) {
  if (value == null) return "Unknown";
  return value ? yes : no;
}

export default function DeviceCard({
  mediaReady,
  available,
}: Props) {
  const [device, setDevice] =
    useState<DeviceSnapshot | null>(null);

  const [error, setError] = useState("");

  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;

    async function refresh() {
      try {
        const snapshot =
          await invoke<DeviceSnapshot>("get_device");

        if (!disposed) {
          setDevice(snapshot);
          setError("");
        }
      } catch (err) {
        if (!disposed) {
          setDevice(null);
          setError(String(err));
        }
      } finally {
        if (!disposed) {
          timer = setTimeout(refresh, 5000);
        }
      }
    }

    void refresh();

    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, []);

  return (
    <Tile className="device-card">
      <div className="section-label">
        DEVICE INFORMATION
      </div>

      <div className="device-heading">
        <div className="device-icon">
          <Mobile size={48} />
        </div>

        <div className="device-name">
          <h3>{device?.name || "Apple iPhone"}</h3>
          <p className="muted">
            {device?.address || "Bluetooth device"}
          </p>

          <Tag type={device?.connected ? "green" : "gray"}>
            {status(
              device?.connected,
              "Connected",
              "Disconnected"
            )}
          </Tag>
        </div>
      </div>

      {error && (
        <InlineNotification
          kind="warning"
          title="Device information unavailable"
          subtitle={error}
          lowContrast
          hideCloseButton
        />
      )}

      <div className="battery-section">
        <div className="battery-heading">
          <BatteryFull size={20} />
          <span>Battery</span>

          <strong>
            {device?.battery != null
              ? `${device.battery}%`
              : "Unavailable"}
          </strong>
        </div>

        {device?.battery != null && (
          <div
            className="battery-track"
            role="progressbar"
            aria-label="Device battery"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={device.battery}
          >
            <div
              className="battery-value"
              style={{
                width: `${device.battery}%`,
                background:
                  device.battery <= 20
                    ? "#fa4d56"
                    : "#42be65",
              }}
            />
          </div>
        )}
      </div>

      <div className="details">
        <div>
          <span>Pairing</span>
          <span>
            {status(device?.paired, "Paired", "Not paired")}
          </span>
        </div>

        <div>
          <span>Bonding</span>
          <span>{status(device?.bonded)}</span>
        </div>

        <div>
          <span>Trusted</span>
          <span>{status(device?.trusted)}</span>
        </div>

        <div>
          <span>GATT services</span>
          <span>
            {status(
              device?.servicesResolved,
              "Resolved",
              "Unresolved"
            )}
          </span>
        </div>

        <div>
          <span>Media service</span>
          <span>
            {mediaReady ? "Available" : "Unavailable"}
          </span>
        </div>

        <div>
          <span>MPRIS</span>
          <span>
            {available ? "Available" : "Unavailable"}
          </span>
        </div>

        <div>
          <span>Connection policy</span>
          <span>BLE-first</span>
        </div>
      </div>
    </Tile>
  );
}

