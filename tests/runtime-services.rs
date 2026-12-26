//! An accessory that keeps a list of services can gain and lose them while served (#126).

use hap::{
    Config, HapType,
    accessory::{AccessoryInformation, HapAccessory, lightbulb::LightbulbAccessory},
    server::{IpServer, Server},
    service::{
        HapService, accessory_information::AccessoryInformationService, outlet::OutletService,
    },
    storage::{FileStorage, Storage},
};

struct Strip {
    information: AccessoryInformationService,
    outlets: Vec<OutletService>,
}

impl HapAccessory for Strip {
    fn get_id(&self) -> u64 {
        1
    }

    fn set_id(&mut self, _: u64) {}

    fn get_service(&self, hap_type: HapType) -> Option<&dyn HapService> {
        self.get_services()
            .into_iter()
            .find(|s| s.get_type() == hap_type)
    }

    fn get_mut_service(&mut self, hap_type: HapType) -> Option<&mut dyn HapService> {
        self.get_mut_services()
            .into_iter()
            .find(|s| s.get_type() == hap_type)
    }

    fn get_services(&self) -> Vec<&dyn HapService> {
        let mut services: Vec<&dyn HapService> = vec![&self.information];
        services.extend(self.outlets.iter().map(|o| o as &dyn HapService));
        services
    }

    fn get_mut_services(&mut self) -> Vec<&mut dyn HapService> {
        let mut services: Vec<&mut dyn HapService> = vec![&mut self.information];
        services.extend(self.outlets.iter_mut().map(|o| o as &mut dyn HapService));
        services
    }

    fn add_service(&mut self, service: Box<dyn HapService>) -> std::io::Result<()> {
        // This strip takes outlets only: make one with the same ID.
        self.outlets.push(OutletService::new(service.get_id(), 1));
        Ok(())
    }

    fn remove_service(&mut self, iid: u64) -> std::io::Result<()> {
        self.outlets.retain(|outlet| outlet.get_id() != iid);
        Ok(())
    }
}

impl serde::Serialize for Strip {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.get_services().serialize(serializer)
    }
}

#[tokio::test]
async fn services_are_added_and_removed_with_a_new_configuration_number() {
    let dir = std::env::temp_dir().join(format!("hap-services-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = Config {
        host: "127.0.0.1".parse().unwrap(),
        port: 0,
        ..Default::default()
    };
    let server = IpServer::new(config, FileStorage::new(&dir).await.unwrap())
        .await
        .unwrap();
    let strip = Strip {
        information: AccessoryInformation::default().to_service(1, 1).unwrap(),
        outlets: Vec::new(),
    };
    let strip = server.add_accessory(strip).await.unwrap();
    let number = async || server.config_pointer().lock().await.configuration_number;
    let services = async || strip.lock().await.get_services().len();
    let before = number().await;

    server
        .add_service(&strip, Box::new(OutletService::new(20, 1)))
        .await
        .unwrap();
    assert_eq!((services().await, number().await), (2, before + 1));

    let taken = server
        .add_service(&strip, Box::new(OutletService::new(20, 1)))
        .await;
    assert_eq!(taken.unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);

    server.remove_service(&strip, 20).await.unwrap();
    assert_eq!((services().await, number().await), (1, before + 2));
    let saved = FileStorage::new(&dir)
        .await
        .unwrap()
        .load_config()
        .await
        .unwrap();
    assert_eq!(saved.configuration_number, before + 2);

    // An accessory with fixed services refuses.
    let bulb = LightbulbAccessory::new(2, AccessoryInformation::default()).unwrap();
    let bulb = server.add_accessory(bulb).await.unwrap();
    let refused = server
        .add_service(&bulb, Box::new(OutletService::new(40, 2)))
        .await;
    assert_eq!(refused.unwrap_err().kind(), std::io::ErrorKind::Unsupported);
    std::fs::remove_dir_all(&dir).ok();
}
