mod ams;
mod bluetooth;
mod daemon;
mod media;
mod mpris;

use anyhow::{Context, Result, bail};
use bluer::{Address, Session};
use std::env;
use uuid::Uuid;

const AMS_SERVICE: Uuid = Uuid::from_u128(0x89d3502b0f36433a8ef4c502ad55f8dc);

const REMOTE_COMMAND: Uuid = Uuid::from_u128(0x9b3c81d857b14a8ab8df0e56f7ca51c2);

const ENTITY_UPDATE: Uuid = Uuid::from_u128(0x2f7cabce808d411f9a0cbb92ba96c102);

const ENTITY_ATTRIBUTE: Uuid = Uuid::from_u128(0xc6b2f38c23ab46d8a6aba3a870bbd5d7);

#[tokio::main]
async fn main() -> Result<()> {
    let address: Address = env::args()
        .nth(1)
        .context("Usage: ibridge <MAC> [command]")?
        .parse()?;

    let command = env::args().nth(2).unwrap_or_else(|| "discover".to_string());

    let session = Session::new().await?;
    let adapter = session.default_adapter().await?;

    if command == "daemon" {
        return daemon::run(&adapter, address).await;
    }

    if command == "advertise" {
        return bluetooth::advertise(&adapter).await;
    }

    let device = adapter.device(address)?;

    println!("iBridge v0.1.0-dev");
    println!("Adapter: {}", adapter.name());
    println!("Device: {}", address);

    if !device.is_connected().await? {
        bail!("iPhone is not connected");
    }

    println!("Bluetooth: Connected");

    for service in device.services().await? {
        if service.uuid().await? != AMS_SERVICE {
            continue;
        }

        println!("Apple Media Service: Found");

        let mut remote = None;
        let mut entity_update = None;

        for characteristic in service.characteristics().await? {
            let uuid = characteristic.uuid().await?;

            match uuid {
                REMOTE_COMMAND => {
                    println!("[OK] Remote Command");
                    remote = Some(characteristic);
                }
                ENTITY_UPDATE => {
                    println!("[OK] Entity Update");
                    entity_update = Some(characteristic);
                }
                ENTITY_ATTRIBUTE => {
                    println!("[OK] Entity Attribute");
                }
                _ => {}
            }
        }

        if command == "discover" {
            return Ok(());
        }

        if command == "watch" {
            let update = entity_update.context("Entity Update characteristic not found")?;

            return ams::watch_metadata(&device, &update).await;
        }

        let command_id: u8 = match command.as_str() {
            "play" => 0x00,
            "pause" => 0x01,
            "toggle" => 0x02,
            "next" => 0x03,
            "previous" => 0x04,
            "volume-up" => 0x05,
            "volume-down" => 0x06,
            _ => bail!("Unknown command: {}", command),
        };

        let remote = remote.context("Remote Command characteristic not found")?;

        ams::write_request(&remote, &[command_id]).await?;

        println!("Command sent: {}", command);

        return Ok(());
    }

    bail!("Apple Media Service not found");
}
