//! Changing the accessories raises the configuration number and keeps it (#147).

use hap::{
    Config,
    accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
};

#[tokio::test]
async fn adding_and_removing_accessories_is_saved() {
    let dir = std::env::temp_dir().join(format!("hap-config-number-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = Config {
        host: "127.0.0.1".parse().unwrap(),
        port: 0,
        ..Default::default()
    };
    let bulb = |id| LightbulbAccessory::new(id, AccessoryInformation::default()).unwrap();
    let saved = async || {
        let storage = FileStorage::new(&dir).await.unwrap();
        storage.load_config().await.unwrap().configuration_number
    };

    let storage = FileStorage::new(&dir).await.unwrap();
    let server = IpServer::new(config, storage).await.unwrap();
    server.add_accessory(bulb(1)).await.unwrap();
    let second = server.add_accessory(bulb(2)).await.unwrap();
    let with_two = saved().await;

    server.remove_accessory(&second).await.unwrap();
    assert_eq!(saved().await, with_two + 1);
    server.add_accessory(bulb(2)).await.unwrap();
    assert_eq!(saved().await, with_two + 2);

    // The same accessories after a restart are no change.
    let storage = FileStorage::new(&dir).await.unwrap();
    let config = storage.load_config().await.unwrap();
    let restarted = IpServer::new(config, storage).await.unwrap();
    restarted.add_accessory(bulb(1)).await.unwrap();
    restarted.add_accessory(bulb(2)).await.unwrap();
    assert_eq!(saved().await, with_two + 2);
    std::fs::remove_dir_all(&dir).ok();
}
