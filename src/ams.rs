use crate::media::MediaState;
use anyhow::{Context, Result};
use bluer::gatt::{
    WriteOp,
    remote::{Characteristic, CharacteristicWriteRequest},
};
use futures::{StreamExt, pin_mut};

pub async fn write_request(characteristic: &Characteristic, data: &[u8]) -> Result<()> {
    characteristic
        .write_ext(
            data,
            &CharacteristicWriteRequest {
                op_type: WriteOp::Request,
                ..Default::default()
            },
        )
        .await?;

    Ok(())
}

pub async fn watch_metadata(characteristic: &Characteristic) -> Result<()> {
    let notifications = characteristic
        .notify()
        .await
        .context("Failed to enable AMS notifications")?;

    pin_mut!(notifications);

    println!("[OK] Notifications enabled");

    write_request(characteristic, &[0x02, 0x00, 0x01, 0x02, 0x03]).await?;

    write_request(characteristic, &[0x00, 0x00, 0x01, 0x02]).await?;

    println!("[OK] Metadata subscribed");
    println!("Listening for AMS updates...");
    println!("Press Ctrl+C to stop.\n");

    let shutdown = tokio::signal::ctrl_c();
    pin_mut!(shutdown);
    let mut state = MediaState::default();

    loop {
        tokio::select! {
            packet = notifications.next() => {
                match packet {
                    Some(data) => {
                        parse_update(&data);

                        if state.update(&data) {
                            println!("\n[MediaState] {:#?}\n", state);
                        }
                    }
                    None => {
                        println!("Notification stream ended.");
                        break;
                    }
                }
            }

            result = &mut shutdown => {
                result?;
                println!("\nListener stopped.");
                break;
            }
        }
    }

    Ok(())
}

fn parse_update(data: &[u8]) {
    if data.len() < 3 {
        return;
    }

    let entity = data[0];
    let attribute = data[1];
    let flags = data[2];
    let value = String::from_utf8_lossy(&data[3..]);

    let name = match (entity, attribute) {
        (0x00, 0x00) => "Player",
        (0x00, 0x01) => "Playback",
        (0x00, 0x02) => "Volume",
        (0x02, 0x00) => "Artist",
        (0x02, 0x01) => "Album",
        (0x02, 0x02) => "Title",
        (0x02, 0x03) => "Duration",
        _ => "Unknown",
    };

    if flags & 0x01 != 0 {
        println!("[{}] {} (truncated)", name, value);
    } else {
        println!("[{}] {}", name, value);
    }
}
