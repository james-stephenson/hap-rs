//! A light that offers Adaptive Lighting. It needs a home hub, such as a HomePod or an Apple TV.
//!
//! Run `cargo run --example adaptive_lighting` and add the light in the Home app with the code 111-22-333, or show the
//! printed setup URI as a QR code and scan it.

use hap::{
    Config, MacAddress, Pin, Result,
    accessory::{
        AccessoryCategory, AccessoryInformation, adaptive_lightbulb::AdaptiveLightbulbAccessory,
    },
    characteristic::{CharacteristicCallbacks, HapCharacteristic},
    serde_json::json,
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
};

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("hap::lighting=debug"),
    )
    .init();

    let mut lightbulb = AdaptiveLightbulbAccessory::new(
        1,
        AccessoryInformation {
            name: "Acme Adaptive Light".into(),
            ..Default::default()
        },
    )?;

    // Here the application would tell the hardware.
    if let Some(temperature) = lightbulb.lightbulb.color_temperature.as_mut() {
        temperature.on_update(Some(|old: &i32, new: &i32| {
            if old != new {
                println!("colour temperature: {old} -> {new} mired");
            }
            Ok(())
        }));
    }

    // The schedule depends on the brightness, so report what the light has before following it. This example keeps no
    // state of its own and starts at 100 percent.
    if let Some(brightness) = lightbulb.lightbulb.brightness.as_mut() {
        brightness.publish_value(json!(100)).await?;
    }

    let directory = concat!("data/", env!("CARGO_CRATE_NAME"));
    let mut storage = FileStorage::new(directory).await?;
    let config = match storage.load_config().await {
        Ok(mut config) => {
            config.redetermine_local_ip();
            storage.save_config(&config).await?;
            config
        }
        Err(_) => {
            let config = Config {
                pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3])?,
                name: "Acme Adaptive Light".into(),
                device_id: MacAddress::from([10, 20, 30, 40, 50, 61]),
                category: AccessoryCategory::Lightbulb,
                ..Default::default()
            };
            storage.save_config(&config).await?;
            config
        }
    };
    lightbulb
        .persist_to(format!("{directory}/lighting"))
        .await?;
    println!("Setup URI: {}", config.setup_uri());

    let lighting = lightbulb.adaptive_lighting();
    let server = IpServer::new(config, storage).await?;
    let pointer = server.add_accessory(lightbulb).await?;
    tokio::spawn(lighting.run(pointer));

    server.run_handle().await
}
