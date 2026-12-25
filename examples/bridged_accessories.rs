//! A bridge with several kinds of accessory, one of which is added and removed while the server runs.
//!
//! Run `cargo run --example bridged_accessories` and add the bridge in the Home app with the code 111-22-333.

use std::time::Duration;

use hap::{
    Config, MacAddress, Pin, Result,
    accessory::{
        AccessoryCategory, AccessoryInformation, bridge::BridgeAccessory,
        lightbulb::LightbulbAccessory, lock::LockAccessory, outlet::OutletAccessory,
        switch::SwitchAccessory, thermostat::ThermostatAccessory,
    },
    characteristic::CharacteristicCallbacks,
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
    let thermostat = ThermostatAccessory::new(5, named("Thermostat"))?;
    let lock = LockAccessory::new(6, named("Lock"))?;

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
    server.add_accessory(thermostat).await?;
    server.add_accessory(lock).await?;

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

    futures::try_join!(handle, changes)?;
    Ok(())
}
