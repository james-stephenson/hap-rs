//! Removing an accessory returns, and the server goes on answering.

use std::time::Duration;

use hap::{
    Config,
    accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
    server::{IpServer, Server},
    storage::FileStorage,
};

#[test]
fn an_accessory_can_be_removed() {
    // The runtime is leaked: dropping one while a server exists aborts the process (#32).
    let runtime = Box::leak(Box::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap(),
    ));
    runtime.block_on(async {
        let dir = std::env::temp_dir().join(format!("hap-remove-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = FileStorage::new(&dir).await.unwrap();
        let server = IpServer::new(Config::default(), storage).await.unwrap();
        let bulb = |id| LightbulbAccessory::new(id, AccessoryInformation::default()).unwrap();
        server.add_accessory(bulb(1)).await.unwrap();
        let second = server.add_accessory(bulb(2)).await.unwrap();

        tokio::time::timeout(Duration::from_secs(5), server.remove_accessory(&second))
            .await
            .expect("remove_accessory did not return")
            .unwrap();
        // It is gone, and the accessory database is free again.
        assert!(
            server.remove_accessory(&second).await.is_err(),
            "the accessory was still listed"
        );
        server.add_accessory(bulb(3)).await.unwrap();
    });
}
