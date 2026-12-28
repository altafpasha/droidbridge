pub mod error;
pub mod manager;
pub mod path;
pub mod transfer;
pub mod types;

pub use error::EngineError;
pub use manager::MtpManager;
pub use path::{VirtualPath, resolve_conflict_name, validate_segment};
pub use transfer::{SpeedTracker, TransferMachine};
pub use types::{
    ConflictPolicy, DeviceDetails, DeviceId, DeviceState, DeviceSummary, EntryKind, FileEntry,
    StorageSummary, TransferDirection, TransferRecord, TransferRequest, TransferState,
};

pub fn engine_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
