
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

import {
  Tile,
  Tag,
  Button,
  InlineNotification,
  InlineLoading,
} from "@carbon/react";

import {
  Mobile,
  Headphones,
  Keyboard,
  Bluetooth,
  Renew,
} from "@carbon/icons-react";

import { useLiveSnapshot } from "../hooks/useLiveSnapshot";

type KnownDevice = {
  id: string;
  name: string;
  address: string;
  icon: string;
  paired: boolean;
  connected: boolean;
  trusted: boolean;
  selected: boolean;
};

function DeviceIcon({ icon }: { icon: string }) {
  if (icon.includes("phone")) {
    return <Mobile size={32} />;
  }

  if (
    icon.includes("audio") ||
    icon.includes("headset") ||
    icon.includes("headphone")
  ) {
    return <Headphones size={32} />;
  }

  if (icon.includes("keyboard")) {
    return <Keyboard size={32} />;
  }

  return <Bluetooth size={32} />;
}

export default function DeviceList() {
  const {
    snapshot: devices,
    error,
    refresh,
  } = useLiveSnapshot<KnownDevice[]>(
    "list_devices",
    "device-changed",
    30000,
  );

  const [candidate, setCandidate] =
    useState<KnownDevice | null>(null);

  const [busy, setBusy] = useState(false);

  const [actionError, setActionError] =
    useState("");

  const [success, setSuccess] =
    useState("");

  async function selectDevice() {
    if (!candidate || busy) return;

    setBusy(true);
    setActionError("");
    setSuccess("");

    try {
      await invoke("select_device", {
        id: candidate.id,
      });

      setSuccess(
        `${candidate.name} selected. Waiting for media service.`
      );

      setCandidate(null);
    } catch (err) {
      setActionError(String(err));
    } finally {
      setBusy(false);
      refresh();
    }
  }

  return (
    <section className="device-list">
      <div className="device-list-header">
        <div>
          <h3>Known devices</h3>

          <p className="muted">
            Devices recognized by BlueZ
          </p>
        </div>

        <Button
          kind="tertiary"
          size="sm"
          renderIcon={Renew}
          disabled={busy}
          onClick={refresh}
        >
          Refresh
        </Button>
      </div>

      {error && (
        <InlineNotification
          kind="error"
          title="Unable to load devices"
          subtitle={error}
          hideCloseButton
          lowContrast
        />
      )}

      {actionError && (
        <InlineNotification
          kind="error"
          title="Device selection failed"
          subtitle={actionError}
          onCloseButtonClick={() =>
            setActionError("")
          }
        />
      )}

      {success && (
        <InlineNotification
          kind="success"
          title="Target updated"
          subtitle={success}
          onCloseButtonClick={() =>
            setSuccess("")
          }
        />
      )}

      {!devices && !error && (
        <InlineLoading description="Loading devices..." />
      )}

      {devices?.length === 0 && (
        <Tile>
          <p>No known Bluetooth devices.</p>
        </Tile>
      )}

      {devices?.map((device) => {
        const canSelect =
          device.paired &&
          device.trusted &&
          device.icon.includes("phone") &&
          !device.selected;

        return (
          <Tile
            key={device.id}
            className={`device-list-item ${
              device.selected ? "selected" : ""
            }`}
          >
            <div className="device-list-icon">
              <DeviceIcon icon={device.icon} />
            </div>

            <div className="device-list-info">
              <h4>{device.name}</h4>

              <p className="muted">
                {device.address}
              </p>

              <div className="device-list-tags">
                <Tag
                  type={
                    device.connected
                      ? "green"
                      : "gray"
                  }
                >
                  {device.connected
                    ? "Connected"
                    : "Disconnected"}
                </Tag>

                {device.paired && (
                  <Tag type="cool-gray">
                    Paired
                  </Tag>
                )}

                {device.trusted && (
                  <Tag type="cool-gray">
                    Trusted
                  </Tag>
                )}

                {device.selected && (
                  <Tag type="blue">
                    Current target
                  </Tag>
                )}
              </div>
            </div>

            {canSelect && (
              <Button
                kind="tertiary"
                size="sm"
                disabled={busy}
                onClick={() => {
                  setCandidate(device);
                  setActionError("");
                  setSuccess("");
                }}
              >
                Select device
              </Button>
            )}
          </Tile>
        );
      })}

      {candidate && (
        <Tile className="device-selection-confirm">
          <h3>Switch device?</h3>

          <p>
            Use <strong>{candidate.name}</strong>{" "}
            as the iBridge target?
          </p>

          <p className="muted">
            The background daemon will restart.
            Your current media session may be
            interrupted temporarily.
          </p>

          <div className="selection-actions">
            <Button
              kind="secondary"
              disabled={busy}
              onClick={() => setCandidate(null)}
            >
              Cancel
            </Button>

            <Button
              disabled={busy}
              onClick={() => void selectDevice()}
            >
              {busy
                ? "Switching..."
                : "Switch device"}
            </Button>
          </div>

          {busy && (
            <InlineLoading
              description="Updating device configuration..."
            />
          )}
        </Tile>
      )}
    </section>
  );
}

