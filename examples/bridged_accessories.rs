//! A bridge with several kinds of accessory, one of which is added and removed while the server runs.
//!
//! Run `cargo run --example bridged_accessories` and add the bridge in the Home app with the code 111-22-333.

use std::time::Duration;

use hap::{
    Config, HapType, MacAddress, Pin, Result,
    accessory::{
        AccessoryCategory, AccessoryInformation, bridge::BridgeAccessory,
        lightbulb::LightbulbAccessory, lock::LockAccessory, outlet::OutletAccessory,
        switch::SwitchAccessory, thermostat::ThermostatAccessory,
    },
    characteristic::CharacteristicCallbacks,
    futures::{StreamExt, channel::mpsc},
    serde_json::json,
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
};

fn named(name: &str) -> AccessoryInformation {
    AccessoryInformation {
        name: name.into(),
        ..Default::default()
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    std::env::set_var("RUST_LOG", "hap=debug");
    env_logger::init();

    // Every accessory on a bridge needs its own ID; the bridge itself is 1.
    let bridge = BridgeAccessory::new(1, named("Acme Bridge"))?;
    let mut lightbulb = LightbulbAccessory::new(2, named("Lightbulb"))?;
    let outlet = OutletAccessory::new(3, named("Outlet"))?;
    let switch = SwitchAccessory::new(4, named("Switch"))?;
    let mut thermostat = ThermostatAccessory::new(5, named("Thermostat"))?;
    let mut lock = LockAccessory::new(6, named("Lock"))?;

    // Home sets a target and waits for the current state to follow. A callback cannot reach another characteristic of
    // its accessory, so each new target is passed on to a task below. A real accessory reports its current state once
    // the hardware has moved.
    let (reached, mut targets) = mpsc::unbounded();
    let to_lock = reached.clone();
    lock.lock_mechanism
        .lock_target_state
        .on_update(Some(move |_: &u8, target: &u8| {
            to_lock.unbounded_send((HapType::LockCurrentState, *target))?;
            Ok(())
        }));
    thermostat
        .thermostat
        .target_heating_cooling_state
        .on_update(Some(move |_: &u8, target: &u8| {
            // "Auto" is a target only: currently it is heating or cooling.
            let current = if *target == 3 { 1 } else { *target };
            reached.unbounded_send((HapType::CurrentHeatingCoolingState, current))?;
            Ok(())
        }));

    lightbulb
        .lightbulb
        .power_state
        .on_update(Some(|old: &bool, new: &bool| {
            println!("lightbulb power changed from {old} to {new}");
            Ok(())
        }));

    let mut storage = FileStorage::new(concat!("data/", env!("CARGO_CRATE_NAME"))).await?;
    let config = match storage.load_config().await {
        Ok(mut config) => {
            config.redetermine_local_ip();
            storage.save_config(&config).await?;
            config
        }
        Err(_) => {
            let config = Config {
                pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3])?,
                name: "Acme Bridge".into(),
                device_id: MacAddress::from([10, 20, 30, 40, 50, 60]),
                category: AccessoryCategory::Bridge,
                ..Default::default()
            };
            storage.save_config(&config).await?;
            config
        }
    };

    let server = IpServer::new(config, storage).await?;
    server.add_accessory(bridge).await?;
    server.add_accessory(lightbulb).await?;
    server.add_accessory(outlet).await?;
    server.add_accessory(switch).await?;
    let thermostat = server.add_accessory(thermostat).await?;
    let lock = server.add_accessory(lock).await?;

    let report = async {
        while let Some((characteristic, value)) = targets.next().await {
            let (accessory, service) = match characteristic {
                HapType::LockCurrentState => (&lock, HapType::LockMechanism),
                _ => (&thermostat, HapType::Thermostat),
            };
            let mut accessory = accessory.lock().await;
            accessory
                .get_mut_service(service)
                .and_then(|service| service.get_mut_characteristic(characteristic))
                .expect("the accessory has a current state")
                .set_value(json!(value))
                .await?;
        }
        Ok(())
    };

    let handle = server.run_handle();

    // A second lightbulb appears after 10 seconds and is removed 30 seconds later.
    let changes = async {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let visitor = LightbulbAccessory::new(7, named("Visiting Lightbulb"))?;
        let visitor = server.add_accessory(visitor).await?;
        println!("added the visiting lightbulb");

        tokio::time::sleep(Duration::from_secs(30)).await;
        server.remove_accessory(&visitor).await?;
        println!("removed the visiting lightbulb");
        Ok(())
    };

    futures::try_join!(handle, changes, report)?;
    Ok(())
}
