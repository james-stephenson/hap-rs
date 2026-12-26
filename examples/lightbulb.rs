use hap::{
    Config, MacAddress, Pin, Result,
    accessory::{AccessoryCategory, AccessoryInformation, lightbulb::LightbulbAccessory},
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
};

#[tokio::main]
async fn main() -> Result<()> {
    let lightbulb = LightbulbAccessory::new(
        1,
        AccessoryInformation {
            name: "Acme Lightbulb".into(),
            ..Default::default()
        },
    )?;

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

    // Show this as a QR code to pair without typing the code: `qrencode -t ansiutf8 '<uri>'`.
    println!("Setup URI: {}", config.setup_uri());

    let server = IpServer::new(config, storage).await?;
    server.add_accessory(lightbulb).await?;

    let handle = server.run_handle();

    std::env::set_var("RUST_LOG", "hap=debug");
    env_logger::init();

    handle.await
}
