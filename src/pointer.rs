//! The shared pointers that appear in the public interface. Each is an `Arc` around a lock that can be held across an
//! `await`, also in a spawned task.

use futures::lock::Mutex;
use std::sync::{Arc, RwLock};
use uuid::Uuid;

use crate::{accessory, event, storage};

pub(crate) type ControllerId = Arc<RwLock<Option<Uuid>>>;

/// What a characteristic is given to report its changes with.
pub type EventEmitter = Arc<Mutex<event::EventEmitter>>;

pub(crate) type EventSubscriptions = Arc<Mutex<Vec<(u64, u64)>>>;

pub(crate) type AccessoryDatabase = Arc<Mutex<storage::accessory_database::AccessoryDatabase>>;

/// An accessory on a server, as [`Server::add_accessory`](crate::server::Server::add_accessory) returns it.
pub type Accessory = Arc<Mutex<Box<dyn accessory::HapAccessory>>>;

/// A server's storage.
pub type Storage = Arc<Mutex<Box<dyn storage::Storage>>>;

/// A server's configuration.
pub type Config = Arc<Mutex<crate::Config>>;

pub(crate) type MdnsResponder = Arc<Mutex<crate::transport::mdns::MdnsResponder>>;
