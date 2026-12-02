use anyhow::{Context, Result};
use bluer::{
    Adapter,
    adv::{Advertisement, AdvertisementHandle, Feature, Type},
};
use std::time::Duration;
use uuid::Uuid;

const ANCS_SERVICE: Uuid = Uuid::from_u128(0x7905f431b5ce4e99a40f4b1e122d00d0);

pub async fn start_advertising(adapter: &Adapter) -> Result<AdvertisementHandle> {
    let advertisement = Advertisement {
        advertisement_type: Type::Peripheral,

        solicit_uuids: [ANCS_SERVICE].into_iter().collect(),

        system_includes: [Feature::LocalName].into_iter().collect(),

        discoverable: Some(true),
        discoverable_timeout: Some(Duration::ZERO),
        timeout: None,

        ..Default::default()
    };

    println!("[BLE] Starting advertising...");
    println!("[BLE] Adapter: {}", adapter.name());

    let handle = adapter
        .advertise(advertisement)
        .await
        .context("Failed to register BLE advertisement")?;

    println!("[OK] BLE advertisement registered");
    println!("[OK] ANCS solicitation active");

    Ok(handle)
}

pub async fn advertise(adapter: &Adapter) -> Result<()> {
    let handle = start_advertising(adapter).await?;

    println!("[BLE] Waiting for iPhone...");
    println!("Press Ctrl+C to stop.");

    tokio::signal::ctrl_c().await?;

    drop(handle);
    tokio::time::sleep(Duration::from_secs(1)).await;

    println!("[BLE] Advertisement stopped");

    Ok(())
}
