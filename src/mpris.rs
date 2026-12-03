use crate::{
    AMS_SERVICE, REMOTE_COMMAND, ams,
    media::{MediaState, PlaybackState},
};

use anyhow::{Result, bail};
use bluer::{Adapter, Address};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    time::Instant,
};
use zbus::{
    Connection, fdo, interface,
    zvariant::{ObjectPath, OwnedValue, Value},
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const BUS_NAME: &str = "org.mpris.MediaPlayer2.ibridge";

struct Root;

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {}
    fn quit(&self) {}

    #[zbus(property)]
    fn identity(&self) -> &str {
        "iBridge"
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

struct Player {
    adapter: Adapter,
    address: Address,
    state: MediaState,
    online: bool,
    sampled_at: Instant,
    command_lock: tokio::sync::Mutex<()>,
}

impl Player {
    async fn send(&self, id: u8) -> fdo::Result<()> {
        let _guard = self.command_lock.lock().await;

        if !self.online {
            return Err(fdo::Error::Failed("iPhone AMS is not connected".into()));
        }

        self.send_ams(id)
            .await
            .map_err(|e| fdo::Error::Failed(format!("{e:#}")))
    }

    async fn send_ams(&self, id: u8) -> Result<()> {
        let device = self.adapter.device(self.address)?;

        for service in device.services().await? {
            if service.uuid().await? != AMS_SERVICE {
                continue;
            }

            for characteristic in service.characteristics().await? {
                if characteristic.uuid().await? == REMOTE_COMMAND {
                    ams::write_request(&characteristic, &[id]).await?;
                    return Ok(());
                }
            }
        }

        bail!("AMS Remote Command not found")
    }
}

fn owned(value: Value<'_>) -> OwnedValue {
    value.try_into_owned().expect("Valid metadata value")
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    async fn play(&self) -> fdo::Result<()> {
        self.send(0x00).await
    }

    async fn pause(&self) -> fdo::Result<()> {
        self.send(0x01).await
    }

    async fn play_pause(&self) -> fdo::Result<()> {
        self.send(0x02).await
    }

    async fn next(&self) -> fdo::Result<()> {
        self.send(0x03).await
    }

    async fn previous(&self) -> fdo::Result<()> {
        self.send(0x04).await
    }

    fn stop(&self) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported("Stop unavailable".into()))
    }

    fn seek(&self, _offset: i64) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported("Seek unavailable".into()))
    }

    fn set_position(&self, _track_id: ObjectPath<'_>, _position: i64) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported("Seek unavailable".into()))
    }

    fn open_uri(&self, _uri: String) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported("OpenUri unavailable".into()))
    }

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        if !self.online {
            return "Stopped";
        }

        match self.state.playback {
            Some(PlaybackState::Playing) => "Playing",
            Some(PlaybackState::Paused) => "Paused",
            _ => "Stopped",
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let mut metadata = HashMap::new();

        if !self.online {
            return metadata;
        }

        let Some(title) = &self.state.title else {
            return metadata;
        };

        let mut hasher = DefaultHasher::new();
        self.state.artist.hash(&mut hasher);
        self.state.album.hash(&mut hasher);
        title.hash(&mut hasher);

        let track_id = ObjectPath::try_from(format!(
            "/org/mpris/MediaPlayer2/track/t{:016x}",
            hasher.finish()
        ))
        .expect("Valid track object path");

        metadata.insert("mpris:trackid".into(), owned(Value::from(track_id)));

        metadata.insert("xesam:title".into(), owned(Value::from(title.clone())));

        if let Some(artist) = &self.state.artist {
            metadata.insert(
                "xesam:artist".into(),
                owned(Value::from(vec![artist.clone()])),
            );
        }

        if let Some(album) = &self.state.album {
            metadata.insert("xesam:album".into(), owned(Value::from(album.clone())));
        }

        if let Some(duration) = self.state.duration {
            metadata.insert(
                "mpris:length".into(),
                OwnedValue::from((duration * 1_000_000.0) as i64),
            );
        }

        metadata
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        if !self.online {
            return 0;
        }

        let mut elapsed = self.state.elapsed.unwrap_or(0.0);

        if self.state.playback == Some(PlaybackState::Playing) {
            elapsed +=
                self.sampled_at.elapsed().as_secs_f64() * self.state.playback_rate.unwrap_or(1.0);
        }

        if let Some(duration) = self.state.duration {
            elapsed = elapsed.min(duration);
        }

        (elapsed.max(0.0) * 1_000_000.0) as i64
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.volume.unwrap_or(0.0)
    }

    #[zbus(property)]
    fn set_volume(&self, _volume: f64) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported(
            "Absolute volume unavailable".into(),
        ))
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn set_rate(&self, rate: f64) -> fdo::Result<()> {
        if rate == 1.0 {
            Ok(())
        } else {
            Err(fdo::Error::NotSupported("Playback rate unavailable".into()))
        }
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.online
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.online
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.online
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.online
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        false
    }
}

struct RelativeVolume;

#[interface(name = "org.ibridge.MediaControl1")]
impl RelativeVolume {
    async fn volume_up(
        &self,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> fdo::Result<()> {
        let interface = server
            .interface::<_, Player>(PATH)
            .await
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        let player = interface.get().await;
        player.send(0x05).await
    }

    async fn volume_down(
        &self,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> fdo::Result<()> {
        let interface = server
            .interface::<_, Player>(PATH)
            .await
            .map_err(|e| fdo::Error::Failed(e.to_string()))?;
        let player = interface.get().await;
        player.send(0x06).await
    }
}

pub struct Mpris {
    connection: Connection,
}

impl Mpris {
    pub async fn start(adapter: &Adapter, address: Address) -> Result<Self> {
        let connection = Connection::session().await?;

        connection.object_server().at(PATH, Root).await?;

        connection
            .object_server()
            .at(
                PATH,
                Player {
                    adapter: adapter.clone(),
                    address,
                    state: MediaState::default(),
                    online: false,
                    sampled_at: Instant::now(),
                    command_lock: tokio::sync::Mutex::new(()),
                },
            )
            .await?;

        connection.object_server().at(PATH, RelativeVolume).await?;
        connection.request_name(BUS_NAME).await?;

        println!("[OK] MPRIS registered: {}", BUS_NAME);

        Ok(Self { connection })
    }

    pub async fn publish(&self, state: Option<&MediaState>, playback_sample: bool) -> Result<()> {
        let interface = self
            .connection
            .object_server()
            .interface::<_, Player>(PATH)
            .await?;

        let mut player = interface.get_mut().await;
        let emitter = interface.signal_emitter();

        let old_metadata = player.metadata();
        let old_status = player.playback_status().to_owned();
        let old_volume = player.volume();
        let old_online = player.online;

        player.online = state.is_some();
        player.state = state.cloned().unwrap_or_default();

        if playback_sample || state.is_none() {
            player.sampled_at = Instant::now();
        }

        if old_metadata != player.metadata() {
            player.metadata_changed(emitter).await?;
        }

        if old_status != player.playback_status() {
            player.playback_status_changed(emitter).await?;
        }

        if old_volume != player.volume() {
            player.volume_changed(emitter).await?;
        }

        if old_online != player.online {
            player.can_play_changed(emitter).await?;
            player.can_pause_changed(emitter).await?;
            player.can_go_next_changed(emitter).await?;
            player.can_go_previous_changed(emitter).await?;
        }

        Ok(())
    }
}
