use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use zbus::{Connection, fdo::ObjectManagerProxy, zvariant::OwnedValue};

type Properties = HashMap<String, OwnedValue>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSnapshot {
    pub name: String,
    pub address: String,
    pub connected: Option<bool>,
    pub paired: Option<bool>,
    pub bonded: Option<bool>,
    pub trusted: Option<bool>,
    pub services_resolved: Option<bool>,
    pub battery: Option<u8>,
}

fn configured_address() -> Result<String, String> {
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;

    let path = PathBuf::from(home).join(".config/ibridge/device.env");

    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;

    for line in content.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "IBRIDGE_DEVICE" {
                let address = value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_uppercase();

                let parts: Vec<_> = address.split(':').collect();

                let valid = parts.len() == 6
                    && parts
                        .iter()
                        .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()));

                if !valid {
                    return Err("Invalid device address".into());
                }

                return Ok(address);
            }
        }
    }

    Err("IBRIDGE_DEVICE is not configured".into())
}

fn text(properties: &Properties, key: &str) -> Option<String> {
    properties
        .get(key)
        .and_then(|value| <&str>::try_from(value).ok())
        .map(str::to_owned)
}

fn boolean(properties: &Properties, key: &str) -> Option<bool> {
    properties
        .get(key)
        .and_then(|value| bool::try_from(value).ok())
}

