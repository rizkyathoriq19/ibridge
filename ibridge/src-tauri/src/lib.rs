mod device;
mod mpris;

use tauri::{Manager, State};
use zbus::Connection;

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

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_device,
            get_media,
            media_control,
        ])
        .run(tauri::generate_context!())
        .expect("error while running iBridge");
}
