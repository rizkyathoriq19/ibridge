fn main() {
    const COMMANDS: &[&str] = &[
        "get_mirroring_status",
        "start_mirroring",
        "stop_mirroring",
        "get_setup_status",
        "configure_first_device",
        "get_pairing_status",
        "start_pairing",
        "answer_pairing",
        "cancel_pairing",
        "get_discovery_status",
        "start_discovery",
        "stop_discovery",
        "get_daemon_status",
        "daemon_action",
        "set_mini_window",
        "set_mini_pin",
        "list_devices",
        "select_device",
        "get_device",
        "get_media",
        "media_control",
        "set_volume_target",
        "get_track_lyrics",
        "get_album_artwork",
    ];

    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to build iBridge");
}
