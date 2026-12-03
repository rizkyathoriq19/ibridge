use serde::Serialize;
use std::collections::HashMap;
use zbus::{Connection, Proxy, zvariant::OwnedValue};

const SERVICE: &str = "org.mpris.MediaPlayer2.ibridge";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSnapshot {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playback_status: String,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub rate: f64,
}

fn text(values: &HashMap<String, OwnedValue>, key: &str) -> String {
    values
        .get(key)
        .and_then(|value| <&str>::try_from(value).ok())
        .unwrap_or_default()
        .to_owned()
}

fn integer(values: &HashMap<String, OwnedValue>, key: &str) -> i64 {
    values
        .get(key)
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or_default()
}

fn boolean(values: &HashMap<String, OwnedValue>, key: &str) -> bool {
    values
        .get(key)
        .and_then(|value| bool::try_from(value).ok())
        .unwrap_or(false)
}

pub async fn snapshot(connection: &Connection) -> Result<MediaSnapshot, String> {
    let proxy = Proxy::new(connection, SERVICE, PATH, "org.freedesktop.DBus.Properties")
        .await
        .map_err(|e| e.to_string())?;

    let mut properties: HashMap<String, OwnedValue> = proxy
        .call("GetAll", &(PLAYER,))
        .await
        .map_err(|e| e.to_string())?;

    let mut metadata = properties
        .remove("Metadata")
        .and_then(|value| HashMap::<String, OwnedValue>::try_from(value).ok())
        .unwrap_or_default();

    let artist = metadata
        .remove("xesam:artist")
        .and_then(|value| Vec::<String>::try_from(value).ok())
        .unwrap_or_default()
        .join(", ");

    let volume = properties
        .get("Volume")
        .and_then(|value| f64::try_from(value).ok())
        .unwrap_or_default();

    Ok(MediaSnapshot {
        title: text(&metadata, "xesam:title"),
        artist,
        album: text(&metadata, "xesam:album"),
        playback_status: text(&properties, "PlaybackStatus"),
        position: integer(&properties, "Position") as f64 / 1_000_000.0,
        duration: integer(&metadata, "mpris:length") as f64 / 1_000_000.0,
        volume,
        can_play: boolean(&properties, "CanPlay"),
        can_pause: boolean(&properties, "CanPause"),
        can_go_next: boolean(&properties, "CanGoNext"),
        can_go_previous: boolean(&properties, "CanGoPrevious"),
        rate: properties
            .get("Rate")
            .and_then(|value| f64::try_from(value).ok())
            .unwrap_or(1.0),
    })
}

pub async fn control(connection: &Connection, action: &str) -> Result<(), String> {
    let interface = match action {
        "volume-up" | "volume-down" => "org.ibridge.MediaControl1",
        _ => PLAYER,
    };
    let method = match action {
        "volume-up" => "VolumeUp",
        "volume-down" => "VolumeDown",
        "play" => "Play",
        "pause" => "Pause",
        "play-pause" => "PlayPause",
        "next" => "Next",
        "previous" => "Previous",
        _ => return Err("Unsupported media command".into()),
    };

    let proxy = Proxy::new(connection, SERVICE, PATH, interface)
        .await
        .map_err(|e| e.to_string())?;

    proxy
        .call::<_, _, ()>(method, &())
        .await
        .map_err(|e| e.to_string())
}
