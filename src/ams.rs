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
use std::time::{Duration, Instant};
use uuid::Uuid;

const ENTITY_ATTRIBUTE_UUID: Uuid = Uuid::from_u128(0xc6b2f38c23ab46d8a6aba3a870bbd5d7);

const FLAG_TRUNCATED: u8 = 0x01;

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

async fn find_entity_attribute(device: &Device, update: &Characteristic) -> Result<Characteristic> {
    let service = device.service(update.service_id()).await?;

    for characteristic in service.characteristics().await? {
        if characteristic.uuid().await? == ENTITY_ATTRIBUTE_UUID {
            return Ok(characteristic);
        }
    }

    bail!("AMS Entity Attribute not found")
}

fn is_truncated(data: &[u8]) -> bool {
    data.len() >= 3 && data[2] & FLAG_TRUNCATED != 0
}

fn build_full_update(entity: u8, attribute: u8, value: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(3 + value.len());

    packet.extend_from_slice(&[entity, attribute, 0x00]);
    packet.extend_from_slice(value);

    packet
}

async fn recover_truncated(
    device: &Device,
    update: &Characteristic,
    data: &[u8],
) -> Result<Vec<u8>> {
    if data.len() < 3 {
        bail!("Invalid AMS packet");
    }

    let entity = data[0];
    let attribute = data[1];

    println!(
        "[AMS] Truncated attribute: entity={}, attribute={}, bytes={}",
        entity,
        attribute,
        data.len() - 3,
    );

    let characteristic = find_entity_attribute(device, update).await?;

    write_request(&characteristic, &[entity, attribute])
        .await
        .context("Failed to select Entity Attribute")?;

    let value = characteristic
        .read()
        .await
        .context("Failed to read full Entity Attribute")?;

    println!("[AMS] Full attribute recovered: {} bytes", value.len());

    Ok(build_full_update(entity, attribute, &value))
}

pub async fn watch_metadata(device: &Device, characteristic: &Characteristic) -> Result<()> {
    tokio::select! {
        result = listen_metadata(
            device,
            characteristic,
            None,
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
    ready_at: Option<&mut Option<Instant>>,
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

    if let Some(ready_at) = ready_at {
        *ready_at = Some(Instant::now());
    }

    let mut health_check = tokio::time::interval(Duration::from_secs(3));

    health_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    health_check.tick().await;

    loop {
        tokio::select! {
            packet = notifications.next() => {
                match packet {
                    Some(data) => {
                        let data = if is_truncated(&data) {
                            match recover_truncated(
                                device,
                                characteristic,
                                &data,
                            ).await {
                                Ok(full) => full,

                                Err(error) => {
                                    eprintln!(
                                        "[AMS] Attribute recovery failed: {error:#}"
                                    );
                                    continue;
                                }
                            }
                        } else {
                            data
                        };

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_truncated_metadata() {
        assert!(is_truncated(b"\x02\x02\x01Partial title"));

        assert!(!is_truncated(b"\x02\x02\x00Complete title"));

        assert!(!is_truncated(&[]));
        assert!(!is_truncated(&[0x02, 0x02]));
    }

    #[test]
    fn recovered_metadata_updates_state() {
        let value = "The flowers are also noisy".as_bytes();

        let packet = build_full_update(0x02, 0x02, value);

        let mut state = MediaState::default();

        assert!(!is_truncated(&packet));
        assert!(state.update(&packet));

        assert_eq!(state.title.as_deref(), Some("The flowers are also noisy"));
    }
}
