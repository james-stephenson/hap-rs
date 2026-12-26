use async_trait::async_trait;
use futures::future::BoxFuture;

use crate::service::HapService;
use crate::{Result, accessory::HapAccessory, pointer};
pub use ip::IpServer;

mod ip;

/// [`Server`](Server) is implemented by the transport methods this crate supports. Currently, that's just
/// [`IpServer`](IpServer).
#[async_trait]
pub trait Server {
    /// Returns a [`BoxFuture`](BoxFuture) run handle to the server that can be passed to an executor.
    fn run_handle(&self) -> BoxFuture<'_, Result<()>>;
    /// Stops the server: withdraws its mDNS announcement, closes its connections and makes the running
    /// [`run_handle`](Self::run_handle) return. A server that is not running is left as it is. Call `run_handle` again
    /// to serve again.
    fn stop(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    /// Returns a pointer to the [`Config`](crate::Config) of the server.
    fn config_pointer(&self) -> pointer::Config;
    /// Returns a pointer to the [`Storage`](crate::storage::Storage) of the server.
    fn storage_pointer(&self) -> pointer::Storage;
    /// Adds an accessory to the server and returns a pointer to it.
    async fn add_accessory<A: HapAccessory + 'static>(
        &self,
        accessory: A,
    ) -> Result<pointer::Accessory>;
    /// Takes a pointer to an accessory and removes it from the server.
    async fn remove_accessory(&self, accessory: &pointer::Accessory) -> Result<()>;
    /// Adds a service to an accessory that allows it, and tells controllers to read the accessory again. The service's
    /// instance IDs must be new to the accessory, and its characteristics made with the accessory's ID.
    async fn add_service(
        &self,
        _accessory: &pointer::Accessory,
        _service: Box<dyn HapService>,
    ) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    /// Removes a service from an accessory that allows it, and tells controllers.
    async fn remove_service(
        &self,
        _accessory: &pointer::Accessory,
        _iid: u64,
    ) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    // /// Every accessory must support a manufacturer-defined mechanism to restore itself to a “factory reset” state
    // where /// all pairing information is erased and restored to factory default settings. This method is doing
    // just that. async fn factory_reset(&mut self) -> Result<()>;
}
