use serde::{Deserialize, Serialize};
use std::process::{Command, Output};
use tauri::{AppHandle, Emitter};

const UNIT: &str = "ibridge.service";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonStatus {
    load_state: String,
    active_state: String,
    sub_state: String,
    unit_file_state: String,
    result: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DaemonAction {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

fn systemctl(args: &[&str]) -> Result<Output, String> {
    Command::new("/usr/bin/systemctl")
        .args(["--user", "--no-pager", "--no-ask-password"])
        .args(args)
        .arg(UNIT)
        .output()
        .map_err(|e| format!("Cannot run systemctl: {e}"))
}

fn error(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.trim().is_empty() {
        format!("systemctl returned {}", output.status)
    } else {
        stderr.trim().to_owned()
    }
}

fn status() -> Result<DaemonStatus, String> {
    let output = systemctl(&[
        "show",
        "--property=LoadState,ActiveState,SubState,UnitFileState,Result",
    ])?;
    let text = String::from_utf8_lossy(&output.stdout);
    let get = |key: &str| {
        text.lines()
            .find_map(|line| {
                let (k, v) = line.split_once('=')?;
                (k == key).then(|| v.to_owned())
            })
            .unwrap_or_default()
    };
    let load_state = get("LoadState");
    if load_state.is_empty() || (!output.status.success() && load_state != "not-found") {
        return Err(error(&output));
    }
    Ok(DaemonStatus {
        load_state,
        active_state: get("ActiveState"),
        sub_state: get("SubState"),
        unit_file_state: get("UnitFileState"),
        result: get("Result"),
    })
}

#[tauri::command]
pub async fn get_daemon_status() -> Result<DaemonStatus, String> {
    tauri::async_runtime::spawn_blocking(status)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn daemon_action(app: AppHandle, action: DaemonAction) -> Result<(), String> {
    // Serialize with the existing target-selection transaction.
    let _guard = crate::device::SELECTION_LOCK.lock().await;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let current = status()?;
        if current.load_state != "loaded" {
            return Err(format!("Service is not ready: {}", current.load_state));
        }
        let verb = match action {
            DaemonAction::Start => "start",
            DaemonAction::Stop => "stop",
            DaemonAction::Restart => "restart",
            DaemonAction::Enable => "enable",
            DaemonAction::Disable => "disable",
        };
        let output = systemctl(&[verb])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(error(&output))
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    let _ = app.emit("daemon-changed", ());
    let _ = app.emit("media-changed", ());
    let _ = app.emit("device-changed", ());
    result
}
