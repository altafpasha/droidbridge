use std::collections::HashMap;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use futures::StreamExt;
use mtp_rs::{
    AnswerWait, ByteRange, DEFAULT_CANCEL_TIMEOUT, DateTime, DeviceWatchBuilder, HotplugEvent,
    MtpDevice, MtpDeviceInfo, NewObjectInfo, ObjectHandle, ObjectInfo, Storage, UtcOffset,
    watch_devices,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufWriter};
use tokio::sync::{Mutex, RwLock};

use crate::error::{EngineError, ErrorClass};
use crate::path::{VirtualPath, resolve_conflict_name, validate_segment};
use crate::transfer::{SpeedTracker, TransferMachine};
use crate::types::{
    ConflictPolicy, DeviceDetails, DeviceId, DeviceState, DeviceSummary, EntryKind, FileEntry,
    StorageSummary, TransferDirection, TransferRecord, TransferRequest, TransferState,
};

const STREAM_CHUNK_BYTES: usize = 256 * 1024;

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone)]
struct OpenSession {
    device: MtpDevice,
    /// Path cache: (storage_id, canonical_lowercase_path) -> ObjectHandle
    handles: Arc<RwLock<HashMap<(u32, String), ObjectHandle>>>,
}

impl OpenSession {
    fn new(device: MtpDevice) -> Self {
        Self {
            device,
            handles: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    async fn clear_cache(&self) {
        self.handles.write().await.clear();
    }

    async fn cache_put(&self, storage_id: u32, canonical: &str, handle: ObjectHandle) {
        self.handles
            .write()
            .await
            .insert((storage_id, canonical.to_lowercase()), handle);
    }

    async fn cache_get(&self, storage_id: u32, canonical: &str) -> Option<ObjectHandle> {
        self.handles
            .read()
            .await
            .get(&(storage_id, canonical.to_lowercase()))
            .copied()
    }

    async fn cache_remove_prefix(&self, storage_id: u32, canonical_prefix: &str) {
        let prefix_lower = canonical_prefix.to_lowercase();
        let slash_prefix = format!("{prefix_lower}/");
        self.handles.write().await.retain(|(sid, path), _| {
            *sid != storage_id || (*path != prefix_lower && !path.starts_with(&slash_prefix))
        });
    }
}

struct DeviceSlot {
    summary: DeviceSummary,
    session: Option<OpenSession>,
}

pub(crate) struct ManagedTransfer {
    pub(crate) request: TransferRequest,
    pub(crate) machine: Mutex<TransferMachine>,
    pub(crate) cancel_flag: Arc<AtomicBool>,
}

impl ManagedTransfer {
    fn new(req: &TransferRequest, id: String, filename: String) -> Self {
        let mut machine = TransferMachine::new(
            id,
            req.device_id.clone(),
            req.direction,
            req.local_path.clone(),
            req.remote_path.clone(),
            filename,
            now_unix_ms(),
        );
        machine.set_cut(req.cut);
        if req.direction == TransferDirection::DeviceToDevice
            && let Some(src) = &req.source_remote_path
        {
            machine.set_labels(src.clone(), req.remote_path.clone());
        }
        Self {
            request: req.clone(),
            machine: Mutex::new(machine),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) async fn snapshot(&self) -> TransferRecord {
        self.machine.lock().await.record().clone()
    }
}

pub struct MtpManager {
    devices: RwLock<HashMap<String, DeviceSlot>>,
    pub(crate) transfers: RwLock<HashMap<String, Arc<ManagedTransfer>>>,
    transfer_order: RwLock<Vec<String>>,
    device_locks: RwLock<HashMap<String, Arc<tokio::sync::Semaphore>>>,
    next_transfer_id: AtomicU64,
    default_download_dir: RwLock<PathBuf>,
    hotplug_started: AtomicBool,
}

impl MtpManager {
    pub fn new(default_download_dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            devices: RwLock::new(HashMap::new()),
            transfers: RwLock::new(HashMap::new()),
            transfer_order: RwLock::new(Vec::new()),
            device_locks: RwLock::new(HashMap::new()),
            next_transfer_id: AtomicU64::new(1),
            default_download_dir: RwLock::new(default_download_dir),
            hotplug_started: AtomicBool::new(false),
        })
    }

    async fn device_semaphore(&self, device_id: &str) -> Arc<tokio::sync::Semaphore> {
        if let Some(sem) = self.device_locks.read().await.get(device_id).cloned() {
            return sem;
        }
        let mut map = self.device_locks.write().await;
        Arc::clone(
            map.entry(device_id.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(1))),
        )
    }

    pub async fn set_default_download_dir(&self, dir: PathBuf) {
        *self.default_download_dir.write().await = dir;
    }

    pub async fn default_download_dir(&self) -> PathBuf {
        self.default_download_dir.read().await.clone()
    }

