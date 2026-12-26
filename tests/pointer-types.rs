//! An application can name the pointer types of the public interface, and hold them in spawned tasks (#124).

use std::time::Duration;

use hap::{
    Config,
    accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
    pointers,
    server::{IpServer, Server},
    storage::FileStorage,
};

/// What an application might keep: each pointer the server hands out.
struct Handles {
    accessory: pointers::Accessory,
    config: pointers::Config,
    storage: pointers::Storage,
}

/// The type a custom characteristic is handed.
#[allow(dead_code)]
fn takes(_: Option<pointers::EventEmitter>) {}

#[tokio::test(flavor = "multi_thread")]
async fn a_spawned_task_can_hold_an_accessory_across_an_await() {
    let dir = std::env::temp_dir().join(format!("hap-pointers-{}", std::process::id()));
    let config = Config {
        host: "127.0.0.1".parse().unwrap(),
        port: 0,
        ..Default::default()
    };
    let server = IpServer::new(config, FileStorage::new(&dir).await.unwrap())
        .await
        .unwrap();
    let bulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
    let handles = Handles {
        accessory: server.add_accessory(bulb).await.unwrap(),
        config: server.config_pointer(),
        storage: server.storage_pointer(),
    };

    let id = tokio::spawn(async move {
        let accessory = handles.accessory.lock().await;
        let config = handles.config.lock().await;
        let _storage = handles.storage.lock().await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(config.port, 0);
        accessory.get_id()
    })
    .await
    .unwrap();

    assert_eq!(id, 1);
    std::fs::remove_dir_all(dir).ok();
}
