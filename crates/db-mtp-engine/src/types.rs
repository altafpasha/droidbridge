use mtp_rs::{
    DateTime, FilesystemType, MtpDeviceInfo, ObjectInfo, StorageInfo, StorageType, UsbSpeed,
    UtcOffset,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn from_mtp_info(info: &MtpDeviceInfo) -> Self {
        if let Some(serial) = info
            .serial_number
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Self(serial.to_string())
        } else {
            Self(format!(
                "usb:{:04x}:{:04x}:{:016x}",
                info.vendor_id, info.product_id, info.location_id
            ))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceState {
    Available,
    Connecting,
    Ready,
    LockedOrNoStorage,
    ExclusiveAccess,
    Disconnected,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial_number: Option<String>,
    pub vendor_id: u16,
    pub product_id: u16,
    pub location_id: u64,
    pub usb_speed: Option<String>,
    pub state: DeviceState,
    pub status_message: Option<String>,
}

impl DeviceSummary {
    pub fn from_mtp_info(
        info: &MtpDeviceInfo,
        state: DeviceState,
        status_message: Option<String>,
    ) -> Self {
        let id = DeviceId::from_mtp_info(info).0;
        let name = match (
            info.manufacturer
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            info.product
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        ) {
            (Some(m), Some(p)) if p.to_lowercase().starts_with(&m.to_lowercase()) => p.to_string(),
            (Some(m), Some(p)) => format!("{m} {p}"),
            (None, Some(p)) => p.to_string(),
            (Some(m), None) => format!("{m} Android Device"),
            (None, None) => format!(
                "Android USB Device ({:04x}:{:04x})",
                info.vendor_id, info.product_id
            ),
        };
        let usb_speed = info.speed.map(format_usb_speed);
        Self {
            id,
            name,
            manufacturer: info.manufacturer.clone(),
            model: info.product.clone(),
            serial_number: info.serial_number.clone(),
            vendor_id: info.vendor_id,
            product_id: info.product_id,
            location_id: info.location_id,
            usb_speed,
            state,
            status_message,
        }
    }
}

fn format_usb_speed(speed: UsbSpeed) -> String {
    format!("{speed:?}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageSummary {
    pub storage_key: String,
    pub storage_id: u32,
    pub description: String,
    pub volume_identifier: String,
    pub total_capacity: u64,
    pub free_space: u64,
    pub is_writable: bool,
    pub storage_type: String,
    pub filesystem_type: String,
}

impl StorageSummary {
    pub fn from_mtp(info: &StorageInfo) -> Self {
        let id = info.id.0 as u32;
        let storage_key = format!("{id:08x}");
        let description = if info.description.trim().is_empty() {
            match info.storage_type {
                StorageType::RemovableRam | StorageType::RemovableRom => "SD Card".to_string(),
                _ => "Internal Storage".to_string(),
            }
        } else {
            info.description.clone()
        };
        Self {
            storage_key,
            storage_id: id,
            description,
            volume_identifier: info.volume_identifier.clone(),
            total_capacity: info.total_capacity,
            free_space: info.free_space,
            is_writable: info.is_writable,
            storage_type: match info.storage_type {
                StorageType::FixedRam => "fixed_ram",
                StorageType::RemovableRam => "removable_ram",
                StorageType::FixedRom => "fixed_rom",
                StorageType::RemovableRom => "removable_rom",
                StorageType::Undefined => "undefined",
                _ => "other",
            }
            .to_string(),
            filesystem_type: match info.filesystem_type {
                FilesystemType::Flat => "flat",
                FilesystemType::Hierarchical => "hierarchical",
                FilesystemType::Dcf => "dcf",
                FilesystemType::Undefined => "undefined",
                _ => "other",
            }
            .to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceDetails {
    pub device: DeviceSummary,
    pub storages: Vec<StorageSummary>,
    pub can_upload: bool,
    pub can_delete: bool,
    pub can_rename: bool,
    pub can_create_folder: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub storage_key: String,
    pub name: String,
    pub kind: EntryKind,
    pub size: u64,
    pub modified_unix_ms: Option<i64>,
    pub created_unix_ms: Option<i64>,
    pub format_code: u16,
    pub mime_hint: Option<String>,
}

impl FileEntry {
    pub fn from_mtp(storage_key: &str, canonical_path: String, obj: &ObjectInfo) -> Self {
        let kind = if obj.is_folder() {
            EntryKind::Directory
        } else {
            EntryKind::File
        };
        let mime_hint = if obj.is_folder() {
            Some("inode/directory".to_string())
        } else if obj.format.is_image() {
            Some("image".to_string())
        } else if obj.format.is_video() {
            Some("video".to_string())
        } else if obj.format.is_audio() {
            Some("audio".to_string())
        } else {
            None
        };
        Self {
            path: canonical_path,
            storage_key: storage_key.to_string(),
            name: obj.filename.clone(),
            kind,
            size: if obj.is_folder() { 0 } else { obj.size },
            modified_unix_ms: datetime_to_unix_ms(obj.modified),
            created_unix_ms: datetime_to_unix_ms(obj.created),
            format_code: obj.format.code(),
            mime_hint,
        }
    }
}

fn datetime_to_unix_ms(dt: Option<DateTime>) -> Option<i64> {
    let dt = dt?;
    let secs = dt
        .to_unix_seconds()
        .or_else(|| dt.to_unix_seconds_with_fallback(UtcOffset::UTC))?;
    secs.checked_mul(1000)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    #[default]
    Download,
    Upload,
    DeviceToDevice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    #[default]
    Rename,
    Fail,
    Skip,
    Overwrite,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferRequest {
    pub device_id: String,
    #[serde(default)]
    pub source_device_id: Option<String>,
    pub direction: TransferDirection,
    pub local_path: String,
    pub remote_path: String,
    #[serde(default)]
    pub source_remote_path: Option<String>,
    #[serde(default)]
    pub conflict_policy: ConflictPolicy,
    #[serde(default)]
    pub cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferRecord {
    pub id: String,
    pub device_id: String,
    pub direction: TransferDirection,
    pub local_path: String,
    pub remote_path: String,
    pub filename: String,
    #[serde(default)]
    pub source_label: String,
    #[serde(default)]
    pub destination_label: String,
    #[serde(default)]
    pub cut: bool,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub source_deleted: bool,
    #[serde(default)]
    pub warning: Option<String>,
    pub bytes_transferred: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub state: TransferState,
    pub error: Option<String>,
    pub created_unix_ms: i64,
    pub finished_unix_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case")]
pub enum TransferEndpoint {
    Local { path: String },
    Android { device_id: String, path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasteRequest {
    pub items: Vec<TransferEndpoint>,
    pub destination: TransferEndpoint,
    #[serde(default)]
    pub cut: bool,
    #[serde(default)]
    pub conflict_policy: ConflictPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictProbeItem {
    pub name: String,
    pub source_is_dir: bool,
    pub destination_exists: bool,
    pub destination_is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasteResult {
    pub transfers: Vec<TransferRecord>,
    pub created_dirs: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
}
