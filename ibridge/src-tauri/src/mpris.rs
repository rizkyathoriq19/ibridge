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

static CONTROL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn control(connection: &Connection, action: &str) -> Result<(), String> {
    let _guard = CONTROL_LOCK.lock().await;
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeAdjustment {
    pub actual: f64,
    pub before: f64,
    pub owner: String,
}

async fn volume_sample(proxy: &Proxy<'_>) -> Result<f64, String> {
    let properties: HashMap<String, OwnedValue> = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        proxy.call("GetAll", &(PLAYER,)),
    )
    .await
    .map_err(|_| "Volume read timed out".to_string())?
    .map_err(|e| e.to_string())?;
    if !["CanPlay", "CanPause", "CanGoNext", "CanGoPrevious"]
        .iter()
        .any(|key| boolean(&properties, key))
    {
        return Err("iPhone media service unavailable".into());
    }
    properties
        .get("Volume")
        .and_then(|v| f64::try_from(v).ok())
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .ok_or_else(|| "Invalid reported volume".into())
}

// One confirmed relative step per IPC call. The GUI can replace the desired target between steps.
pub async fn set_volume_target(
    connection: &Connection,
    target: f64,
    expected_owner: Option<String>,
    step_hint: Option<f64>,
) -> Result<VolumeAdjustment, String> {
    use std::time::Duration;
    if !target.is_finite() || !(0.0..=1.0).contains(&target) {
        return Err("Volume target must be between 0 and 1".into());
    }
    let _guard = CONTROL_LOCK.lock().await;
    let bus = zbus::fdo::DBusProxy::new(connection)
        .await
        .map_err(|e| e.to_string())?;
    let name = zbus::names::BusName::try_from(SERVICE).map_err(|e| e.to_string())?;
    let owner = bus.get_name_owner(name).await.map_err(|e| e.to_string())?;
    if expected_owner
        .as_deref()
        .is_some_and(|expected| expected != owner.as_str())
    {
        return Err("Media service changed; volume adjustment stopped".into());
    }
    let properties = Proxy::new(
        connection,
        owner.as_str(),
        PATH,
        "org.freedesktop.DBus.Properties",
    )
    .await
    .map_err(|e| e.to_string())?;
    let relative = Proxy::new(
        connection,
        owner.as_str(),
        PATH,
        "org.ibridge.MediaControl1",
    )
    .await
    .map_err(|e| e.to_string())?;
    let before = volume_sample(&properties).await?;
    let tolerance = if target > 0.0 && target < 1.0 {
        step_hint
            .filter(|s| s.is_finite() && *s > 0.0 && *s <= 1.0)
            .map(|s| (s / 2.0).max(0.015))
            .unwrap_or(0.015)
    } else {
        0.015
    };
    if (target - before).abs() <= tolerance {
        return Ok(VolumeAdjustment {
            actual: before,
            before,
            owner: owner.to_string(),
        });
    }
    let up = target > before;
    let method = if up { "VolumeUp" } else { "VolumeDown" };
    tokio::time::timeout(
        Duration::from_secs(3),
        relative.call::<_, _, ()>(method, &()),
    )
    .await
    .map_err(|_| "Volume command timed out; stopped adjusting".to_string())?
    .map_err(|e| e.to_string())?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        tokio::time::sleep(Duration::from_millis(65)).await;
        let actual = volume_sample(&properties).await?;
        if (actual - before).abs() > 0.001 {
            if (up && actual < before) || (!up && actual > before) {
                return Err("Volume changed in the opposite direction; stopped adjusting".into());
            }
            return Ok(VolumeAdjustment {
                actual,
                before,
                owner: owner.to_string(),
            });
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("No volume feedback from iPhone; stopped adjusting".into());
        }
    }
}
