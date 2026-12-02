use crate::mpris::Mpris;
use crate::{AMS_SERVICE, ENTITY_UPDATE, ams, bluetooth};

use anyhow::{Result, bail};
use bluer::{Adapter, Address};
use std::time::Duration;

pub async fn run(adapter: &Adapter, address: Address) -> Result<()> {
    println!("==============================");
    println!(" iBridge Daemon v0.1.0-dev");
    println!("==============================");

    println!("[Daemon] Adapter: {}", adapter.name());
    println!("[Daemon] Target: {}", address);

    let advertisement = bluetooth::start_advertising(adapter).await?;

    println!("[Daemon] Running");
    println!("[Daemon] Press Ctrl+C to stop");

    let mpris = Mpris::start(adapter, address).await?;
    tokio::select! {
        _ = reconnect_loop(adapter, address, &mpris) => {}

        result = tokio::signal::ctrl_c() => {
            result?;
            println!("\n[Daemon] Shutdown requested");
        }
    }

    drop(advertisement);

    tokio::time::sleep(Duration::from_secs(1)).await;

    println!("[Daemon] Stopped");

    Ok(())
}

async fn reconnect_loop(adapter: &Adapter, address: Address, mpris: &Mpris) {
    loop {
        println!("[Connection] Checking iPhone...");

        match connect_session(adapter, address, mpris).await {
            Ok(()) => {
                println!("[Connection] Session ended");
            }

            Err(error) => {
                println!("[Connection] {:#}", error);
            }
        }

        if let Err(error) = mpris.publish(None, false).await {
            eprintln!("[MPRIS] Failed to clear state: {error:#}");
        }

        println!("[Connection] Retrying in 3 seconds...");

        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

async fn connect_session(adapter: &Adapter, address: Address, mpris: &Mpris) -> Result<()> {
    let device = adapter.device(address)?;

    if !device.is_connected().await? {
        bail!("Waiting for iPhone connection");
    }

    if !device.is_services_resolved().await? {
        bail!("Waiting for GATT services");
    }

    for service in device.services().await? {
        if service.uuid().await? != AMS_SERVICE {
            continue;
        }

        println!("[OK] Apple Media Service found");

        for characteristic in service.characteristics().await? {
            if characteristic.uuid().await? != ENTITY_UPDATE {
                continue;
            }

            println!("[OK] Entity Update found");

            return ams::listen_metadata(&device, &characteristic, Some(mpris)).await;
        }

        bail!("Entity Update characteristic not found");
    }

    bail!("Waiting for Apple Media Service");
}
