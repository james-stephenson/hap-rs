use async_trait::async_trait;
use futures::{
    future::{BoxFuture, FutureExt},
    lock::Mutex,
};
use log::{error, info};
use std::sync::Arc;

use crate::{
    BonjourStatusFlag, Result,
    accessory::HapAccessory,
    config::Config,
    event::{Event, EventEmitter},
    pointer,
    server::Server,
    service::HapService,
    storage::{Storage, accessory_database::AccessoryDatabase},
    transport::{http::server::Server as HttpServer, mdns::MdnsResponder},
};

/// HAP Server via TCP/IP.
#[derive(Clone)]
pub struct IpServer {
    config: pointer::Config,
    storage: pointer::Storage,
    accessory_database: pointer::AccessoryDatabase,
    http_server: HttpServer,
    mdns_responder: pointer::MdnsResponder,
    aid_cache: Arc<Mutex<Vec<u64>>>,
}

impl IpServer {
    /// Raises the configuration number after a change inside an accessory, so that controllers read it again.
    async fn configuration_changed(&self) -> Result<()> {
        let mut config = self.config.lock().await;
        config.configuration_number += 1;
        self.storage.lock().await.save_config(&config).await?;
        // Unlocked before announcing, which reads the configuration.
        drop(config);
        self.mdns_responder.lock().await.refresh().await;
        Ok(())
    }

