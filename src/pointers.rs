//! Names for the shared pointers that appear in the public interface. Each is an `Arc` around a lock that can be held
//! across an `await`, also in a spawned task.

/// An accessory on a server, as [`Server::add_accessory`](crate::server::Server::add_accessory) returns it.
pub type Accessory = crate::pointer::Accessory;
/// A server's configuration.
pub type Config = crate::pointer::Config;
/// What a characteristic is given to report its changes with.
pub type EventEmitter = crate::pointer::EventEmitter;
/// A server's storage.
pub type Storage = crate::pointer::Storage;
