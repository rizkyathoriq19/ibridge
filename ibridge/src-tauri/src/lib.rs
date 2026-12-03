mod device;
mod events;
mod mpris;

use tauri::{AppHandle, Emitter, Manager, State};
use zbus::Connection;

#[tauri::command]
async fn list_devices() -> Result<Vec<device::KnownDevice>, String> {
    device::list_devices().await
}

#[tauri::command]
async fn select_device(app: AppHandle, id: String) -> Result<(), String> {
    let result = device::select_device(&id).await;

    let _ = app.emit("device-changed", ());
    let _ = app.emit("media-changed", ());

    result
}

#[tauri::command]
async fn get_device() -> Result<device::DeviceSnapshot, String> {
    device::snapshot().await
}

#[tauri::command]
async fn get_media(connection: State<'_, Connection>) -> Result<mpris::MediaSnapshot, String> {
    mpris::snapshot(connection.inner()).await
}

#[tauri::command]
async fn media_control(connection: State<'_, Connection>, action: String) -> Result<(), String> {
    mpris::control(connection.inner(), &action).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let connection = tauri::async_runtime::block_on(Connection::session())?;

            app.manage(connection);

            events::start(app.handle().clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_devices,
            select_device,
            get_device,
            get_media,
            media_control,
        ])
        .run(tauri::generate_context!())
        .expect("error while running iBridge");
}
