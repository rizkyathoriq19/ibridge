use serde::Serialize;
use std::{collections::HashMap, time::Duration};
use tauri::{AppHandle, Emitter};
use tokio::{
    sync::{Mutex, oneshot},
    time::timeout,
};
use zbus::{Connection, Proxy, fdo::ObjectManagerProxy, zvariant::Value};

const SCAN_SECONDS: u64 = 15;
const CALL_LIMIT: Duration = Duration::from_secs(8);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryStatus {
    phase: &'static str,
    error: Option<String>,
}
struct ScanState {
    status: DiscoveryStatus,
    stop: Option<oneshot::Sender<()>>,
}
static SCAN: Mutex<ScanState> = Mutex::const_new(ScanState {
    status: DiscoveryStatus {
        phase: "idle",
        error: None,
    },
    stop: None,
});

fn changed(app: &AppHandle) {
    let _ = app.emit("discovery-changed", ());
}

#[tauri::command]
pub async fn get_discovery_status() -> DiscoveryStatus {
    SCAN.lock().await.status.clone()
}

#[tauri::command]
pub async fn start_discovery(app: AppHandle) -> Result<(), String> {
    let operation = crate::device::SELECTION_LOCK
        .try_lock()
        .map_err(|_| "Another device operation is active")?;
    let mut state = SCAN.lock().await;
    if state.status.phase != "idle" {
        return Err("A scan is already in progress".into());
    }
    let (tx, rx) = oneshot::channel();
    state.stop = Some(tx);
    state.status = DiscoveryStatus {
        phase: "starting",
        error: None,
    };
    drop(state);
    changed(&app);
    tauri::async_runtime::spawn(async move {
        let _operation = operation;
        let result = run_scan(&app, rx).await;
        let mut state = SCAN.lock().await;
        state.stop = None;
        state.status = DiscoveryStatus {
            phase: "idle",
            error: result.err(),
        };
        drop(state);
        changed(&app);
        let _ = app.emit("device-changed", ());
    });
    Ok(())
}

#[tauri::command]
pub async fn stop_discovery(app: AppHandle) -> Result<(), String> {
    let mut state = SCAN.lock().await;
    if let Some(tx) = state.stop.take() {
        state.status.phase = "stopping";
        let _ = tx.send(());
    }
    drop(state);
    changed(&app);
    Ok(())
}

async fn adapter_path(connection: &Connection) -> Result<String, String> {
    let manager = ObjectManagerProxy::new(connection, "org.bluez", "/")
        .await
        .map_err(|e| e.to_string())?;
    let objects = manager
        .get_managed_objects()
        .await
        .map_err(|e| e.to_string())?;
    let mut powered = Vec::new();
    for (path, interfaces) in objects {
        for (name, properties) in interfaces {
            if name.as_str() == "org.bluez.Adapter1"
                && properties
                    .get("Powered")
                    .and_then(|v| bool::try_from(v).ok())
                    .unwrap_or(false)
            {
                powered.push(path.to_string());
            }
        }
    }
    match powered.len() {
        0 => Err("No powered Bluetooth adapter. Enable Bluetooth in system settings.".into()),
        1 => Ok(powered.remove(0)),
        _ => Err("Multiple powered adapters; adapter selection is not supported yet.".into()),
    }
}

async fn run_scan(app: &AppHandle, stop: oneshot::Receiver<()>) -> Result<(), String> {
    // Dedicated D-Bus connection owns only this discovery session.
    let connection = timeout(CALL_LIMIT, Connection::system())
        .await
        .map_err(|_| "System bus connection timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    let result = scan_on_bus(app, &connection, stop).await;
    // Even if Start/Stop times out, release this client's session by closing its bus.
    let closed = timeout(CALL_LIMIT, connection.close()).await;
    match (result, closed) {
        (Err(e), _) => Err(e),
        (Ok(()), Ok(Ok(()))) => Ok(()),
        (Ok(()), _) => Err("Could not confirm discovery connection closed".into()),
    }
}

async fn scan_on_bus(
    app: &AppHandle,
    connection: &Connection,
    mut stop: oneshot::Receiver<()>,
) -> Result<(), String> {
    let path = timeout(CALL_LIMIT, adapter_path(connection))
        .await
        .map_err(|_| "Adapter lookup timed out".to_owned())??;
    let proxy = timeout(
        CALL_LIMIT,
        Proxy::new(connection, "org.bluez", path.as_str(), "org.bluez.Adapter1"),
    )
    .await
    .map_err(|_| "Adapter proxy timed out".to_owned())?
    .map_err(|e| e.to_string())?;
    let filter: HashMap<&str, Value<'_>> = HashMap::from([
        ("Transport", Value::from("le")),
        ("DuplicateData", Value::from(false)),
    ]);
    timeout(
        CALL_LIMIT,
        proxy.call::<_, _, ()>("SetDiscoveryFilter", &(filter,)),
    )
    .await
    .map_err(|_| "Discovery filter timed out".to_owned())?
    .map_err(|e| e.to_string())?;
    // If cancelled while preparing, don't start discovery.
    if stop.try_recv().is_ok() {
        return Ok(());
    }
    timeout(CALL_LIMIT, proxy.call::<_, _, ()>("StartDiscovery", &()))
        .await
        .map_err(|_| "StartDiscovery timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    {
        let mut state = SCAN.lock().await;
        if state.status.phase != "stopping" {
            state.status.phase = "scanning";
        }
    }
    changed(app);
    let _ = app.emit("device-changed", ());
    let _ = timeout(Duration::from_secs(SCAN_SECONDS), stop).await;
    {
        SCAN.lock().await.status.phase = "stopping";
    }
    changed(app);
    timeout(CALL_LIMIT, proxy.call::<_, _, ()>("StopDiscovery", &()))
        .await
        .map_err(|_| "StopDiscovery timed out".to_owned())?
        .map_err(|e| e.to_string())?;
    Ok(())
}