    /// Starts USB hotplug watching in the background (idempotent).
    pub fn start_hotplug_watcher(self: &Arc<Self>) -> Result<(), EngineError> {
        if self.hotplug_started.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let mut watch = match watch_devices() {
            Ok(w) => w,
            Err(e) => {
                // Fallback builder if default fails
                DeviceWatchBuilder::new()
                    .watch()
                    .map_err(|_| EngineError::from_mtp(e))?
            }
        };
        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(event) = watch.next().await {
                match event {
                    HotplugEvent::Arrived(info) => {
                        mgr.upsert_discovered(&info).await;
                    }
                    HotplugEvent::Left(info) => {
                        let id = DeviceId::from_mtp_info(&info).0;
                        mgr.mark_disconnected(&id, "USB device unplugged.").await;
                    }
                }
            }
        });
        Ok(())
    }

    async fn upsert_discovered(&self, info: &MtpDeviceInfo) -> DeviceSummary {
        let id = DeviceId::from_mtp_info(info).0;
        let mut map = self.devices.write().await;
        match map.get_mut(&id) {
            Some(slot) => {
                let prev_state = slot.summary.state;
                let prev_msg = slot.summary.status_message.clone();
                let next_state = if prev_state == DeviceState::Disconnected {
                    DeviceState::Available
                } else {
                    prev_state
                };
                let next_msg = if prev_state == DeviceState::Disconnected {
                    None
                } else {
                    prev_msg
                };
                slot.summary = DeviceSummary::from_mtp_info(info, next_state, next_msg);
                slot.summary.clone()
            }
            None => {
                let summary = DeviceSummary::from_mtp_info(info, DeviceState::Available, None);
                map.insert(
                    id,
                    DeviceSlot {
                        summary: summary.clone(),
                        session: None,
                    },
                );
                summary
            }
        }
    }

    async fn mark_disconnected(&self, device_id: &str, message: &str) {
        {
            let mut map = self.devices.write().await;
            if let Some(slot) = map.get_mut(device_id) {
                slot.session = None;
                slot.summary.state = DeviceState::Disconnected;
                slot.summary.status_message = Some(message.to_string());
            }
        }
        // Cancel any queued/running transfers for the vanished device so UI does not hang.
        let ids = self.transfer_order.read().await.clone();
        let transfers = self.transfers.read().await;
        for tid in ids {
            if let Some(tx) = transfers.get(&tid) {
                let guard = tx.machine.lock().await;
                if guard.record().device_id == device_id
                    && matches!(
                        guard.state(),
                        TransferState::Queued | TransferState::Running
                    )
                {
                    tx.cancel_flag.store(true, Ordering::Release);
                }
            }
        }
    }

    /// Enumerates currently connected USB MTP devices (including virtual devices in tests).
    pub async fn refresh_devices(&self) -> Result<Vec<DeviceSummary>, EngineError> {
        let found = MtpDevice::list_devices().map_err(EngineError::from_mtp)?;
        let mut seen_ids = std::collections::HashSet::with_capacity(found.len());
        for info in &found {
            let s = self.upsert_discovered(info).await;
            seen_ids.insert(s.id);
        }
        let missing: Vec<String> = {
            let map = self.devices.read().await;
            map.keys()
                .filter(|id| !seen_ids.contains(*id))
                .cloned()
                .collect()
        };
        for id in missing {
            self.mark_disconnected(&id, "Device disconnected.").await;
        }
        Ok(self.list_devices().await)
    }

    pub async fn list_devices(&self) -> Vec<DeviceSummary> {
        let map = self.devices.read().await;
        let mut out: Vec<DeviceSummary> = map.values().map(|s| s.summary.clone()).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        out
    }

    pub async fn get_device(&self, device_id: &str) -> Result<DeviceSummary, EngineError> {
        self.devices
            .read()
            .await
            .get(device_id)
            .map(|s| s.summary.clone())
            .ok_or_else(|| {
                EngineError::new(
                    ErrorClass::NotFound,
                    format!("Device '{device_id}' not found."),
                )
            })
    }

    /// Connects to a device (or refreshes its active session) and enumerates storages.
    pub async fn connect(&self, device_id: &str) -> Result<DeviceDetails, EngineError> {
        let (location_id, existing_session) = {
            let mut map = self.devices.write().await;
            let slot = map.get_mut(device_id).ok_or_else(|| {
                EngineError::new(
                    ErrorClass::NotFound,
                    format!("Device '{device_id}' not found."),
                )
            })?;
            if slot.summary.state == DeviceState::Disconnected {
                // Re-scan once before giving up in case hotplug hasn't arrived yet.
                drop(map);
                let _ = self.refresh_devices().await;
                let mut map2 = self.devices.write().await;
                let slot2 = map2.get_mut(device_id).ok_or_else(|| {
                    EngineError::new(
                        ErrorClass::NotFound,
                        format!("Device '{device_id}' not found."),
                    )
                })?;
                if slot2.summary.state == DeviceState::Disconnected {
                    return Err(EngineError::new(
                        ErrorClass::DeviceDisconnected,
                        "Device is disconnected. Reconnect the USB cable and refresh.",
                    ));
                }
                let loc = slot2.summary.location_id;
                let sess = slot2.session.clone();
                if sess.is_none() {
                    slot2.summary.state = DeviceState::Connecting;
                    slot2.summary.status_message = None;
                }
                (loc, sess)
            } else {
                let loc = slot.summary.location_id;
                let sess = slot.session.clone();
                if sess.is_none() {
                    slot.summary.state = DeviceState::Connecting;
                    slot.summary.status_message = None;
                }
                (loc, sess)
            }
        };

        let session = match existing_session {
            Some(s) => s,
            None => match MtpDevice::builder()
                .timeout(Duration::from_secs(30))
                .answer_wait(AnswerWait::ScaledBySize)
                .open_by_location(location_id)
                .await
            {
                Ok(dev) => {
                    let s = OpenSession::new(dev);
                    let mut map = self.devices.write().await;
                    if let Some(slot) = map.get_mut(device_id) {
                        slot.session = Some(s.clone());
                    }
                    s
                }
                Err(err) => {
                    let eng = EngineError::from_mtp(err);
                    self.record_device_error(device_id, &eng).await;
                    return Err(eng);
                }
            },
        };

        self.build_device_details(device_id, &session).await
    }

    async fn build_device_details(
        &self,
        device_id: &str,
        session: &OpenSession,
    ) -> Result<DeviceDetails, EngineError> {
        let storages = match session.device.storages().await {
            Ok(s) => s,
            Err(err) => {
                let eng = EngineError::from_mtp(err);
                self.record_device_error(device_id, &eng).await;
                return Err(eng);
            }
        };

        let storage_summaries: Vec<StorageSummary> = storages
            .iter()
            .map(|s| StorageSummary::from_mtp(s.info()))
            .collect();
        let caps = session.device.capabilities();
        let dev_info = session.device.device_info();

        let mut map = self.devices.write().await;
        let slot = map.get_mut(device_id).ok_or_else(|| {
            EngineError::new(
                ErrorClass::NotFound,
                format!("Device '{device_id}' not found."),
            )
        })?;
        if !dev_info.manufacturer.trim().is_empty() {
            slot.summary.manufacturer = Some(dev_info.manufacturer.clone());
        }
        if !dev_info.model.trim().is_empty() {
            slot.summary.model = Some(dev_info.model.clone());
        }
        if storage_summaries.is_empty() {
            slot.summary.state = DeviceState::LockedOrNoStorage;
            slot.summary.status_message = Some(
                "No storage volumes exposed. Unlock your Android device and select 'File Transfer (MTP)' in USB preferences."
                    .to_string(),
            );
        } else {
            slot.summary.state = DeviceState::Ready;
            slot.summary.status_message = None;
        }

        Ok(DeviceDetails {
            device: slot.summary.clone(),
            storages: storage_summaries,
            can_upload: caps.can_upload,
            can_delete: caps.can_delete,
            can_rename: caps.can_rename,
            can_create_folder: caps.can_create_folder,
        })
    }

    async fn record_device_error(&self, device_id: &str, err: &EngineError) {
        let mut map = self.devices.write().await;
        if let Some(slot) = map.get_mut(device_id) {
            match err.class {
                ErrorClass::ExclusiveAccess => {
                    slot.summary.state = DeviceState::ExclusiveAccess;
                    slot.summary.status_message = Some(err.message.clone());
                    slot.session = None;
                }
                ErrorClass::DeviceDisconnected => {
                    slot.summary.state = DeviceState::Disconnected;
                    slot.summary.status_message = Some(err.message.clone());
                    slot.session = None;
                }
                ErrorClass::DeviceReset => {
                    slot.summary.state = DeviceState::Available;
                    slot.summary.status_message = Some(err.message.clone());
                    slot.session = None;
                }
                _ => {
                    slot.summary.state = DeviceState::Error;
                    slot.summary.status_message = Some(err.message.clone());
                }
            }
        }
    }

    pub async fn disconnect(&self, device_id: &str) -> Result<DeviceSummary, EngineError> {
        let session = {
            let mut map = self.devices.write().await;
            let slot = map.get_mut(device_id).ok_or_else(|| {
                EngineError::new(
                    ErrorClass::NotFound,
                    format!("Device '{device_id}' not found."),
                )
            })?;
            let sess = slot.session.take();
            if slot.summary.state != DeviceState::Disconnected {
                slot.summary.state = DeviceState::Available;
                slot.summary.status_message = None;
            }
            sess
        };
        if let Some(s) = session {
            let _ = s.device.close().await;
        }
        self.get_device(device_id).await
    }

    async fn require_session(&self, device_id: &str) -> Result<OpenSession, EngineError> {
        let existing = {
            let map = self.devices.read().await;
            let slot = map.get(device_id).ok_or_else(|| {
                EngineError::new(
                    ErrorClass::NotFound,
                    format!("Device '{device_id}' not found."),
                )
            })?;
            if slot.summary.state == DeviceState::Disconnected {
                return Err(EngineError::new(
                    ErrorClass::DeviceDisconnected,
                    "Device is disconnected.",
                ));
            }
            slot.session.clone()
        };
        if let Some(s) = existing {
            return Ok(s);
        }
        self.connect(device_id).await?;
        let map = self.devices.read().await;
        map.get(device_id)
            .and_then(|s| s.session.clone())
            .ok_or_else(|| {
                EngineError::new(
                    ErrorClass::DeviceLockedOrNoStorage,
                    "Unable to establish MTP session with device.",
                )
            })
    }

    pub async fn list_storages(&self, device_id: &str) -> Result<Vec<StorageSummary>, EngineError> {
        let session = self.require_session(device_id).await?;
        let details = self.build_device_details(device_id, &session).await?;
        Ok(details.storages)
    }

    async fn find_storage(
        &self,
        device_id: &str,
        session: &OpenSession,
        storage_id: u32,
    ) -> Result<Storage, EngineError> {
        let storages = session
            .device
            .storages()
            .await
            .map_err(EngineError::from_mtp);
        let storages = match storages {
            Ok(s) => s,
            Err(e) => {
                self.record_device_error(device_id, &e).await;
                return Err(e);
            }
        };
        if storages.is_empty() {
            let mut map = self.devices.write().await;
            if let Some(slot) = map.get_mut(device_id) {
                slot.summary.state = DeviceState::LockedOrNoStorage;
                slot.summary.status_message = Some(
                    "Device exposes no storage volumes. Unlock the phone and enable File Transfer (MTP)."
                        .to_string(),
                );
            }
            return Err(EngineError::new(
                ErrorClass::DeviceLockedOrNoStorage,
                "Device exposes no storage volumes. Unlock the phone and enable File Transfer (MTP).",
            ));
        }
        storages
            .into_iter()
            .find(|s| (s.id().0 as u32) == storage_id)
            .ok_or_else(|| {
                EngineError::new(
                    ErrorClass::NotFound,
                    format!("Storage '{storage_id:08x}' not found on device."),
                )
            })
    }

    async fn resolve_path_handle(
        &self,
        device_id: &str,
        session: &OpenSession,
        vpath: &VirtualPath,
    ) -> Result<(Storage, Option<ObjectInfo>), EngineError> {
        let storage_id = vpath.storage_id()?;
        let storage = self.find_storage(device_id, session, storage_id).await?;
        if vpath.segments.is_empty() {
            return Ok((storage, None));
        }

        let canonical = vpath.canonical();
        if let Some(cached) = session.cache_get(storage_id, &canonical).await {
            match storage.get_object_info(cached).await {
                Ok(info) if Some(info.filename.as_str()) == vpath.file_name() => {
                    return Ok((storage, Some(info)));
                }
                Ok(_) | Err(mtp_rs::Error::StaleHandle) | Err(mtp_rs::Error::NotFound) => {
                    session.clear_cache().await;
                }
                Err(e) => {
                    let eng = EngineError::from_mtp(e);
                    self.record_device_error(device_id, &eng).await;
                    return Err(eng);
                }
            }
        }

        // Walk segments from root and populate cache along the path.
        let mut parent_handle: Option<ObjectHandle> = None;
        let mut current_path = VirtualPath::root(&vpath.storage_key)?;
        let mut found_info: Option<ObjectInfo> = None;

        for (idx, seg) in vpath.segments.iter().enumerate() {
            current_path = current_path.join(seg)?;
            if idx + 1 < vpath.segments.len()
                && let Some(cached) = session
                    .cache_get(storage_id, &current_path.canonical())
                    .await
            {
                parent_handle = Some(cached);
                continue;
            }
            let collection = storage
                .collect_objects(parent_handle)
                .await
                .map_err(EngineError::from_mtp)?;
            let mut matched: Option<ObjectInfo> = None;
            for obj in collection.objects {
                let child_path = current_path
                    .parent()
                    .unwrap_or_else(|| VirtualPath::root(&vpath.storage_key).unwrap())
                    .join(&obj.filename);
                if let Ok(cp) = child_path {
                    session
                        .cache_put(storage_id, &cp.canonical(), obj.handle)
                        .await;
                }
                if obj.filename == *seg {
                    matched = Some(obj);
                }
            }
            let info = matched.ok_or_else(|| {
                EngineError::new(
                    ErrorClass::NotFound,
                    format!("Path not found: {}", vpath.canonical()),
                )
            })?;
            if idx + 1 < vpath.segments.len() && !info.is_folder() {
                return Err(EngineError::new(
                    ErrorClass::InvalidPath,
                    format!("'{}' is not a directory.", current_path.canonical()),
                ));
            }
            parent_handle = Some(info.handle);
            found_info = Some(info);
        }

        Ok((storage, found_info))
    }

    pub async fn list(&self, device_id: &str, path: &str) -> Result<Vec<FileEntry>, EngineError> {
        let vpath = VirtualPath::parse(path)?;
        let session = self.require_session(device_id).await?;
        let mut attempt = 0;
        loop {
            match self.list_once(device_id, &session, &vpath).await {
                Ok(entries) => return Ok(entries),
                Err(e) if e.class == ErrorClass::StaleHandle && attempt == 0 => {
                    attempt += 1;
                    session.clear_cache().await;
                }
                Err(e) => {
                    self.record_device_error(device_id, &e).await;
                    return Err(e);
                }
            }
        }
    }

    async fn list_once(
        &self,
        device_id: &str,
        session: &OpenSession,
        vpath: &VirtualPath,
    ) -> Result<Vec<FileEntry>, EngineError> {
        let (storage, target) = self.resolve_path_handle(device_id, session, vpath).await?;
        let parent_handle = match target {
            None => None,
            Some(ref info) if info.is_folder() => Some(info.handle),
            Some(_) => {
                return Err(EngineError::new(
                    ErrorClass::InvalidPath,
                    format!("'{}' is a file, not a directory.", vpath.canonical()),
                ));
            }
        };
        let storage_id = vpath.storage_id()?;
        let collection = storage
            .collect_objects(parent_handle)
            .await
            .map_err(EngineError::from_mtp)?;
        let mut entries = Vec::with_capacity(collection.objects.len());
        for obj in collection.objects {
            if let Ok(child) = vpath.join(&obj.filename) {
                let canonical = child.canonical();
                session.cache_put(storage_id, &canonical, obj.handle).await;
                entries.push(FileEntry::from_mtp(&vpath.storage_key, canonical, &obj));
            }
        }
        entries.sort_by(|a, b| {
            let a_dir = a.kind == EntryKind::Directory;
            let b_dir = b.kind == EntryKind::Directory;
            b_dir
                .cmp(&a_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(entries)
    }

    pub async fn stat(&self, device_id: &str, path: &str) -> Result<FileEntry, EngineError> {
        let vpath = VirtualPath::parse(path)?;
        let session = self.require_session(device_id).await?;
        let mut attempt = 0;
        loop {
            match self.resolve_path_handle(device_id, &session, &vpath).await {
                Ok((storage, None)) => {
                    return Ok(FileEntry {
                        path: vpath.canonical(),
                        storage_key: vpath.storage_key.clone(),
                        name: storage.info().description.clone(),
                        kind: EntryKind::Directory,
                        size: storage.info().total_capacity,
                        modified_unix_ms: None,
                        created_unix_ms: None,
                        format_code: mtp_rs::ObjectFormat::ASSOCIATION.code(),
                        mime_hint: Some("inode/directory".to_string()),
                    });
                }
                Ok((_, Some(info))) => {
                    return Ok(FileEntry::from_mtp(
                        &vpath.storage_key,
                        vpath.canonical(),
                        &info,
                    ));
                }
                Err(e) if e.class == ErrorClass::StaleHandle && attempt == 0 => {
                    attempt += 1;
                    session.clear_cache().await;
                }
                Err(e) => {
                    self.record_device_error(device_id, &e).await;
                    return Err(e);
                }
            }
        }
    }

    pub async fn create_directory(
        &self,
        device_id: &str,
        path: &str,
    ) -> Result<FileEntry, EngineError> {
        let vpath = VirtualPath::parse(path)?;
        let name = vpath
            .file_name()
            .ok_or_else(|| {
                EngineError::new(
                    ErrorClass::InvalidPath,
                    "Cannot create a storage root directory.",
                )
            })?
            .to_string();
        let parent_vpath = vpath.parent().ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Missing parent directory.")
        })?;
        let session = self.require_session(device_id).await?;
        let mut attempt = 0;
        loop {
            match self
                .create_directory_once(device_id, &session, &parent_vpath, &vpath, &name)
                .await
            {
                Ok(entry) => return Ok(entry),
                Err(e) if e.class == ErrorClass::StaleHandle && attempt == 0 => {
                    attempt += 1;
                    session.clear_cache().await;
                }
                Err(e) => {
                    self.record_device_error(device_id, &e).await;
                    return Err(e);
                }
            }
        }
    }

    async fn create_directory_once(
        &self,
        device_id: &str,
        session: &OpenSession,
        parent_vpath: &VirtualPath,
        target_vpath: &VirtualPath,
        name: &str,
    ) -> Result<FileEntry, EngineError> {
        let (storage, parent_info) = self
            .resolve_path_handle(device_id, session, parent_vpath)
            .await?;
        let parent_handle = parent_info.as_ref().map(|i| i.handle);
        let existing = storage
            .collect_objects(parent_handle)
            .await
            .map_err(EngineError::from_mtp)?;
        if existing
            .objects
            .iter()
            .any(|o| o.filename.eq_ignore_ascii_case(name))
        {
            return Err(EngineError::new(
                ErrorClass::AlreadyExists,
                format!("'{}' already exists.", target_vpath.canonical()),
            ));
        }
        let handle = storage
            .create_folder(parent_handle, name)
            .await
            .map_err(EngineError::from_mtp)?;
        let storage_id = target_vpath.storage_id()?;
        session
            .cache_put(storage_id, &target_vpath.canonical(), handle)
            .await;
        let info = storage
            .get_object_info(handle)
            .await
            .map_err(EngineError::from_mtp)?;
        Ok(FileEntry::from_mtp(
            &target_vpath.storage_key,
            target_vpath.canonical(),
            &info,
        ))
    }

    pub async fn rename(
        &self,
        device_id: &str,
        path: &str,
        new_name: &str,
    ) -> Result<FileEntry, EngineError> {
        validate_segment(new_name)?;
        let vpath = VirtualPath::parse(path)?;
        let parent_vpath = vpath.parent().ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Cannot rename a storage root.")
        })?;
        let dest_vpath = parent_vpath.join(new_name)?;
        let session = self.require_session(device_id).await?;
        let mut attempt = 0;
        loop {
            match self
                .rename_once(
                    device_id,
                    &session,
                    &vpath,
                    &parent_vpath,
                    &dest_vpath,
                    new_name,
                )
                .await
            {
                Ok(entry) => return Ok(entry),
                Err(e) if e.class == ErrorClass::StaleHandle && attempt == 0 => {
                    attempt += 1;
                    session.clear_cache().await;
                }
                Err(e) => {
                    self.record_device_error(device_id, &e).await;
                    return Err(e);
                }
            }
        }
    }

    async fn rename_once(
        &self,
        device_id: &str,
        session: &OpenSession,
        vpath: &VirtualPath,
        parent_vpath: &VirtualPath,
        dest_vpath: &VirtualPath,
        new_name: &str,
    ) -> Result<FileEntry, EngineError> {
        let (storage, target) = self.resolve_path_handle(device_id, session, vpath).await?;
        let info = target.ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Cannot rename storage root.")
        })?;
        if info.filename == new_name {
            return Ok(FileEntry::from_mtp(
                &vpath.storage_key,
                vpath.canonical(),
                &info,
            ));
        }
        let (_, parent_info) = self
            .resolve_path_handle(device_id, session, parent_vpath)
            .await?;
        let siblings = storage
            .collect_objects(parent_info.as_ref().map(|p| p.handle))
            .await
            .map_err(EngineError::from_mtp)?;
        if siblings
            .objects
            .iter()
            .any(|o| o.handle != info.handle && o.filename.eq_ignore_ascii_case(new_name))
        {
            return Err(EngineError::new(
                ErrorClass::AlreadyExists,
                format!("'{}' already exists.", dest_vpath.canonical()),
            ));
        }
        storage
            .rename(info.handle, new_name)
            .await
            .map_err(EngineError::from_mtp)?;
        let storage_id = vpath.storage_id()?;
        session
            .cache_remove_prefix(storage_id, &vpath.canonical())
            .await;
        session
            .cache_put(storage_id, &dest_vpath.canonical(), info.handle)
            .await;
        let updated = storage
            .get_object_info(info.handle)
            .await
            .map_err(EngineError::from_mtp)?;
        Ok(FileEntry::from_mtp(
            &dest_vpath.storage_key,
            dest_vpath.canonical(),
            &updated,
        ))
    }

    pub async fn delete(&self, device_id: &str, path: &str) -> Result<(), EngineError> {
        let vpath = VirtualPath::parse(path)?;
        if vpath.segments.is_empty() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Cannot delete a storage root.",
            ));
        }
        let session = self.require_session(device_id).await?;
        let mut attempt = 0;
        loop {
            match self.delete_once(device_id, &session, &vpath).await {
                Ok(()) => return Ok(()),
                Err(e) if e.class == ErrorClass::StaleHandle && attempt == 0 => {
                    attempt += 1;
                    session.clear_cache().await;
                }
                Err(e) => {
                    self.record_device_error(device_id, &e).await;
                    return Err(e);
                }
            }
        }
    }

    async fn delete_once(
        &self,
        device_id: &str,
        session: &OpenSession,
        vpath: &VirtualPath,
    ) -> Result<(), EngineError> {
        let (storage, target) = self.resolve_path_handle(device_id, session, vpath).await?;
        let info = target.ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Cannot delete storage root.")
        })?;
        let storage_id = vpath.storage_id()?;
        if info.is_folder() {
            // Try direct DeleteObject first; if device refuses non-empty folder, delete bottom-up.
            if let Err(err) = storage.delete(info.handle).await {
                let eng = EngineError::from_mtp(err);
                if matches!(
                    eng.class,
                    ErrorClass::DeviceDisconnected
                        | ErrorClass::DeviceReset
                        | ErrorClass::StaleHandle
                ) {
                    return Err(eng);
                }
                delete_recursive(&storage, info.handle).await?;
            }
        } else {
            storage
                .delete(info.handle)
                .await
                .map_err(EngineError::from_mtp)?;
        }
        session
            .cache_remove_prefix(storage_id, &vpath.canonical())
            .await;
        Ok(())
    }

    /// Queues a streaming file transfer and runs it asynchronously in the background.
    pub async fn start_transfer(
        self: &Arc<Self>,
        req: TransferRequest,
    ) -> Result<TransferRecord, EngineError> {
        // Validate paths up front before queuing.
        let vpath = VirtualPath::parse(&req.remote_path)?;
        let filename = vpath
            .file_name()
            .map(ToOwned::to_owned)
            .or_else(|| {
                Path::new(&req.local_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(ToOwned::to_owned)
            })
            .ok_or_else(|| EngineError::new(ErrorClass::InvalidPath, "Missing target filename."))?;
        if req.direction != TransferDirection::DeviceToDevice && req.local_path.trim().is_empty() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Local path cannot be empty.",
            ));
        }
        if req.direction == TransferDirection::DeviceToDevice {
            let src_dev = req.source_device_id.as_deref().ok_or_else(|| {
                EngineError::new(ErrorClass::InvalidPath, "Missing source device identifier.")
            })?;
            let src_path = req.source_remote_path.as_deref().ok_or_else(|| {
                EngineError::new(ErrorClass::InvalidPath, "Missing source device path.")
            })?;
            VirtualPath::parse(src_path)?;
            let src_summary = self.get_device(src_dev).await?;
            if src_summary.state == DeviceState::Disconnected {
                return Err(EngineError::new(
                    ErrorClass::DeviceDisconnected,
                    "Source device is disconnected.",
                ));
            }
        }
        // Verify destination/target device exists and is not disconnected.
        let dev = self.get_device(&req.device_id).await?;
        if dev.state == DeviceState::Disconnected {
            return Err(EngineError::new(
                ErrorClass::DeviceDisconnected,
                "Device is disconnected.",
            ));
        }

        let seq = self.next_transfer_id.fetch_add(1, Ordering::Relaxed);
        let id = format!("tx-{seq}");
        let tx = Arc::new(ManagedTransfer::new(&req, id.clone(), filename));
        let initial = tx.snapshot().await;
        {
            let mut map = self.transfers.write().await;
            map.insert(id.clone(), Arc::clone(&tx));
            self.transfer_order.write().await.push(id.clone());
        }

        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            mgr.run_transfer(tx, req).await;
        });

        Ok(initial)
    }

    pub async fn retry_transfer(self: &Arc<Self>, id: &str) -> Result<TransferRecord, EngineError> {
        let req = {
            let map = self.transfers.read().await;
            let tx = map.get(id).ok_or_else(|| {
                EngineError::new(ErrorClass::NotFound, format!("Transfer '{id}' not found."))
            })?;
            let state = tx.machine.lock().await.state();
            if matches!(state, TransferState::Queued | TransferState::Running) {
                return Err(EngineError::new(
                    ErrorClass::Busy,
                    "Transfer is still active.",
                ));
            }
            tx.request.clone()
        };
        self.start_transfer(req).await
    }

    async fn run_transfer(self: Arc<Self>, tx: Arc<ManagedTransfer>, req: TransferRequest) {
        let _dst_permit = self
            .device_semaphore(&req.device_id)
            .await
            .acquire_owned()
            .await;
        let _src_permit = match req.source_device_id.as_deref() {
            Some(src_id) if src_id != req.device_id => {
                Some(self.device_semaphore(src_id).await.acquire_owned().await)
            }
            _ => None,
        };
        if tx.cancel_flag.load(Ordering::Acquire) {
            let mut m = tx.machine.lock().await;
            if matches!(m.state(), TransferState::Queued | TransferState::Running) {
                let _ = m.cancel(now_unix_ms());
            }
            return;
        }
        let res = match req.direction {
            TransferDirection::Download => self.execute_download(&tx, &req).await,
            TransferDirection::Upload => self.execute_upload(&tx, &req).await,
            TransferDirection::DeviceToDevice => self.execute_device_to_device(&tx, &req).await,
        };
        let now = now_unix_ms();
        match res {
            Ok(transferred) => {
                let cut_warning = if transferred && req.cut {
                    self.finalize_cut_source(&req).await
                } else {
                    None
                };
                let mut m = tx.machine.lock().await;
                if matches!(m.state(), TransferState::Queued | TransferState::Running) {
                    if m.state() == TransferState::Queued {
                        let _ = m.start(Some(0));
                    }
                    m.mark_verified();
                    if transferred && req.cut {
                        match cut_warning {
                            None => m.mark_source_deleted(),
                            Some(warn) => m.set_warning(warn),
                        }
                    }
                    let _ = m.complete(now);
                }
            }
            Err(err) => {
                let mut m = tx.machine.lock().await;
                if err.class == ErrorClass::Cancelled {
                    let _ = m.cancel(now);
                } else {
                    let _ = m.fail(now, err.message);
                }
            }
        }
    }

    async fn finalize_cut_source(&self, req: &TransferRequest) -> Option<String> {
        match req.direction {
            TransferDirection::Download => {
                match self.delete(&req.device_id, &req.remote_path).await {
                    Ok(()) => None,
                    Err(e) => Some(format!(
                        "Copied to Mac, but could not remove source from Android: {}",
                        e.message
                    )),
                }
            }
            TransferDirection::Upload => match tokio::fs::remove_file(&req.local_path).await {
                Ok(()) => None,
                Err(e) => Some(format!(
                    "Copied to Android, but could not remove Mac source: {e}"
                )),
            },
            TransferDirection::DeviceToDevice => {
                let Some(src_dev) = req.source_device_id.as_deref() else {
                    return Some(
                        "Copied, but source device was unavailable to remove original.".into(),
                    );
                };
                let Some(src_path) = req.source_remote_path.as_deref() else {
                    return Some(
                        "Copied, but source path was unavailable to remove original.".into(),
                    );
                };
                match self.delete(src_dev, src_path).await {
                    Ok(()) => None,
                    Err(e) => Some(format!(
                        "Copied between devices, but could not remove source: {}",
                        e.message
                    )),
                }
            }
        }
    }

    async fn execute_download(
        &self,
        tx: &ManagedTransfer,
        req: &TransferRequest,
    ) -> Result<bool, EngineError> {
        if tx.cancel_flag.load(Ordering::Acquire) {
            return Err(EngineError::new(ErrorClass::Cancelled, "Cancelled."));
        }
        let vpath = VirtualPath::parse(&req.remote_path)?;
        let session = self.require_session(&req.device_id).await?;
        let (storage, target) = self
            .resolve_path_handle(&req.device_id, &session, &vpath)
            .await?;
        let info = target.ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Cannot download a storage root.")
        })?;
        if info.is_folder() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Cannot download a directory directly; transfer individual files.",
            ));
        }

        let local_target =
            resolve_local_destination(Path::new(&req.local_path), req.conflict_policy)?;
        let Some(local_target) = local_target else {
            // Skip policy when destination already exists
            tx.machine.lock().await.start(Some(info.size))?;
            return Ok(false);
        };
        if let Some(parent) = local_target.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(EngineError::from_io)?;
        }

        let tx_id = tx.machine.lock().await.record().id.clone();
        let part_path = local_target.with_file_name(format!(
            ".{}.dbpart.{tx_id}",
            local_target
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
        ));

        {
            let mut m = tx.machine.lock().await;
            m.update_resolved_local(&local_target);
            m.start(Some(info.size))?;
        }

        let mut download = storage
            .download(info.handle, ByteRange::Full)
            .await
            .map_err(EngineError::from_mtp)?;

        let file = tokio::fs::File::create(&part_path)
            .await
            .map_err(EngineError::from_io)?;
        let mut writer = BufWriter::with_capacity(STREAM_CHUNK_BYTES, file);
        let mut tracker = SpeedTracker::default();
        let started = Instant::now();
        let mut written: u64 = 0;

        loop {
            if tx.cancel_flag.load(Ordering::Acquire) {
                drop(writer);
                let _ = tokio::fs::remove_file(&part_path).await;
                if let Err(e) = download.cancel(DEFAULT_CANCEL_TIMEOUT).await {
                    let eng = EngineError::from_mtp(e);
                    if eng.class == ErrorClass::DeviceReset {
                        self.record_device_error(&req.device_id, &eng).await;
                    }
                }
                return Err(EngineError::new(
                    ErrorClass::Cancelled,
                    "Transfer cancelled.",
                ));
            }

            match download.next_chunk().await {
                Some(Ok(chunk)) => {
                    writer
                        .write_all(&chunk)
                        .await
                        .map_err(EngineError::from_io)?;
                    written = written.saturating_add(chunk.len() as u64);
                    let t = started.elapsed().as_secs_f64();
                    tracker.push(t, written);
                    let speed = tracker.speed_bps(t);
                    let remaining = info.size.saturating_sub(written);
                    let eta = tracker.eta_seconds(t, remaining);
                    tx.machine.lock().await.update_progress(written, speed, eta);
                }
                Some(Err(e)) => {
                    drop(writer);
                    let _ = tokio::fs::remove_file(&part_path).await;
                    let eng = EngineError::from_mtp(e);
                    self.record_device_error(&req.device_id, &eng).await;
                    return Err(eng);
                }
                None => break,
            }
        }

        writer.flush().await.map_err(EngineError::from_io)?;
        let file = writer.into_inner();
        let _ = file.sync_all().await;
        drop(file);

        if info.size > 0 && written != info.size {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(EngineError::new(
                ErrorClass::Io,
                format!(
                    "Incomplete download for '{}': expected {} bytes, got {} bytes.",
                    info.filename, info.size, written
                ),
            ));
        }

        tokio::fs::rename(&part_path, &local_target)
            .await
            .map_err(EngineError::from_io)?;

        let final_len = tokio::fs::metadata(&local_target)
            .await
            .map_err(EngineError::from_io)?
            .len();
        if final_len != written {
            return Err(EngineError::new(
                ErrorClass::Io,
                format!(
                    "Downloaded file size mismatch for '{}': wrote {} bytes, found {} bytes.",
                    info.filename, written, final_len
                ),
            ));
        }
        Ok(true)
    }

    async fn execute_upload(
        &self,
        tx: &ManagedTransfer,
        req: &TransferRequest,
    ) -> Result<bool, EngineError> {
        if tx.cancel_flag.load(Ordering::Acquire) {
            return Err(EngineError::new(ErrorClass::Cancelled, "Cancelled."));
        }
        let local_path = PathBuf::from(&req.local_path);
        let meta = tokio::fs::metadata(&local_path)
            .await
            .map_err(EngineError::from_io)?;
        if !meta.is_file() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Upload source must be a regular file.",
            ));
        }
        let total_size = meta.len();

        let vpath = VirtualPath::parse(&req.remote_path)?;
        let desired_name = vpath
            .file_name()
            .ok_or_else(|| {
                EngineError::new(
                    ErrorClass::InvalidPath,
                    "Upload path must include a filename.",
                )
            })?
            .to_string();
        let parent_vpath = vpath.parent().ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Missing parent directory.")
        })?;

        let session = self.require_session(&req.device_id).await?;
        let (storage, parent_info) = self
            .resolve_path_handle(&req.device_id, &session, &parent_vpath)
            .await?;
        let parent_handle = parent_info.as_ref().map(|i| i.handle);

        let siblings = storage
            .collect_objects(parent_handle)
            .await
            .map_err(EngineError::from_mtp)?;
        let sibling_names: Vec<String> = siblings
            .objects
            .iter()
            .map(|o| o.filename.clone())
            .collect();
        let existing = siblings
            .objects
            .iter()
            .find(|o| o.filename.eq_ignore_ascii_case(&desired_name));

        let final_name = match (existing, req.conflict_policy) {
            (Some(_), ConflictPolicy::Fail) => {
                return Err(EngineError::new(
                    ErrorClass::AlreadyExists,
                    format!("'{}' already exists on device.", vpath.canonical()),
                ));
            }
            (Some(_), ConflictPolicy::Skip) => {
                tx.machine.lock().await.start(Some(total_size))?;
                return Ok(false);
            }
            (Some(obj), ConflictPolicy::Overwrite) => {
                if obj.is_folder() {
                    return Err(EngineError::new(
                        ErrorClass::AlreadyExists,
                        "Cannot overwrite a remote directory with a file.",
                    ));
                }
                storage
                    .delete(obj.handle)
                    .await
                    .map_err(EngineError::from_mtp)?;
                desired_name
            }
            (Some(_), ConflictPolicy::Rename) => {
                resolve_conflict_name(&sibling_names, &desired_name)
            }
            (None, _) => desired_name,
        };
        validate_segment(&final_name)?;

        let mut new_info = NewObjectInfo::file(&final_name, total_size);
        if let Ok(mtime) = meta.modified()
            && let Ok(dur) = mtime.duration_since(UNIX_EPOCH)
            && let Some(dt) = DateTime::from_unix_seconds(dur.as_secs() as i64, UtcOffset::UTC)
        {
            new_info = new_info.with_modified(dt);
        }

        {
            let resolved_remote = parent_vpath.join(&final_name)?.canonical();
            let mut m = tx.machine.lock().await;
            m.update_resolved_remote(resolved_remote, final_name.clone());
            m.start(Some(total_size))?;
        }

        let file = tokio::fs::File::open(&local_path)
            .await
            .map_err(EngineError::from_io)?;
        let stream = futures::stream::try_unfold(file, |mut f| async move {
            let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
            let n = f.read(&mut buf).await?;
            if n == 0 {
                Ok(None)
            } else {
                buf.truncate(n);
                Ok(Some((Bytes::from(buf), f)))
            }
        });
        futures::pin_mut!(stream);

        let cancel_flag = Arc::clone(&tx.cancel_flag);
        let machine_handle = &tx.machine;
        let started = Instant::now();
        let mut tracker = SpeedTracker::default();
        let (prog_tx, mut prog_rx) =
            tokio::sync::mpsc::unbounded_channel::<(u64, u64, Option<u64>)>();

        let upload_fut = async {
            let res = storage
                .upload_with_progress(parent_handle, new_info, stream, |p| {
                    if cancel_flag.load(Ordering::Acquire) {
                        return ControlFlow::Break(());
                    }
                    let t = started.elapsed().as_secs_f64();
                    tracker.push(t, p.bytes_transferred);
                    let speed = tracker.speed_bps(t);
                    let remaining = total_size.saturating_sub(p.bytes_transferred);
                    let eta = tracker.eta_seconds(t, remaining);
                    let _ = prog_tx.send((p.bytes_transferred, speed, eta));
                    ControlFlow::Continue(())
                })
                .await;
            drop(prog_tx);
            res
        };

        let progress_drain = async {
            let mut last = 0u64;
            while let Some((done, speed, eta)) = prog_rx.recv().await {
                last = done;
                machine_handle
                    .lock()
                    .await
                    .update_progress(done, speed, eta);
            }
            last
        };

        let (upload_res, uploaded_bytes) = tokio::join!(upload_fut, progress_drain);

        match upload_res {
            Ok(new_handle) => {
                if total_size > 0 && uploaded_bytes > 0 && uploaded_bytes != total_size {
                    let _ = storage.delete(new_handle).await;
                    return Err(EngineError::new(
                        ErrorClass::Io,
                        format!(
                            "Incomplete upload for '{}': expected {} bytes, sent {} bytes.",
                            final_name, total_size, uploaded_bytes
                        ),
                    ));
                }
                if let Ok(remote_obj) = storage.get_object_info(new_handle).await
                    && total_size < u64::from(u32::MAX)
                    && remote_obj.size != total_size
                {
                    let _ = storage.delete(new_handle).await;
                    return Err(EngineError::new(
                        ErrorClass::Io,
                        format!(
                            "Upload verification failed for '{}': expected {} bytes, device reported {} bytes.",
                            final_name, total_size, remote_obj.size
                        ),
                    ));
                }
                if let Ok(final_vpath) = parent_vpath.join(&final_name) {
                    session
                        .cache_put(
                            final_vpath.storage_id()?,
                            &final_vpath.canonical(),
                            new_handle,
                        )
                        .await;
                }
                Ok(true)
            }
            Err(err) => {
                let eng = EngineError::from_upload(err);
                if let Some(partial) = eng.partial_handle {
                    // Best-effort cleanup of truncated partial object on device
                    let _ = storage.delete(ObjectHandle(partial)).await;
                }
                if eng.class != ErrorClass::Cancelled {
                    self.record_device_error(&req.device_id, &eng).await;
                }
                Err(eng)
            }
        }
    }

    async fn execute_device_to_device(
        &self,
        tx: &ManagedTransfer,
        req: &TransferRequest,
    ) -> Result<bool, EngineError> {
        let src_device_id = req.source_device_id.as_deref().ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Missing source device ID.")
        })?;
        let src_remote_path = req.source_remote_path.as_deref().ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Missing source Android path.")
        })?;
        let src_vpath = VirtualPath::parse(src_remote_path)?;
        let dst_vpath = VirtualPath::parse(&req.remote_path)?;

        let src_session = self.require_session(src_device_id).await?;
        let (src_storage, src_target) = self
            .resolve_path_handle(src_device_id, &src_session, &src_vpath)
            .await?;
        let src_info = src_target.ok_or_else(|| {
            EngineError::new(ErrorClass::InvalidPath, "Cannot transfer a storage root.")
        })?;
        if src_info.is_folder() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Directory transfers must copy child files individually.",
            ));
        }

        let tx_id = tx.machine.lock().await.record().id.clone();
        let stage_path = std::env::temp_dir().join(format!(".droidbridge_d2d_{tx_id}.tmp"));
        struct TempGuard(PathBuf);
        impl Drop for TempGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _guard = TempGuard(stage_path.clone());

        tx.machine.lock().await.start(Some(src_info.size))?;

        let mut download = src_storage
            .download(src_info.handle, ByteRange::Full)
            .await
            .map_err(EngineError::from_mtp)?;
        let file = tokio::fs::File::create(&stage_path)
            .await
            .map_err(EngineError::from_io)?;
        let mut writer = BufWriter::with_capacity(STREAM_CHUNK_BYTES, file);
        let mut written = 0u64;
        while let Some(chunk) = download.next_chunk().await {
            if tx.cancel_flag.load(Ordering::Acquire) {
                drop(writer);
                let _ = download.cancel(DEFAULT_CANCEL_TIMEOUT).await;
                return Err(EngineError::new(ErrorClass::Cancelled, "Cancelled."));
            }
            let bytes = chunk.map_err(EngineError::from_mtp)?;
            writer
                .write_all(&bytes)
                .await
                .map_err(EngineError::from_io)?;
            written = written.saturating_add(bytes.len() as u64);
            tx.machine
                .lock()
                .await
                .update_progress(written / 2, 0, None);
        }
        writer.flush().await.map_err(EngineError::from_io)?;
        drop(writer);

        if src_info.size > 0 && written != src_info.size {
            return Err(EngineError::new(
                ErrorClass::Io,
                "Incomplete device read during Android-to-Android transfer.",
            ));
        }

        let desired_name = dst_vpath
            .file_name()
            .ok_or_else(|| EngineError::new(ErrorClass::InvalidPath, "Missing target filename."))?
            .to_string();
        let parent_vpath = dst_vpath.parent().ok_or_else(|| {
            EngineError::new(
                ErrorClass::InvalidPath,
                "Missing destination parent directory.",
            )
        })?;

        let dst_session = self.require_session(&req.device_id).await?;
        let (dst_storage, dst_parent) = self
            .resolve_path_handle(&req.device_id, &dst_session, &parent_vpath)
            .await?;
        let parent_handle = dst_parent.as_ref().map(|i| i.handle);
        let siblings = dst_storage
            .collect_objects(parent_handle)
            .await
            .map_err(EngineError::from_mtp)?;
        let sibling_names: Vec<String> = siblings
            .objects
            .iter()
            .map(|o| o.filename.clone())
            .collect();
        let existing = siblings
            .objects
            .iter()
            .find(|o| o.filename.eq_ignore_ascii_case(&desired_name));
        let final_name = match (existing, req.conflict_policy) {
            (Some(_), ConflictPolicy::Fail) => {
                return Err(EngineError::new(
                    ErrorClass::AlreadyExists,
                    format!(
                        "'{}' already exists on destination device.",
                        dst_vpath.canonical()
                    ),
                ));
            }
            (Some(_), ConflictPolicy::Skip) => return Ok(false),
            (Some(obj), ConflictPolicy::Overwrite) => {
                if obj.is_folder() {
                    return Err(EngineError::new(
                        ErrorClass::AlreadyExists,
                        "Cannot overwrite a folder with a file.",
                    ));
                }
                dst_storage
                    .delete(obj.handle)
                    .await
                    .map_err(EngineError::from_mtp)?;
                desired_name
            }
            (Some(_), ConflictPolicy::Rename) => {
                resolve_conflict_name(&sibling_names, &desired_name)
            }
            (None, _) => desired_name,
        };
        validate_segment(&final_name)?;

        let new_info = NewObjectInfo::file(&final_name, written);
        let resolved_remote = parent_vpath.join(&final_name)?.canonical();
        tx.machine
            .lock()
            .await
            .update_resolved_remote(resolved_remote, final_name.clone());

        let stage_file = tokio::fs::File::open(&stage_path)
            .await
            .map_err(EngineError::from_io)?;
        let stream = futures::stream::try_unfold(stage_file, |mut f| async move {
            let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
            let n = f.read(&mut buf).await?;
            if n == 0 {
                Ok(None)
            } else {
                buf.truncate(n);
                Ok(Some((Bytes::from(buf), f)))
            }
        });
        futures::pin_mut!(stream);

        let cancel_flag = Arc::clone(&tx.cancel_flag);
        let new_handle = dst_storage
            .upload_with_progress(parent_handle, new_info, stream, |p| {
                if cancel_flag.load(Ordering::Acquire) {
                    ControlFlow::Break(())
                } else {
                    let _ = p;
                    ControlFlow::Continue(())
                }
            })
            .await
            .map_err(EngineError::from_upload)?;

        if let Ok(final_vpath) = parent_vpath.join(&final_name) {
            dst_session
                .cache_put(
                    final_vpath.storage_id()?,
                    &final_vpath.canonical(),
                    new_handle,
                )
                .await;
        }
        Ok(true)
    }

    pub async fn get_transfer(&self, id: &str) -> Result<TransferRecord, EngineError> {
        let tx = self
            .transfers
            .read()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| {
                EngineError::new(ErrorClass::NotFound, format!("Transfer '{id}' not found."))
            })?;
        Ok(tx.snapshot().await)
    }

    pub async fn list_transfers(&self) -> Vec<TransferRecord> {
        let order = self.transfer_order.read().await.clone();
        let map = self.transfers.read().await;
        let mut out = Vec::with_capacity(order.len());
        for id in order.into_iter().rev() {
            if let Some(tx) = map.get(&id) {
                out.push(tx.snapshot().await);
            }
        }
        out
    }

    pub async fn cancel_transfer(&self, id: &str) -> Result<TransferRecord, EngineError> {
        let tx = self
            .transfers
            .read()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| {
                EngineError::new(ErrorClass::NotFound, format!("Transfer '{id}' not found."))
            })?;
        tx.cancel_flag.store(true, Ordering::Release);
        {
            let mut m = tx.machine.lock().await;
            if m.state() == TransferState::Queued {
                let _ = m.cancel(now_unix_ms());
            }
        }
        Ok(tx.snapshot().await)
    }

    pub async fn clear_finished_transfers(&self) -> usize {
        let mut order = self.transfer_order.write().await;
        let mut map = self.transfers.write().await;
        let mut kept = Vec::with_capacity(order.len());
        let mut removed = 0;
        for id in order.iter() {
            let remove = if let Some(tx) = map.get(id) {
                matches!(
                    tx.machine.lock().await.state(),
                    TransferState::Completed | TransferState::Failed | TransferState::Cancelled
                )
            } else {
                true
            };
            if remove {
                map.remove(id);
                removed += 1;
            } else {
                kept.push(id.clone());
            }
        }
        *order = kept;
        removed
    }

    pub async fn cancel_all_active_transfers(&self) {
        let ids = self.transfer_order.read().await.clone();
        for id in ids {
            let _ = self.cancel_transfer(&id).await;
        }
    }

    pub async fn shutdown(&self) {
        self.cancel_all_active_transfers().await;
        let ids: Vec<String> = self.devices.read().await.keys().cloned().collect();
        for id in ids {
            let _ = self.disconnect(&id).await;
        }
    }

    pub fn resolve_download_target(
        &self,
        default_dir: &Path,
        requested: Option<&str>,
        remote_filename: &str,
    ) -> Result<String, EngineError> {
        let target = match requested.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => {
                let pb = PathBuf::from(p);
                if pb.is_dir() {
                    pb.join(remote_filename)
                } else {
                    pb
                }
            }
            None => default_dir.join(remote_filename),
        };
        if !target.is_absolute() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Local download destination must be an absolute path.",
            ));
        }
        Ok(target.to_string_lossy().into_owned())
    }
}

