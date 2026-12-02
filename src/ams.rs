use crate::media::MediaState;
use crate::mpris::Mpris;

use anyhow::{Context, Result, bail};
use bluer::{
    Device,
    gatt::{
        WriteOp,
        remote::{Characteristic, CharacteristicWriteRequest},
    },
};

use futures::{StreamExt, pin_mut};
use std::time::Duration;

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

pub async fn watch_metadata(device: &Device, characteristic: &Characteristic) -> Result<()> {
    tokio::select! {
        result = listen_metadata(
            device,
            characteristic,
            None,
        ) => result,

        result = tokio::signal::ctrl_c() => {
            result?;
            println!("[AMS] Listener stopped");
            Ok(())
        }
    }
}

pub async fn listen_metadata(
    device: &Device,
    characteristic: &Characteristic,
    mpris: Option<&Mpris>,
) -> Result<()> {
    let notifications = characteristic
        .notify()
        .await
        .context("Failed to enable AMS notifications")?;

    pin_mut!(notifications);

    println!("[OK] Notifications enabled");

    write_request(characteristic, &[0x02, 0x00, 0x01, 0x02, 0x03])
        .await
        .context("Failed to subscribe Track Entity")?;

    write_request(characteristic, &[0x00, 0x00, 0x01, 0x02])
        .await
        .context("Failed to subscribe Player Entity")?;

    println!("[OK] Metadata subscribed");
    println!("[AMS] Listener active");

    let mut state = MediaState::default();

    if let Some(mpris) = mpris {
        mpris.publish(Some(&state), false).await?;
    }

    let mut health_check = tokio::time::interval(Duration::from_secs(3));

    health_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    health_check.tick().await;

    loop {
        tokio::select! {
            packet = notifications.next() => {
                match packet {
                    Some(data) => {
                        if state.update(&data) {
                            println!("[MediaState] {:?}", state);

                            if let Some(mpris) = mpris {
                                let playback_sample =
                                    data.starts_with(&[0x00, 0x01]);

                                mpris.publish(
                                    Some(&state),
                                    playback_sample,
                                ).await?;
                            }
                        }
                    }

                    None => {
                        bail!("AMS notification stream ended");
                    }
                }
            }

            _ = health_check.tick() => {
                if !device.is_connected().await? {
                    bail!("Bluetooth disconnected");
                }

                if !device.is_services_resolved().await? {
                    bail!("GATT services unresolved");
                }

                if characteristic.notifying().await? != Some(true) {
                    bail!("GATT notifications inactive");
                }
            }
        }
    }
}
