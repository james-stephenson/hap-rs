use libmdns::{Responder, Service};
use log::debug;

use crate::{config::announced_addresses, pointer};

/// An mDNS Responder. Used to announce the Accessory's name and HAP TXT records to potential controllers.
pub struct MdnsResponder {
    config: pointer::Config,
    // Declared before the responder, so that it is dropped first: it says goodbye through the responder.
    service: Option<Service>,
    responder: Responder,
}

impl MdnsResponder {
    /// Creates a new mDNS Responder.
    ///
    /// It runs on a thread of its own. On the application's runtime its task could be dropped before the responder,
    /// and `libmdns` panics when it then tries to say goodbye.
    pub async fn new(config: pointer::Config) -> Self {
        let host = config.lock().await.host;
        let responder = Responder::new_with_ip_list(announced_addresses(host))
            .expect("creating mDNS responder");

        MdnsResponder {
            config,
            service: None,
            responder,
        }
    }

    /// Withdraws the announcement. `update_records` announces again.
    pub fn stop_announcing(&mut self) {
        self.service = None;
    }

    /// Announces the current records again, unless nothing is being announced.
    pub async fn refresh(&mut self) {
        if self.service.is_some() {
            self.update_records().await;
        }
    }

    /// Derives new mDNS TXT records from the server's `Config`.
    pub async fn update_records(&mut self) {
        debug!("attempting to set mDNS records");

        self.service = None;

        let c = self.config.lock().await;

        let name = c.name.clone();
        let port = c.port;
        let tr = c.txt_records();

        drop(c);

        self.service = Some(self.responder.register(
            "_hap._tcp".into(),
            &name,
            port,
            &[
                &tr[0], &tr[1], &tr[2], &tr[3], &tr[4], &tr[5], &tr[6], &tr[7],
            ],
        ));

        debug!("setting mDNS records: {:?}", &tr);
    }
}
