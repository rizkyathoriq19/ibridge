mod content;
mod daemon;
mod desktop;
mod device;
mod discovery;
mod events;
mod mirroring;
mod mpris;
mod pairing;
mod setup;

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

#[tauri::command]
async fn get_track_lyrics(
    title: String,
    artist: String,
    album: String,
    duration: f64,
    network_mode: content::NetworkMode,
) -> Result<Option<content::Lyrics>, String> {
    let result = content::lyrics(title, artist, album, duration, network_mode).await;
    match &result {
        Ok(Some(_)) => eprintln!("[Content][Lyrics] Found"),
        Ok(None) => eprintln!("[Content][Lyrics] Not found"),
        Err(error) => eprintln!("[Content][Lyrics] Error: {error}"),
    }
    result
}

#[tauri::command]
async fn get_album_artwork(
    artist: String,
    album: String,
    title: String,
    network_mode: content::NetworkMode,
) -> Result<Option<String>, String> {
    let result = content::artwork(artist, album, title, network_mode).await;
    match &result {
        Ok(Some(_)) => eprintln!("[Content][Artwork] Found"),
        Ok(None) => eprintln!("[Content][Artwork] Not found"),
        Err(error) => eprintln!("[Content][Artwork] Error: {error}"),
    }
    result
}

#[tauri::command]
async fn set_volume_target(
    connection: State<'_, Connection>,
    target: f64,
    expected_owner: Option<String>,
    step_hint: Option<f64>,
) -> Result<mpris::VolumeAdjustment, String> {
    mpris::set_volume_target(connection.inner(), target, expected_owner, step_hint).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let connection = tauri::async_runtime::block_on(Connection::session())?;

            app.manage(connection);

            events::start(app.handle().clone());
            app.manage(desktop::MiniState::default());
            if let Err(error) = desktop::setup_tray(app) {
                eprintln!("[Tray] {error}");
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            mirroring::get_mirroring_status,
            mirroring::start_mirroring,
            mirroring::stop_mirroring,
            setup::get_setup_status,
            setup::configure_first_device,
            pairing::get_pairing_status,
            pairing::start_pairing,
            pairing::answer_pairing,
            pairing::cancel_pairing,
            discovery::get_discovery_status,
            discovery::start_discovery,
            discovery::stop_discovery,
            daemon::get_daemon_status,
            daemon::daemon_action,
            desktop::set_mini_window,
            desktop::set_mini_pin,
            list_devices,
            select_device,
            get_device,
            get_media,
            media_control,
            set_volume_target,
            get_track_lyrics,
            get_album_artwork,
        ])
        .build(tauri::generate_context!())
        .expect("error while building iBridge")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                mirroring::shutdown();
            }
        });
}