    /// Creates a new [`IpServer`](IpServer).
    ///
    /// # Examples
    /// ```no_run
    /// use tokio;
    ///
    /// use hap::{
    ///     Config,
    ///     MacAddress,
    ///     Pin,
    ///     Result,
    ///     accessory::{AccessoryCategory, AccessoryInformation, lightbulb::LightbulbAccessory},
    ///     server::{IpServer, Server},
    ///     storage::{FileStorage, Storage},
    /// };
    ///
    /// #[tokio::main]
    /// async fn main() -> Result<()> {
    ///     let lightbulb = LightbulbAccessory::new(1, AccessoryInformation {
    ///         name: "Acme Lightbulb".into(),
    ///         ..Default::default()
    ///     })?;
    ///
    ///     let mut storage = FileStorage::current_dir().await?;
    ///
    ///     let config = match storage.load_config().await {
    ///         Ok(mut config) => {
    ///             config.redetermine_local_ip();
    ///             storage.save_config(&config).await?;
    ///             config
    ///         },
    ///         Err(_) => {
    ///             let config = Config {
    ///                 pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3])?,
    ///                 name: "Acme Lightbulb".into(),
    ///                 device_id: MacAddress::from([10, 20, 30, 40, 50, 60]),
    ///                 category: AccessoryCategory::Lightbulb,
    ///                 ..Default::default()
    ///             };
    ///             storage.save_config(&config).await?;
    ///             config
    ///         },
    ///     };
    ///
    ///     let mut server = IpServer::new(config, storage).await?;
    ///     server.add_accessory(lightbulb).await?;
    ///
    ///     let handle = server.run_handle();
    ///
    ///     std::env::set_var("RUST_LOG", "hap=info");
    ///     env_logger::init();
    ///
    ///     handle.await
    /// }
    /// ```
    pub async fn new<S: Storage + Send + Sync + 'static>(
        config: Config,
        storage: S,
    ) -> Result<Self> {
        let config = Arc::new(Mutex::new(config));
        let storage: pointer::Storage = Arc::new(Mutex::new(Box::new(storage)));

        let config_ = config.clone();
        let storage_ = storage.clone();
        let mut event_emitter = EventEmitter::new();

        let mut s = storage_.lock().await;
        if s.count_pairings().await? > 0 {
            info!("1 or more controllers paired; setting Bonjour status flag to `Zero`");

            let mut c = config_.lock().await;
            c.status_flag = BonjourStatusFlag::Zero;

            s.save_config(&c).await?;
        } else {
            info!("0 controllers paired; setting Bonjour status flag to `Not Paired`");

            let mut c = config_.lock().await;
            c.status_flag = BonjourStatusFlag::NotPaired;

            s.save_config(&c).await?;
        }
        drop(s);

        let mdns_responder = Arc::new(Mutex::new(MdnsResponder::new(config.clone()).await));
        let mdns_responder_ = mdns_responder.clone();

        event_emitter.add_listener(Box::new(move |event| {
            let config_ = config_.clone();
            let storage_ = storage_.clone();
            let mdns_responder_ = mdns_responder_.clone();
            async move {
                match *event {
                    Event::ControllerPaired { id } => {
                        info!("controller {} paired", id);

                        let pairing_count = storage_.lock().await.count_pairings().await;
                        if let Ok(count) = pairing_count {
                            if count > 0 {
                                info!("1 or more controllers paired; setting Bonjour status flag to `Zero`");

                                let mut c = config_.lock().await;
                                c.status_flag = BonjourStatusFlag::Zero;

                                storage_
                                    .lock()
                                    .await
                                    .save_config(&c)
                                    .await
                                    .map_err(|e| error!("error saving the config: {:?}", e))
                                    .ok();

                                drop(c);

                                mdns_responder_.lock().await.update_records().await;
                            }
                        }
                    },
                    Event::ControllerUnpaired { id } => {
                        info!("controller {} unpaired", id);

                        let pairing_count = storage_.lock().await.count_pairings().await;
                        // TODO - `pairing_count` is an Err
                        if let Ok(count) = pairing_count {
                            if count == 0 {
                                info!("0 controllers paired; setting Bonjour status flag to `Not Paired`");

                                let mut c = config_.lock().await;
                                c.status_flag = BonjourStatusFlag::NotPaired;

                                storage_
                                    .lock()
                                    .await
                                    .save_config(&c)
                                    .await
                                    .map_err(|e| error!("error saving the config: {:?}", e))
                                    .ok();

                                drop(c);

                                mdns_responder_.lock().await.update_records().await;
                            }
                        }
                    },
                    _ => {},
                }
            }
            .boxed()
        }));

        let event_emitter = Arc::new(Mutex::new(event_emitter));
        let accessory_database =
            Arc::new(Mutex::new(AccessoryDatabase::new(event_emitter.clone())));

        let http_server = HttpServer::new(
            config.clone(),
            storage.clone(),
            accessory_database.clone(),
            event_emitter,
            mdns_responder.clone(),
        );

        let mut storage_lock = storage.lock().await;
        let aid_cache = Arc::new(Mutex::new(match storage_lock.load_aid_cache().await {
            Ok(aid_cache) => aid_cache,
            Err(_) => {
                storage_lock.delete_aid_cache().await.ok();
                let aid_cache = Vec::new();
                storage_lock.save_aid_cache(&aid_cache).await?;
                aid_cache
            }
        }));
        drop(storage_lock);

        let server = IpServer {
            config,
            storage,
            accessory_database,
            http_server,
            mdns_responder,
            aid_cache,
        };

        Ok(server)
    }
}