pub async fn snapshot() -> Result<DeviceSnapshot, String> {
    let address = configured_address()?;

    let connection = Connection::system().await.map_err(|e| e.to_string())?;

    let manager = ObjectManagerProxy::new(&connection, "org.bluez", "/")
        .await
        .map_err(|e| e.to_string())?;

    let objects = manager
        .get_managed_objects()
        .await
        .map_err(|e| e.to_string())?;

    let mut found = None;

    for (device_path, interfaces) in &objects {
        let device = interfaces
            .iter()
            .find(|(name, _)| name.as_str() == "org.bluez.Device1")
            .map(|(_, properties)| properties);

        let Some(device) = device else {
            continue;
        };

        let device_address = text(device, "Address").unwrap_or_default();

        if !device_address.eq_ignore_ascii_case(&address) {
            continue;
        }

        let battery = interfaces
            .iter()
            .find(|(name, _)| name.as_str() == "org.bluez.Battery1")
            .and_then(|(_, properties)| properties.get("Percentage"))
            .and_then(|value| u8::try_from(value).ok())
            .filter(|value| *value <= 100);

        let battery = if boolean(device, "Connected") != Some(true) {
            None
        } else if battery.is_some() {
            battery
        } else if boolean(device, "ServicesResolved") == Some(true) {
            let prefix = format!("{}/", device_path.as_str());
            let characteristic = objects.iter().find_map(|(path, ifaces)| {
                if !path.as_str().starts_with(prefix.as_str()) {
                    return None;
                }
                let (_, props) = ifaces
                    .iter()
                    .find(|(name, _)| name.as_str() == "org.bluez.GattCharacteristic1")?;
                if text(props, "UUID").as_deref() != Some("00002a19-0000-1000-8000-00805f9b34fb") {
                    return None;
                }
                let (service_path, _) = path.as_str().rsplit_once('/')?;
                let (_, service_ifaces) =
                    objects.iter().find(|(p, _)| p.as_str() == service_path)?;
                let (_, service_props) = service_ifaces
                    .iter()
                    .find(|(name, _)| name.as_str() == "org.bluez.GattService1")?;
                if text(service_props, "UUID").as_deref()
                    != Some("0000180f-0000-1000-8000-00805f9b34fb")
                {
                    return None;
                }
                Some(path.as_str())
            });
            match characteristic {
                Some(path) => read_gatt_battery(&connection, path).await,
                None => None,
            }
        } else {
            None
        };

        let name = text(device, "Alias")
            .or_else(|| text(device, "Name"))
            .unwrap_or_else(|| address.clone());

        if found.is_some() {
            return Err("Device found on multiple adapters".into());
        }

        found = Some(DeviceSnapshot {
            name,
            address: address.clone(),
            connected: boolean(device, "Connected"),
            paired: boolean(device, "Paired"),
            bonded: boolean(device, "Bonded"),
            trusted: boolean(device, "Trusted"),
            services_resolved: boolean(device, "ServicesResolved"),
            battery,
        });
    }

    found.ok_or_else(|| "Configured device not found in BlueZ".into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownDevice {
    pub id: String,
    pub name: String,
    pub address: String,
    pub icon: String,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
    pub selected: bool,
}

pub async fn list_devices() -> Result<Vec<KnownDevice>, String> {
    let selected_address = configured_address().ok();

    let connection = Connection::system().await.map_err(|e| e.to_string())?;

    let manager = ObjectManagerProxy::new(&connection, "org.bluez", "/")
        .await
        .map_err(|e| e.to_string())?;

    let objects = manager
        .get_managed_objects()
        .await
        .map_err(|e| e.to_string())?;

    let mut devices = Vec::new();

    for (path, interfaces) in objects {
        let Some((_, properties)) = interfaces
            .iter()
            .find(|(name, _)| name.as_str() == "org.bluez.Device1")
        else {
            continue;
        };

        let Some(address) = text(properties, "Address") else {
            continue;
        };

        let name = text(properties, "Alias")
            .or_else(|| text(properties, "Name"))
            .unwrap_or_else(|| address.clone());

        let selected = selected_address
            .as_ref()
            .is_some_and(|value| value.eq_ignore_ascii_case(&address));

        devices.push(KnownDevice {
            id: path.to_string(),
            name,
            address,
            icon: text(properties, "Icon").unwrap_or_default(),
            paired: boolean(properties, "Paired").unwrap_or(false),
            connected: boolean(properties, "Connected").unwrap_or(false),
            trusted: boolean(properties, "Trusted").unwrap_or(false),
            selected,
        });
    }

    devices.sort_by(|a, b| {
        b.selected
            .cmp(&a.selected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| b.connected.cmp(&a.connected))
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(devices)
}

pub(crate) static SELECTION_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn valid_address(address: &str) -> bool {
    let parts: Vec<_> = address.split(':').collect();

    parts.len() == 6
        && parts
            .iter()
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn write_config(path: &std::path::Path, content: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    let parent = path.parent().ok_or("Invalid config directory")?;

    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;

    temp.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;

    temp.write_all(content).map_err(|e| e.to_string())?;

    temp.as_file().sync_all().map_err(|e| e.to_string())?;

    temp.persist(path).map_err(|e| e.to_string())?;

    Ok(())
}

fn restart_daemon() -> Result<(), String> {
    let output = std::process::Command::new("/usr/bin/systemctl")
        .args(["--user", "restart", "ibridge.service"])
        .output()
        .map_err(|e| e.to_string())?;

    if !output.status.success() {
        return Err(format!(
            "Daemon restart failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(())
}

pub async fn select_device(id: &str) -> Result<(), String> {
    let _guard = SELECTION_LOCK.lock().await;

    let devices = list_devices().await?;

    let target = devices
        .iter()
        .find(|device| device.id == id)
        .ok_or("Bluetooth device not found")?;

    if !valid_address(&target.address) {
        return Err("Invalid Bluetooth address".into());
    }

    if !target.paired || !target.trusted {
        return Err("Device must be paired and trusted".into());
    }

    if !target.icon.contains("phone") {
        return Err("Selected device is not identified as a phone".into());
    }

    if devices
        .iter()
        .filter(|device| device.address.eq_ignore_ascii_case(&target.address))
        .count()
        != 1
    {
        return Err("Device exists on multiple adapters".into());
    }

    let current = devices
        .iter()
        .find(|device| device.selected)
        .ok_or("Current device is unavailable")?;

    let current_adapter = current.id.rsplit_once('/').map(|v| v.0);

    let target_adapter = target.id.rsplit_once('/').map(|v| v.0);

    if current_adapter != target_adapter {
        return Err("Switching Bluetooth adapters is not supported".into());
    }

    let connection = Connection::system().await.map_err(|e| e.to_string())?;

    let proxy = zbus::Proxy::new(
        &connection,
        "org.bluez",
        target.id.as_str(),
        "org.bluez.Device1",
    )
    .await
    .map_err(|e| e.to_string())?;

    let blocked: bool = proxy
        .get_property("Blocked")
        .await
        .map_err(|e| e.to_string())?;

    let bonded: bool = proxy
        .get_property("Bonded")
        .await
        .map_err(|e| e.to_string())?;

    if blocked || !bonded {
        return Err("Device must be bonded and not blocked".into());
    }

    if target.selected {
        return Ok(());
    }

    let address = target.address.to_uppercase();

    tauri::async_runtime::spawn_blocking(move || {
        let home = std::env::var("HOME").map_err(|e| e.to_string())?;

        let path = PathBuf::from(home).join(".config/ibridge/device.env");

        let previous = std::fs::read(&path).map_err(|e| e.to_string())?;

        let text = std::str::from_utf8(&previous).map_err(|e| e.to_string())?;

        let assignments: Vec<_> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with(';'))
            .collect();

        if assignments.len() != 1 || !assignments[0].starts_with("IBRIDGE_DEVICE=") {
            return Err("Unsupported device.env format".into());
        }

        let updated = format!("IBRIDGE_DEVICE={address}\n");

        write_config(&path, updated.as_bytes())?;

        if let Err(error) = restart_daemon() {
            let rollback = write_config(&path, &previous).and_then(|_| restart_daemon());

            return match rollback {
                Ok(()) => Err(format!("{error}. Previous configuration restored.")),

                Err(rollback_error) => Err(format!("{error}. Rollback failed: {rollback_error}")),
            };
        }

        println!("[Device] Target configuration updated");

        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

// Read only an already-discovered Battery Level characteristic.
async fn read_gatt_battery(connection: &Connection, path: &str) -> Option<u8> {
    let read = async {
        let proxy = zbus::Proxy::new(
            connection,
            "org.bluez",
            path,
            "org.bluez.GattCharacteristic1",
        )
        .await?;
        let options: HashMap<String, OwnedValue> = HashMap::new();
        let value: Vec<u8> = proxy.call("ReadValue", &(options,)).await?;
        Ok::<Vec<u8>, zbus::Error>(value)
    };
    match tokio::time::timeout(std::time::Duration::from_secs(3), read).await {
        Ok(Ok(value)) => match value.as_slice() {
            [percentage] if *percentage <= 100 => Some(*percentage),
            _ => None,
        },
        Ok(Err(error)) => {
            eprintln!("[Battery] GATT read failed: {error}");
            None
        }
        Err(_) => {
            eprintln!("[Battery] GATT read timed out");
            None
        }
    }
}
