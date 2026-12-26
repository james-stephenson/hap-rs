mod file_storage;
#[allow(clippy::module_inception)] // the trait lives in the module of the same name
mod storage;

pub(crate) mod accessory_database;

pub use self::{file_storage::FileStorage, storage::Storage};
