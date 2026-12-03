use futures_util::{StreamExt, stream::select_all};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use zbus::{Connection, MatchRule, MessageStream, message::Type};

const MPRIS_SERVICE: &str = "org.mpris.MediaPlayer2.ibridge";

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";

const BLUEZ_SERVICE: &str = "org.bluez";

const RETRY_DELAY: Duration = Duration::from_secs(3);

pub fn start(app: AppHandle) {
    let media_app = app.clone();

    tauri::async_runtime::spawn(async move {
        run(media_app, false).await;
    });

    tauri::async_runtime::spawn(async move {
        run(app, true).await;
    });
}

fn owner_rule(service: &'static str) -> zbus::Result<MatchRule<'static>> {
    Ok(MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .add_arg(service)?
        .build())
}

fn media_rules() -> zbus::Result<Vec<MatchRule<'static>>> {
    Ok(vec![
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(MPRIS_SERVICE)?
            .path(MPRIS_PATH)?
            .interface("org.freedesktop.DBus.Properties")?
            .member("PropertiesChanged")?
            .add_arg("org.mpris.MediaPlayer2.Player")?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(MPRIS_SERVICE)?
            .path(MPRIS_PATH)?
            .interface("org.mpris.MediaPlayer2.Player")?
            .member("Seeked")?
            .build(),
        owner_rule(MPRIS_SERVICE)?,
    ])
}

fn bluez_property_rule(interface: &'static str) -> zbus::Result<MatchRule<'static>> {
    Ok(MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BLUEZ_SERVICE)?
        .path_namespace("/org/bluez")?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .add_arg(interface)?
        .build())
}

fn device_rules() -> zbus::Result<Vec<MatchRule<'static>>> {
    Ok(vec![
        bluez_property_rule("org.bluez.Device1")?,
        bluez_property_rule("org.bluez.Battery1")?,
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ_SERVICE)?
            .interface("org.freedesktop.DBus.ObjectManager")?
            .member("InterfacesAdded")?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ_SERVICE)?
            .interface("org.freedesktop.DBus.ObjectManager")?
            .member("InterfacesRemoved")?
            .build(),
        owner_rule(BLUEZ_SERVICE)?,
    ])
}

async fn run(app: AppHandle, system: bool) {
    let event = if system {
        "device-changed"
    } else {
        "media-changed"
    };

    loop {
        match watch(&app, system, event).await {
            Ok(()) => {
                println!("[Events] {event}: stream ended");
            }

            Err(error) => {
                eprintln!("[Events] {event}: {error}");
            }
        }

        let _ = app.emit(event, ());

        println!("[Events] {event}: retrying in 3s");

        tokio::time::sleep(RETRY_DELAY).await;
    }
}

async fn watch(app: &AppHandle, system: bool, event: &str) -> zbus::Result<()> {
    let connection = if system {
        Connection::system().await?
    } else {
        Connection::session().await?
    };

    let rules = if system {
        device_rules()?
    } else {
        media_rules()?
    };

    let mut streams = Vec::new();

    for rule in rules {
        let stream = MessageStream::for_match_rule(rule, &connection, Some(128)).await?;

        streams.push(stream);
    }

    let mut messages = select_all(streams);

    println!("[Events] {event}: listener ready");

    let _ = app.emit(event, ());

    while let Some(message) = messages.next().await {
        message?;

        if let Err(error) = app.emit(event, ()) {
            eprintln!("[Events] Emit failed: {error}");
        }
    }

    Ok(())
}
