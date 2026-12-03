use crate::{AMS_SERVICE, ENTITY_UPDATE, ams, bluetooth, mpris::Mpris};

use anyhow::{Result, bail};
use bluer::{Adapter, Address, adv::AdvertisementHandle};
use std::time::{Duration, Instant};

const MIN_RETRY: Duration = Duration::from_secs(3);
const MAX_RETRY: Duration = Duration::from_secs(15);
const STABLE_SESSION: Duration = Duration::from_secs(30);
const MIN_REFRESH: Duration = Duration::from_secs(60);
const MAX_REFRESH: Duration = Duration::from_secs(300);
const ADVERTISEMENT_GAP: Duration = Duration::from_secs(2);

fn next_refresh_delay(delay: Duration) -> Duration {
    (delay * 2).min(MAX_REFRESH)
}

pub async fn run(adapter: &Adapter, address: Address) -> Result<()> {
    println!("==============================");
    println!(" iBridge Daemon v0.1.0-dev");
    println!(" BLE-first Connection Manager");
    println!("==============================");

    println!("[Daemon] Adapter: {}", adapter.name());
    println!("[Daemon] Target: {}", address);

    let mut advertisement = Some(bluetooth::start_advertising(adapter).await?);

    let mpris = Mpris::start(adapter, address).await?;

    println!("[Daemon] Running");
    println!("[BLE] Passive connection mode");

    tokio::select! {
        _ = reconnect_loop(
            adapter,
            address,
            &mpris,
            &mut advertisement,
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

async fn refresh_advertisement(
    adapter: &Adapter,
    advertisement: &mut Option<AdvertisementHandle>,
) -> Result<()> {
    if !adapter.is_powered().await? {
        bail!("Bluetooth adapter is powered off; leaving it unchanged");
    }

    println!("[Recovery] Refreshing iBridge LE advertisement");
    // Only unregister the advertisement owned by iBridge.
    drop(advertisement.take());
    // BlueR unregisters asynchronously after the handle is dropped.
    tokio::time::sleep(ADVERTISEMENT_GAP).await;
    *advertisement = Some(bluetooth::start_advertising(adapter).await?);
    println!("[Recovery] LE advertisement registered again");
    Ok(())
}

async fn reconnect_loop(
    adapter: &Adapter,
    address: Address,
    mpris: &Mpris,
    advertisement: &mut Option<AdvertisementHandle>,
) {
    let mut retry_delay = MIN_RETRY;
    let mut refresh_delay = MIN_REFRESH;
    let mut refresh_at = Instant::now() + refresh_delay;

    loop {
        // Set by AMS only after notifications and entity subscriptions succeed.
        let mut ready_at = None;
        match connect_session(adapter, address, mpris, &mut ready_at).await {
            Ok(()) => println!("[AMS] Session ended"),
            Err(error) => println!("[Connection] {error:#}"),
        }

        if let Err(error) = mpris.publish(None, false).await {
            eprintln!("[MPRIS] Failed to clear state: {error:#}");
        }

        if ready_at.is_some_and(|started| started.elapsed() >= STABLE_SESSION) {
            retry_delay = MIN_RETRY;
            refresh_delay = MIN_REFRESH;
            refresh_at = Instant::now() + refresh_delay;
            println!("[Recovery] Stable AMS session ended; backoff reset");
        }

        // connect_session holds this loop for the entire AMS session.
        // A refresh can therefore only occur after the listener has exited.
        if Instant::now() >= refresh_at {
            match refresh_advertisement(adapter, advertisement).await {
                Ok(()) => {}
                Err(error) => eprintln!("[Recovery] Advertisement refresh failed: {error:#}"),
            }
            refresh_delay = next_refresh_delay(refresh_delay);
            refresh_at = Instant::now() + refresh_delay;
            println!(
                "[Recovery] Next advertisement refresh eligible in {}s if AMS remains unavailable",
                refresh_delay.as_secs()
            );
        }

        println!(
            "[BLE] Waiting for AMS session; retry in {}s",
            retry_delay.as_secs()
        );
        tokio::time::sleep(retry_delay).await;
        retry_delay = (retry_delay * 2).min(MAX_RETRY);
    }
}

async fn connect_session(
    adapter: &Adapter,
    address: Address,
    mpris: &Mpris,
    ready_at: &mut Option<Instant>,
) -> Result<()> {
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

            return ams::listen_metadata(&device, &characteristic, Some(mpris), Some(ready_at))
                .await;
        }

        bail!("Entity Update characteristic not found");
    }

    bail!("Waiting for Apple Media Service");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertisement_refresh_backoff_is_bounded() {
        let mut delay = MIN_REFRESH;
        for seconds in [60, 120, 240, 300, 300] {
            assert_eq!(delay, Duration::from_secs(seconds));
            delay = next_refresh_delay(delay);
        }
    }
}
