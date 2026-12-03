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

    for interfaces in objects.values() {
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