async fn delete_recursive(storage: &Storage, root_folder: ObjectHandle) -> Result<(), EngineError> {
    let mut stack: Vec<(ObjectHandle, bool)> = vec![(root_folder, false)];
    while let Some((handle, expanded)) = stack.pop() {
        if expanded {
            storage
                .delete(handle)
                .await
                .map_err(EngineError::from_mtp)?;
        } else {
            let children = storage
                .collect_objects(Some(handle))
                .await
                .map_err(EngineError::from_mtp)?;
            stack.push((handle, true));
            for child in children.objects {
                if child.is_folder() {
                    stack.push((child.handle, false));
                } else {
                    storage
                        .delete(child.handle)
                        .await
                        .map_err(EngineError::from_mtp)?;
                }
            }
        }
    }
    Ok(())
}

fn resolve_local_destination(
    target: &Path,
    policy: ConflictPolicy,
) -> Result<Option<PathBuf>, EngineError> {
    if !target.is_absolute() {
        return Err(EngineError::new(
            ErrorClass::InvalidPath,
            "Local destination must be an absolute path.",
        ));
    }
    if !target.exists() {
        return Ok(Some(target.to_path_buf()));
    }
    match policy {
        ConflictPolicy::Fail => Err(EngineError::new(
            ErrorClass::AlreadyExists,
            format!("Local file '{}' already exists.", target.display()),
        )),
        ConflictPolicy::Skip => Ok(None),
        ConflictPolicy::Overwrite => Ok(Some(target.to_path_buf())),
        ConflictPolicy::Rename => {
            let parent = target
                .parent()
                .ok_or_else(|| EngineError::new(ErrorClass::InvalidPath, "Invalid local path."))?;
            let desired = target
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| EngineError::new(ErrorClass::InvalidPath, "Invalid filename."))?;
            let existing: Vec<String> = std::fs::read_dir(parent)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect();
            let next_name = resolve_conflict_name(&existing, desired);
            Ok(Some(parent.join(next_name)))
        }
    }
}
