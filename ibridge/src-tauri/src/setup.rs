use serde::Serialize;
use std::{io::Write, os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};
use tauri::{AppHandle, Emitter};
use zbus::{Connection, fdo::ObjectManagerProxy};

fn config_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is unavailable")?;
    let home = PathBuf::from(home);
    if !home.is_absolute() {
        return Err("HOME must be absolute".into());
    }
    Ok(home.join(".config/ibridge/device.env"))
}
fn exists(path: &std::path::Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    configured: bool,
}
#[tauri::command]
pub async fn get_setup_status() -> Result<SetupStatus, String> {
    Ok(SetupStatus {
        configured: exists(&config_path()?)?,
    })
}
fn valid_address(s: &str) -> bool {
    let pieces: Vec<_> = s.split(':').collect();
    pieces.len() == 6
        && pieces
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()))
}
async fn validate(id: &str) -> Result<String, String> {
    let connection = Connection::system().await.map_err(|e| e.to_string())?;
    let manager = ObjectManagerProxy::new(&connection, "org.bluez", "/")
        .await
        .map_err(|e| e.to_string())?;
    let objects = manager
        .get_managed_objects()
        .await
        .map_err(|e| e.to_string())?;
    let mut adapters = Vec::new();
    let mut target = None;
    let mut addresses = Vec::new();
    for (path, interfaces) in &objects {
        for (interface, props) in interfaces {
            let flag = |key: &str| props.get(key).and_then(|v| bool::try_from(v).ok());
            let text = |key: &str| {
                props
                    .get(key)
                    .and_then(|v| <&str>::try_from(v).ok())
                    .map(str::to_owned)
            };
            if interface.as_str() == "org.bluez.Adapter1" {
                adapters.push((path.to_string(), flag("Powered") == Some(true)));
            }
            if interface.as_str() != "org.bluez.Device1" {
                continue;
            }
            if let Some(address) = text("Address") {
                addresses.push(address.to_uppercase());
                if path.as_str() == id {
                    if flag("Paired") != Some(true)
                        || flag("Bonded") != Some(true)
                        || flag("Trusted") != Some(true)
                        || flag("Blocked") != Some(false)
                    {
                        return Err("Choose a paired, bonded, trusted and unblocked device".into());
                    }
                    if !text("Icon").is_some_and(|v| v.contains("phone"))
                        || !valid_address(&address)
                    {
                        return Err("Choose a valid phone device".into());
                    }
                    target = Some(address.to_uppercase());
                }
            }
        }
    }
    // First-run deliberately supports one adapter, matching the current daemon policy.
    if adapters.len() != 1 || !adapters[0].1 {
        return Err(
            "Setup requires exactly one powered Bluetooth adapter (and no additional adapters)"
                .into(),
        );
    }
    if id.rsplit_once('/').map(|v| v.0) != Some(adapters[0].0.as_str()) {
        return Err("Device is not on the supported adapter".into());
    }
    let address = target.ok_or("Selected device no longer exists")?;
    if addresses.iter().filter(|v| *v == &address).count() != 1 {
        return Err("Ambiguous device address".into());
    }
    Ok(address)
}
fn save_new(path: &std::path::Path, address: &str) -> Result<(), String> {
    if !valid_address(address) {
        return Err("Invalid Bluetooth address".into());
    }
    let parent = path.parent().ok_or("Invalid configuration directory")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temp.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    writeln!(temp, "IBRIDGE_DEVICE={address}").map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    temp.persist_noclobber(path)
        .map_err(|e| format!("Configuration not written: {e}"))?;
    Ok(())
}
#[tauri::command]
pub async fn configure_first_device(app: AppHandle, id: String) -> Result<(), String> {
    let _guard = crate::device::SELECTION_LOCK
        .try_lock()
        .map_err(|_| "Stop scanning or finish the active device operation first")?;
    let path = config_path()?;
    if exists(&path)? {
        return Err("Configuration already exists; use Device Selection instead".into());
    }
    let address = tokio::time::timeout(Duration::from_secs(8), validate(&id))
        .await
        .map_err(|_| "Bluetooth validation timed out")??;
    // Only save configuration. Starting/enabling the daemon remains an explicit user action.
    tauri::async_runtime::spawn_blocking(move || save_new(&path, &address))
        .await
        .map_err(|e| e.to_string())??;
    let _ = app.emit("setup-changed", ());
    let _ = app.emit("device-changed", ());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn save_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device.env");
        save_new(&path, "AA:BB:CC:DD:EE:FF").unwrap();
        assert!(save_new(&path, "11:22:33:44:55:66").is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "IBRIDGE_DEVICE=AA:BB:CC:DD:EE:FF\n"
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    #[test]
    fn invalid_address_rejected() {
        assert!(!valid_address("AA:BB:CC:DD:EE:GG"));
        assert!(!valid_address("AA:BB:CC:DD:EE:FF\n"));
    }
}