#[async_trait]
impl Server for IpServer {
    fn run_handle(&self) -> BoxFuture<'_, Result<()>> {
        self.http_server.run_handle()
    }

    fn stop(&self) -> BoxFuture<'_, Result<()>> {
        async move {
            self.mdns_responder.lock().await.stop_announcing();
            self.http_server.stop();
            Ok(())
        }
        .boxed()
    }

    fn config_pointer(&self) -> pointer::Config {
        self.config.clone()
    }

    fn storage_pointer(&self) -> pointer::Storage {
        self.storage.clone()
    }

    async fn add_accessory<A: HapAccessory + 'static>(
        &self,
        accessory: A,
    ) -> Result<pointer::Accessory> {
        let aid = accessory.get_id();

        let accessory = self
            .accessory_database
            .lock()
            .await
            .add_accessory(Box::new(accessory))?;

        let mut aid_cache = self.aid_cache.lock().await;
        if !aid_cache.contains(&aid) {
            aid_cache.push(aid);
            self.storage.lock().await.save_aid_cache(&aid_cache).await?;

            let mut config = self.config.lock().await;
            config.configuration_number += 1;
            self.storage.lock().await.save_config(&config).await?;
            // Unlocked before announcing, which reads the configuration.
            drop(config);
            self.mdns_responder.lock().await.refresh().await;
        }

        Ok(accessory)
    }

    async fn add_service(
        &self,
        accessory: &pointer::Accessory,
        service: Box<dyn HapService>,
    ) -> std::io::Result<()> {
        let database = self.accessory_database.lock().await;
        let mut accessory = accessory.lock().await;

        let mut new_ids = vec![service.get_id()];
        new_ids.extend(service.get_characteristics().iter().map(|c| c.get_id()));
        let taken = accessory.get_services().iter().any(|existing| {
            new_ids.contains(&existing.get_id())
                || existing
                    .get_characteristics()
                    .iter()
                    .any(|c| new_ids.contains(&c.get_id()))
        });
        if taken {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "an instance ID is already in use",
            ));
        }
        accessory.add_service(service)?;
        database.attach_events(&mut **accessory);
        drop(accessory);
        drop(database);

        self.configuration_changed()
            .await
            .map_err(std::io::Error::other)
    }

    async fn remove_service(
        &self,
        accessory: &pointer::Accessory,
        iid: u64,
    ) -> std::io::Result<()> {
        accessory.lock().await.remove_service(iid)?;
        self.configuration_changed()
            .await
            .map_err(std::io::Error::other)
    }

    async fn remove_accessory(&self, accessory: &pointer::Accessory) -> Result<()> {
        let aid = accessory.lock().await.get_id();

        self.accessory_database
            .lock()
            .await
            .remove_accessory(&accessory)
            .await?;

        let mut aid_cache = self.aid_cache.lock().await;
        if aid_cache.contains(&aid) {
            aid_cache.retain(|id| *id != aid);
            self.storage.lock().await.save_aid_cache(&aid_cache).await?;

            let mut config = self.config.lock().await;
            config.configuration_number += 1;
            self.storage.lock().await.save_config(&config).await?;
            drop(config);
            self.mdns_responder.lock().await.refresh().await;
        }

        Ok(())
    }

    // async fn factory_reset(&mut self) -> Result<()> {
    //     unimplemented!();

    //     Ok(())
    // }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{TcpListener, TcpStream},
        time::Duration,
    };

    use super::*;
    use crate::storage::FileStorage;

    /// Waits until the server has the expected number of listeners.
    async fn listeners(server: &IpServer, expected: usize) {
        for _ in 0..50 {
            if server.http_server.listener_count().await == expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(server.http_server.listener_count().await, expected);
    }

    /// A closed connection leaves no listener behind (#28).
    #[test]
    fn closed_connections_remove_their_listeners() {
        // The runtime is leaked, so that the server keeps running until the test ends.
        let runtime = Box::leak(Box::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap(),
        ));
        runtime.block_on(async {
            let dir = std::env::temp_dir().join(format!("hap-listeners-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let port = TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            let config = Config {
                host: "127.0.0.1".parse().unwrap(),
                port,
                ..Default::default()
            };
            let storage = FileStorage::new(&dir).await.unwrap();
            let server = IpServer::new(config, storage).await.unwrap();
            let serving = server.clone();
            tokio::spawn(async move { serving.run_handle().await.unwrap() });
            tokio::time::sleep(Duration::from_millis(500)).await;
            let before = server.http_server.listener_count().await;

            let connections: Vec<_> = (0..5)
                .map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap())
                .collect();
            listeners(&server, before + 5).await;
            drop(connections);
            listeners(&server, before).await;
        });
    }
}
