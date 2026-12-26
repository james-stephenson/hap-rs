//! Reacting to a controller with synchronous and asynchronous callbacks, and reporting a change from the accessory.
//!
//! Run `cargo run --example callbacks` and add the lightbulb in the Home app with the code 111-22-333.

use std::time::Duration;

use hap::{
    Config, HapType, MacAddress, Pin, Result,
    accessory::{AccessoryCategory, AccessoryInformation, lightbulb::LightbulbAccessory},
    characteristic::{AsyncCharacteristicCallbacks, CharacteristicCallbacks},
    futures::future::FutureExt,
    serde_json::Value,
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
};

#[tokio::main]
async fn main() -> Result<()> {
    std::env::set_var("RUST_LOG", "hap=debug");
    env_logger::init();

    let mut lightbulb = LightbulbAccessory::new(
        1,
        AccessoryInformation {
            name: "Acme Lightbulb".into(),
            ..Default::default()
        },
    )?;

    // Synchronous callbacks, for work that returns at once. `on_read` can supply a new value by returning `Some`.
    lightbulb.lightbulb.power_state.on_read(Some(|| {
        println!("power state read");
        Ok(None)
    }));
    lightbulb
        .lightbulb
        .power_state
        .on_update(Some(|old: &bool, new: &bool| {
            println!("power state changed from {old} to {new}");
            Ok(())
        }));

    // Asynchronous callbacks, for work that waits, such as talking to hardware.
    if let Some(brightness) = lightbulb.lightbulb.brightness.as_mut() {
        brightness.on_read_async(Some(|| {
            async {
                println!("brightness read");
                Ok(None)
            }
            .boxed()
        }));
        brightness.on_update_async(Some(|old: i32, new: i32| {
            async move {
                println!("brightness changed from {old} to {new}");
                Ok(())
            }
            .boxed()
        }));
    }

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
                name: "Acme Lightbulb".into(),
                device_id: MacAddress::from([10, 20, 30, 40, 50, 60]),
                category: AccessoryCategory::Lightbulb,
                ..Default::default()
            };
            storage.save_config(&config).await?;
            config
        }
    };

    let server = IpServer::new(config, storage).await?;
    let lightbulb = server.add_accessory(lightbulb).await?;

    let handle = server.run_handle();

    // As if someone used a switch on the wall: the accessory already has the new state, so publish it. Controllers that
    // subscribed are told, and no callback runs. `set_value` would act like a write from a controller instead.
    let wall_switch = async {
        let mut on = false;
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            on = !on;
            let mut accessory = lightbulb.lock().await;
            let power = accessory
                .get_mut_service(HapType::Lightbulb)
                .and_then(|service| service.get_mut_characteristic(HapType::PowerState))
                .expect("a lightbulb has a power state");
            power.publish_value(Value::Bool(on)).await?;
        }
        #[allow(unreachable_code)]
        Ok(())
    };

    futures::try_join!(handle, wall_switch)?;
    Ok(())
}
