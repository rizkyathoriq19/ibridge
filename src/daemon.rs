use crate::{AMS_SERVICE, ENTITY_UPDATE, ams, bluetooth, mpris::Mpris};

use anyhow::{Result, bail};
use bluer::{Adapter, Address};
use std::time::{Duration, Instant};

const MIN_RETRY: Duration = Duration::from_secs(3);
const MAX_RETRY: Duration = Duration::from_secs(15);
const STABLE_SESSION: Duration = Duration::from_secs(30);

pub async fn run(adapter: &Adapter, address: Address) -> Result<()> {
    println!("==============================");
    println!(" iBridge Daemon v0.1.0-dev");
    println!(" BLE-first Connection Manager");
    println!("==============================");

    println!("[Daemon] Adapter: {}", adapter.name());
    println!("[Daemon] Target: {}", address);

    let advertisement = bluetooth::start_advertising(adapter).await?;

    let mpris = Mpris::start(adapter, address).await?;

    println!("[Daemon] Running");
    println!("[BLE] Passive connection mode");

    tokio::select! {
        _ = reconnect_loop(
            adapter,
            address,
            &mpris,
        ) => {}

        result = tokio::signal::ctrl_c() => {
            result?;
            println!("\n[Daemon] Shutdown requested");
        }
    }

    if let Err(error) = mpris.publish(None, false).await {
        eprintln!("[MPRIS] Shutdown error: {error:#}");
    }

    drop(advertisement);

    tokio::time::sleep(Duration::from_secs(1)).await;

    println!("[Daemon] Stopped");

    Ok(())
}

async fn reconnect_loop(adapter: &Adapter, address: Address, mpris: &Mpris) {
    let mut retry_delay = MIN_RETRY;

    loop {
        let session_started = Instant::now();

        match connect_session(adapter, address, mpris).await {
            Ok(()) => {
                println!("[AMS] Session ended");
            }

            Err(error) => {
                println!("[Connection] {error:#}");
            }
        }

        if let Err(error) = mpris.publish(None, false).await {
            eprintln!("[MPRIS] Failed to clear state: {error:#}");
        }

        if session_started.elapsed() >= STABLE_SESSION {
            retry_delay = MIN_RETRY;
        }

        println!(
            "[BLE] Waiting for AMS session; retry in {}s",
            retry_delay.as_secs()
        );

        tokio::time::sleep(retry_delay).await;

        retry_delay = (retry_delay * 2).min(MAX_RETRY);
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
