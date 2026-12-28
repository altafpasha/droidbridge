use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Name,
    Size,
    Modified,
}

impl SortBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Size => "Size",
            Self::Modified => "Date modified",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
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
    pub state: String,
    pub status_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DeviceDetails {
    pub device: DeviceSummary,
    pub storages: Vec<StorageSummary>,
    pub can_upload: bool,
    pub can_delete: bool,
    pub can_rename: bool,
    pub can_create_folder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub storage_key: String,
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub modified_unix_ms: Option<i64>,
    pub created_unix_ms: Option<i64>,
    pub format_code: u16,
    pub mime_hint: Option<String>,
}

impl FileEntry {
    pub fn is_dir(&self) -> bool {
        self.kind == "directory"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TransferItem {
    pub id: String,
    pub device_id: String,
    pub direction: String,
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
    pub state: String,
    pub error: Option<String>,
}

impl TransferItem {
    pub fn is_active(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "running")
    }

    pub fn is_retryable(&self) -> bool {
        matches!(self.state.as_str(), "failed" | "cancelled")
    }

    pub fn direction_label(&self) -> &'static str {
        let verb = if self.cut { "Move" } else { "Copy" };
        match (self.direction.as_str(), self.cut) {
            ("download", true) => "Android → Mac (Move)",
            ("download", false) => "Android → Mac",
            ("upload", true) => "Mac → Android (Move)",
            ("upload", false) => "Mac → Android",
            ("device_to_device", true) => "Android → Android (Move)",
            ("device_to_device", false) => "Android → Android",
            _ => verb,
        }
    }

    pub fn fraction(&self) -> f32 {
        match self.state.as_str() {
            "completed" => 1.0,
            _ => match self.total_bytes {
                Some(t) if t > 0 => (self.bytes_transferred as f32 / t as f32).clamp(0.0, 1.0),
                _ => 0.0,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ConflictProbe {
    pub name: String,
    pub source_is_dir: bool,
    pub destination_exists: bool,
    pub destination_is_dir: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PasteReply {
    #[serde(default)]
    pub transfers: Vec<TransferItem>,
    #[serde(default)]
    pub created_dirs: usize,
    #[serde(default)]
    pub skipped: usize,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AppOptions {
    pub default_download_dir: Option<String>,
    pub conflict_policy: String,
    pub preserve_timestamps: bool,
    pub auto_connect: bool,
    pub show_hidden_files: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ServiceSnapshot {
    pub devices: Vec<DeviceSummary>,
    pub transfers: Vec<TransferItem>,
    pub options: AppOptions,
    pub default_download_dir: String,
}

impl ServiceSnapshot {
    pub fn parse(v: Value) -> Result<Self, String> {
        let devices: Vec<DeviceSummary> = serde_json::from_value(v["devices"].clone())
            .map_err(|e| format!("Invalid devices payload: {e}"))?;
        let transfers: Vec<TransferItem> = serde_json::from_value(v["transfers"].clone())
            .map_err(|e| format!("Invalid transfers payload: {e}"))?;
        let options: AppOptions = serde_json::from_value(v["options"].clone())
            .map_err(|e| format!("Invalid options payload: {e}"))?;
        let default_download_dir = v["default_download_dir"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        Ok(Self {
            devices,
            transfers,
            options,
            default_download_dir,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breadcrumb {
    pub label: String,
    pub path: String,
}

pub fn breadcrumbs(storage: &StorageSummary, current_path: &str) -> Vec<Breadcrumb> {
    let mut crumbs = vec![Breadcrumb {
        label: storage.description.clone(),
        path: storage.storage_key.clone(),
    }];
    let trimmed = current_path.trim_matches('/');
    let mut parts = trimmed.split('/').filter(|s| !s.is_empty());
    let Some(root_key) = parts.next() else {
        return crumbs;
    };
    let mut acc = root_key.to_string();
    for seg in parts {
        acc.push('/');
        acc.push_str(seg);
        crumbs.push(Breadcrumb {
            label: seg.to_string(),
            path: acc.clone(),
        });
    }
    crumbs
}

pub fn sort_and_filter(
    entries: &[FileEntry],
    query: &str,
    sort_by: SortBy,
    ascending: bool,
) -> Vec<FileEntry> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<FileEntry> = entries
        .iter()
        .filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q))
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        let dir_cmp = b.is_dir().cmp(&a.is_dir());
        if dir_cmp != std::cmp::Ordering::Equal {
            return dir_cmp;
        }
        let ord = match sort_by {
            SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Modified => a
                .modified_unix_ms
                .unwrap_or(0)
                .cmp(&b.modified_unix_ms.unwrap_or(0)),
        };
        let ord = if ascending { ord } else { ord.reverse() };
        ord.then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub fn bytes(n: u64) -> String {
    let mut value = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if value < 1024.0 || unit == "TB" {
            return if unit == "B" {
                format!("{n} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.0;
    }
    format!("{n} B")
}

pub fn format_timestamp_ms(ms: Option<i64>) -> String {
    let Some(ms) = ms.filter(|&m| m > 0) else {
        return "—".to_string();
    };
    let secs = ms / 1000;
    // Civil date/time from unix seconds (UTC display when device omitted offset)
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}")
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_storage_and_nested_breadcrumbs() {
        let storage = StorageSummary {
            storage_key: "00010001".into(),
            storage_id: 0x00010001,
            description: "Internal shared storage".into(),
            volume_identifier: "".into(),
            total_capacity: 1000,
            free_space: 500,
            is_writable: true,
            storage_type: "fixed_ram".into(),
            filesystem_type: "hierarchical".into(),
        };
        let crumbs = breadcrumbs(&storage, "00010001/DCIM/Camera");
        assert_eq!(crumbs.len(), 3);
        assert_eq!(crumbs[0].label, "Internal shared storage");
        assert_eq!(crumbs[0].path, "00010001");
        assert_eq!(crumbs[2].label, "Camera");
        assert_eq!(crumbs[2].path, "00010001/DCIM/Camera");
    }

    #[test]
    fn formats_bytes_and_timestamps() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(format_timestamp_ms(None), "—");
        assert_eq!(
            format_timestamp_ms(Some(1_700_000_000_000)),
            "2023-11-14 22:13"
        );
    }
}
