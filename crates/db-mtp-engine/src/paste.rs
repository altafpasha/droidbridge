use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, BufWriter};

use crate::error::{EngineError, ErrorClass};
use crate::manager::MtpManager;
use crate::path::{VirtualPath, resolve_conflict_name, validate_segment};
use crate::types::{
    ConflictPolicy, ConflictProbeItem, EntryKind, PasteRequest, PasteResult, TransferDirection,
    TransferEndpoint, TransferRecord, TransferRequest, TransferState,
};

#[derive(Clone, Debug)]
struct FolderCleanupTarget {
    source: TransferEndpoint,
    transfer_ids: Vec<String>,
    blocked_by_skip: bool,
}

impl MtpManager {
    pub async fn probe_conflicts(
        &self,
        req: &PasteRequest,
    ) -> Result<Vec<ConflictProbeItem>, EngineError> {
        let mut conflicts = Vec::new();
        for item in &req.items {
            self.probe_entry_conflicts(item, &req.destination, &mut conflicts)
                .await?;
        }
        Ok(conflicts)
    }

    async fn probe_entry_conflicts(
        &self,
        source: &TransferEndpoint,
        dest_parent: &TransferEndpoint,
        out: &mut Vec<ConflictProbeItem>,
    ) -> Result<(), EngineError> {
        let (name, src_is_dir) = self.endpoint_info(source).await?;
        let dst_siblings = self.list_endpoint_map(dest_parent).await?;
        let Some((dst_actual_name, dst_is_dir)) = dst_siblings.get(&name.to_lowercase()).cloned()
        else {
            return Ok(());
        };

        out.push(ConflictProbeItem {
            name: name.clone(),
            source_is_dir: src_is_dir,
            destination_exists: true,
            destination_is_dir: dst_is_dir,
        });

        if src_is_dir && dst_is_dir {
            let children = self.list_endpoint_children(source).await?;
            let nested_dst = join_endpoint(dest_parent, &dst_actual_name)?;
            let mut stack: Vec<(TransferEndpoint, TransferEndpoint)> = children
                .into_iter()
                .map(|c| (c, nested_dst.clone()))
                .collect();
            while let Some((child_src, child_dst_parent)) = stack.pop() {
                let (c_name, c_is_dir) = self.endpoint_info(&child_src).await?;
                let c_siblings = self.list_endpoint_map(&child_dst_parent).await?;
                if let Some((c_dst_name, c_dst_is_dir)) = c_siblings.get(&c_name.to_lowercase()) {
                    out.push(ConflictProbeItem {
                        name: c_name.clone(),
                        source_is_dir: c_is_dir,
                        destination_exists: true,
                        destination_is_dir: *c_dst_is_dir,
                    });
                    if c_is_dir && *c_dst_is_dir {
                        let sub_dst = join_endpoint(&child_dst_parent, c_dst_name)?;
                        for sub_child in self.list_endpoint_children(&child_src).await? {
                            stack.push((sub_child, sub_dst.clone()));
                        }
                    }
                }
            }
        }

        Ok(())
    }

    pub async fn paste(self: &Arc<Self>, req: PasteRequest) -> Result<PasteResult, EngineError> {
        if req.items.is_empty() {
            return Ok(PasteResult {
                transfers: Vec::new(),
                created_dirs: 0,
                skipped: 0,
                warnings: Vec::new(),
            });
        }

        self.ensure_directory_endpoint(&req.destination).await?;

        let mut result = PasteResult {
            transfers: Vec::new(),
            created_dirs: 0,
            skipped: 0,
            warnings: Vec::new(),
        };
        let mut cleanups: Vec<FolderCleanupTarget> = Vec::new();

        for item in &req.items {
            self.validate_no_self_paste(item, &req.destination).await?;
            let (name, is_dir) = self.endpoint_info(item).await?;
            if is_dir {
                let mut folder_tx_ids = Vec::new();
                let mut blocked_by_skip = false;
                self.copy_directory_iterative(
                    item.clone(),
                    &name,
                    req.destination.clone(),
                    req.conflict_policy,
                    req.cut,
                    &mut result,
                    &mut folder_tx_ids,
                    &mut blocked_by_skip,
                )
                .await?;
                if req.cut && !blocked_by_skip {
                    cleanups.push(FolderCleanupTarget {
                        source: item.clone(),
                        transfer_ids: folder_tx_ids,
                        blocked_by_skip,
                    });
                }
            } else {
                let skipped_before = result.skipped;
                let tx = self
                    .dispatch_file_transfer(
                        item,
                        &name,
                        &req.destination,
                        req.conflict_policy,
                        req.cut,
                        &mut result,
                    )
                    .await?;
                if let Some(rec) = tx {
                    result.transfers.push(rec);
                } else if result.skipped == skipped_before {
                    // Local-to-local non-MTP transfer completed synchronously without skipped count bump
                }
            }
        }

        if !cleanups.is_empty() {
            let mgr = Arc::clone(self);
            tokio::spawn(async move {
                mgr.finalize_cut_folders(cleanups).await;
            });
        }

        Ok(result)
    }

    async fn validate_no_self_paste(
        &self,
        source: &TransferEndpoint,
        dest_parent: &TransferEndpoint,
    ) -> Result<(), EngineError> {
        match (source, dest_parent) {
            (TransferEndpoint::Local { path: s }, TransferEndpoint::Local { path: d }) => {
                let src = tokio::fs::canonicalize(s)
                    .await
                    .unwrap_or_else(|_| PathBuf::from(s));
                let dst = tokio::fs::canonicalize(d)
                    .await
                    .unwrap_or_else(|_| PathBuf::from(d));
                if dst == src || dst.starts_with(&src) {
                    return Err(EngineError::new(
                        ErrorClass::InvalidPath,
                        "Cannot paste a folder into itself.",
                    ));
                }
            }
            (
                TransferEndpoint::Android {
                    device_id: s_dev,
                    path: s_path,
                },
                TransferEndpoint::Android {
                    device_id: d_dev,
                    path: d_path,
                },
            ) if s_dev == d_dev => {
                let sv = VirtualPath::parse(s_path)?.canonical().to_lowercase();
                let dv = VirtualPath::parse(d_path)?.canonical().to_lowercase();
                if dv == sv || dv.starts_with(&format!("{sv}/")) {
                    return Err(EngineError::new(
                        ErrorClass::InvalidPath,
                        "Cannot paste a folder into itself.",
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }

    async fn endpoint_info(&self, ep: &TransferEndpoint) -> Result<(String, bool), EngineError> {
        match ep {
            TransferEndpoint::Local { path } => {
                let pb = PathBuf::from(path);
                if !pb.is_absolute() {
                    return Err(EngineError::new(
                        ErrorClass::InvalidPath,
                        "Local path must be absolute.",
                    ));
                }
                let meta = tokio::fs::metadata(&pb)
                    .await
                    .map_err(EngineError::from_io)?;
                let name = pb
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| {
                        EngineError::new(ErrorClass::InvalidPath, "Invalid local item name.")
                    })?;
                Ok((name, meta.is_dir()))
            }
            TransferEndpoint::Android { device_id, path } => {
                let vpath = VirtualPath::parse(path)?;
                if vpath.segments.is_empty() {
                    return Ok((vpath.storage_key, true));
                }
                let entry = self.stat(device_id, &vpath.canonical()).await?;
                Ok((entry.name, entry.kind == EntryKind::Directory))
            }
        }
    }

    async fn ensure_directory_endpoint(&self, ep: &TransferEndpoint) -> Result<(), EngineError> {
        match ep {
            TransferEndpoint::Local { path } => {
                let pb = PathBuf::from(path);
                if !pb.is_absolute() {
                    return Err(EngineError::new(
                        ErrorClass::InvalidPath,
                        "Destination path must be absolute.",
                    ));
                }
                if !pb.is_dir() {
                    return Err(EngineError::new(
                        ErrorClass::InvalidPath,
                        format!("Destination '{}' is not a directory.", pb.display()),
                    ));
                }
                Ok(())
            }
            TransferEndpoint::Android { device_id, path } => {
                let vpath = VirtualPath::parse(path)?;
                if vpath.segments.is_empty() {
                    let _ = self.list(device_id, &vpath.storage_key).await?;
                    return Ok(());
                }
                let entry = self.stat(device_id, &vpath.canonical()).await?;
                if entry.kind != EntryKind::Directory {
                    return Err(EngineError::new(
                        ErrorClass::InvalidPath,
                        format!("Destination '{}' is not a folder.", vpath.canonical()),
                    ));
                }
                Ok(())
            }
        }
    }

    async fn list_endpoint_map(
        &self,
        ep: &TransferEndpoint,
    ) -> Result<HashMap<String, (String, bool)>, EngineError> {
        let mut out = HashMap::new();
        match ep {
            TransferEndpoint::Local { path } => {
                let mut rd = tokio::fs::read_dir(path)
                    .await
                    .map_err(EngineError::from_io)?;
                while let Some(entry) = rd.next_entry().await.map_err(EngineError::from_io)? {
                    if let Ok(name) = entry.file_name().into_string() {
                        let is_dir = entry.file_type().await.map(|t| t.is_dir()).unwrap_or(false);
                        out.insert(name.to_lowercase(), (name, is_dir));
                    }
                }
            }
            TransferEndpoint::Android { device_id, path } => {
                for entry in self.list(device_id, path).await? {
                    out.insert(
                        entry.name.to_lowercase(),
                        (entry.name, entry.kind == EntryKind::Directory),
                    );
                }
            }
        }
        Ok(out)
    }

    async fn list_endpoint_children(
        &self,
        ep: &TransferEndpoint,
    ) -> Result<Vec<TransferEndpoint>, EngineError> {
        let mut children = Vec::new();
        match ep {
            TransferEndpoint::Local { path } => {
                let mut rd = tokio::fs::read_dir(path)
                    .await
                    .map_err(EngineError::from_io)?;
                while let Some(entry) = rd.next_entry().await.map_err(EngineError::from_io)? {
                    children.push(TransferEndpoint::Local {
                        path: entry.path().to_string_lossy().into_owned(),
                    });
                }
            }
            TransferEndpoint::Android { device_id, path } => {
                for entry in self.list(device_id, path).await? {
                    children.push(TransferEndpoint::Android {
                        device_id: device_id.clone(),
                        path: entry.path,
                    });
                }
            }
        }
        Ok(children)
    }

    #[allow(clippy::too_many_arguments)]
    async fn copy_directory_iterative(
        self: &Arc<Self>,
        root_src: TransferEndpoint,
        root_name: &str,
        root_dst_parent: TransferEndpoint,
        policy: ConflictPolicy,
        cut: bool,
        result: &mut PasteResult,
        folder_tx_ids: &mut Vec<String>,
        blocked_by_skip: &mut bool,
    ) -> Result<(), EngineError> {
        let mut stack: Vec<(TransferEndpoint, String, TransferEndpoint)> =
            vec![(root_src, root_name.to_string(), root_dst_parent)];

        while let Some((src_dir, folder_name, dst_parent)) = stack.pop() {
            let siblings = self.list_endpoint_map(&dst_parent).await?;
            let existing = siblings.get(&folder_name.to_lowercase()).cloned();
            let target_folder = match (existing, policy) {
                (Some(_), ConflictPolicy::Fail) => {
                    return Err(EngineError::new(
                        ErrorClass::AlreadyExists,
                        format!("Folder '{folder_name}' already exists at destination."),
                    ));
                }
                (Some(_), ConflictPolicy::Skip) => {
                    result.skipped += 1;
                    *blocked_by_skip = true;
                    continue;
                }
                (Some((existing_name, false)), ConflictPolicy::Overwrite) => {
                    return Err(EngineError::new(
                        ErrorClass::AlreadyExists,
                        format!(
                            "Cannot replace file '{existing_name}' with folder '{folder_name}'."
                        ),
                    ));
                }
                (Some((existing_name, true)), ConflictPolicy::Overwrite) => {
                    join_endpoint(&dst_parent, &existing_name)?
                }
                (Some(_), ConflictPolicy::Rename) => {
                    let names: Vec<String> = siblings.into_values().map(|(n, _)| n).collect();
                    let next_name = resolve_conflict_name(&names, &folder_name);
                    self.create_dir_at(&dst_parent, &next_name, result).await?
                }
                (None, _) => {
                    self.create_dir_at(&dst_parent, &folder_name, result)
                        .await?
                }
            };

            let children = self.list_endpoint_children(&src_dir).await?;
            for child in children {
                let (c_name, c_is_dir) = self.endpoint_info(&child).await?;
                if c_is_dir {
                    stack.push((child, c_name, target_folder.clone()));
                } else {
                    let before_skip = result.skipped;
                    if let Some(rec) = self
                        .dispatch_file_transfer(
                            &child,
                            &c_name,
                            &target_folder,
                            policy,
                            cut,
                            result,
                        )
                        .await?
                    {
                        folder_tx_ids.push(rec.id.clone());
                        result.transfers.push(rec);
                    } else if result.skipped > before_skip {
                        *blocked_by_skip = true;
                    }
                }
            }
        }
        Ok(())
    }

    async fn create_dir_at(
        &self,
        parent: &TransferEndpoint,
        name: &str,
        result: &mut PasteResult,
    ) -> Result<TransferEndpoint, EngineError> {
        let target = join_endpoint(parent, name)?;
        match &target {
            TransferEndpoint::Local { path } => {
                tokio::fs::create_dir_all(path)
                    .await
                    .map_err(EngineError::from_io)?;
            }
            TransferEndpoint::Android { device_id, path } => {
                self.create_directory(device_id, path).await?;
            }
        }
        result.created_dirs += 1;
        Ok(target)
    }

    async fn dispatch_file_transfer(
        self: &Arc<Self>,
        source: &TransferEndpoint,
        name: &str,
        dest_parent: &TransferEndpoint,
        policy: ConflictPolicy,
        cut: bool,
        result: &mut PasteResult,
    ) -> Result<Option<TransferRecord>, EngineError> {
        match (source, dest_parent) {
            (
                TransferEndpoint::Android {
                    device_id,
                    path: remote_path,
                },
                TransferEndpoint::Local { path: local_dir },
            ) => {
                let dst_path = Path::new(local_dir).join(name);
                let rec = self
                    .start_transfer(TransferRequest {
                        device_id: device_id.clone(),
                        source_device_id: None,
                        direction: TransferDirection::Download,
                        local_path: dst_path.to_string_lossy().into_owned(),
                        remote_path: remote_path.clone(),
                        source_remote_path: None,
                        conflict_policy: policy,
                        cut,
                    })
                    .await?;
                Ok(Some(rec))
            }
            (
                TransferEndpoint::Local { path: local_path },
                TransferEndpoint::Android {
                    device_id,
                    path: remote_dir,
                },
            ) => {
                let remote_target = VirtualPath::parse(remote_dir)?.join(name)?.canonical();
                let rec = self
                    .start_transfer(TransferRequest {
                        device_id: device_id.clone(),
                        source_device_id: None,
                        direction: TransferDirection::Upload,
                        local_path: local_path.clone(),
                        remote_path: remote_target,
                        source_remote_path: None,
                        conflict_policy: policy,
                        cut,
                    })
                    .await?;
                Ok(Some(rec))
            }
            (
                TransferEndpoint::Android {
                    device_id: src_dev,
                    path: src_path,
                },
                TransferEndpoint::Android {
                    device_id: dst_dev,
                    path: dst_dir,
                },
            ) => {
                let remote_target = VirtualPath::parse(dst_dir)?.join(name)?.canonical();
                let rec = self
                    .start_transfer(TransferRequest {
                        device_id: dst_dev.clone(),
                        source_device_id: Some(src_dev.clone()),
                        direction: TransferDirection::DeviceToDevice,
                        local_path: src_path.clone(),
                        remote_path: remote_target,
                        source_remote_path: Some(src_path.clone()),
                        conflict_policy: policy,
                        cut,
                    })
                    .await?;
                Ok(Some(rec))
            }
            (
                TransferEndpoint::Local { path: src_path },
                TransferEndpoint::Local { path: dst_dir },
            ) => {
                let target = Path::new(dst_dir).join(name);
                let resolved = match resolve_local_copy_target(&target, policy)? {
                    Some(p) => p,
                    None => {
                        result.skipped += 1;
                        return Ok(None);
                    }
                };
                if resolved == Path::new(src_path) {
                    return Ok(None);
                }
                if cut {
                    if tokio::fs::rename(src_path, &resolved).await.is_err() {
                        stream_copy_local_file(Path::new(src_path), &resolved).await?;
                        if let Err(e) = tokio::fs::remove_file(src_path).await {
                            result.warnings.push(format!(
                                "Copied '{}', but could not remove source file: {e}",
                                name
                            ));
                        }
                    }
                } else {
                    stream_copy_local_file(Path::new(src_path), &resolved).await?;
                }
                Ok(None)
            }
        }
    }

    async fn finalize_cut_folders(self: Arc<Self>, targets: Vec<FolderCleanupTarget>) {
        for target in targets {
            if target.blocked_by_skip {
                continue;
            }
            let pending: HashSet<String> = target.transfer_ids.iter().cloned().collect();
            let mut all_ok = true;

            if !pending.is_empty() {
                for _ in 0..72_000 {
                    let mut done = true;
                    all_ok = true;
                    for id in &pending {
                        match self.get_transfer(id).await {
                            Ok(rec) => match rec.state {
                                TransferState::Queued | TransferState::Running => {
                                    done = false;
                                    break;
                                }
                                TransferState::Completed => {
                                    if !rec.verified || !rec.source_deleted || rec.warning.is_some()
                                    {
                                        all_ok = false;
                                    }
                                }
                                TransferState::Failed | TransferState::Cancelled => {
                                    all_ok = false;
                                }
                            },
                            Err(_) => {
                                all_ok = false;
                            }
                        }
                    }
                    if done {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }

            if !all_ok {
                continue;
            }

            match &target.source {
                TransferEndpoint::Local { path } => {
                    if is_local_dir_empty_of_files(Path::new(path)).await {
                        let _ = tokio::fs::remove_dir_all(path).await;
                    }
                }
                TransferEndpoint::Android { device_id, path } => {
                    if self.is_android_dir_empty_of_files(device_id, path).await {
                        let _ = self.delete(device_id, path).await;
                    }
                }
            }
        }
    }

    async fn is_android_dir_empty_of_files(&self, device_id: &str, root: &str) -> bool {
        let mut stack = vec![root.to_string()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = self.list(device_id, &dir).await else {
                return false;
            };
            for entry in entries {
                if entry.kind == EntryKind::Directory {
                    stack.push(entry.path);
                } else {
                    return false;
                }
            }
        }
        true
    }
}

async fn is_local_dir_empty_of_files(root: &Path) -> bool {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(mut rd) = tokio::fs::read_dir(&dir).await else {
            return false;
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            let Ok(ft) = entry.file_type().await else {
                return false;
            };
            if ft.is_dir() {
                stack.push(entry.path());
            } else {
                return false;
            }
        }
    }
    true
}

fn join_endpoint(ep: &TransferEndpoint, segment: &str) -> Result<TransferEndpoint, EngineError> {
    validate_segment(segment)?;
    match ep {
        TransferEndpoint::Local { path } => Ok(TransferEndpoint::Local {
            path: Path::new(path).join(segment).to_string_lossy().into_owned(),
        }),
        TransferEndpoint::Android { device_id, path } => Ok(TransferEndpoint::Android {
            device_id: device_id.clone(),
            path: VirtualPath::parse(path)?.join(segment)?.canonical(),
        }),
    }
}

fn resolve_local_copy_target(
    target: &Path,
    policy: ConflictPolicy,
) -> Result<Option<PathBuf>, EngineError> {
    if !target.exists() {
        return Ok(Some(target.to_path_buf()));
    }
    match policy {
        ConflictPolicy::Fail => Err(EngineError::new(
            ErrorClass::AlreadyExists,
            format!("Local file '{}' already exists.", target.display()),
        )),
        ConflictPolicy::Skip => Ok(None),
        ConflictPolicy::Overwrite => {
            if target.is_dir() {
                return Err(EngineError::new(
                    ErrorClass::AlreadyExists,
                    format!(
                        "Cannot overwrite folder '{}' with a file.",
                        target.display()
                    ),
                ));
            }
            Ok(Some(target.to_path_buf()))
        }
        ConflictPolicy::Rename => {
            let parent = target
                .parent()
                .ok_or_else(|| EngineError::new(ErrorClass::InvalidPath, "Invalid path."))?;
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
            Ok(Some(parent.join(resolve_conflict_name(&existing, desired))))
        }
    }
}

async fn stream_copy_local_file(src: &Path, dst: &Path) -> Result<(), EngineError> {
    let src_len = tokio::fs::metadata(src)
        .await
        .map_err(EngineError::from_io)?
        .len();
    let part = dst.with_file_name(format!(
        ".{}.dbcopy.{}",
        dst.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
        std::process::id()
    ));
    let mut reader = tokio::fs::File::open(src)
        .await
        .map_err(EngineError::from_io)?;
    let file = tokio::fs::File::create(&part)
        .await
        .map_err(EngineError::from_io)?;
    let mut writer = BufWriter::with_capacity(256 * 1024, file);
    let mut buf = vec![0u8; 256 * 1024];
    let mut copied = 0u64;
    loop {
        let n = reader.read(&mut buf).await.map_err(EngineError::from_io)?;
        if n == 0 {
            break;
        }
        writer
            .write_all(&buf[..n])
            .await
            .map_err(EngineError::from_io)?;
        copied = copied.saturating_add(n as u64);
    }
    writer.flush().await.map_err(EngineError::from_io)?;
    drop(writer);
    if copied != src_len {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(EngineError::new(
            ErrorClass::Io,
            "Local copy size mismatch.",
        ));
    }
    tokio::fs::rename(&part, dst)
        .await
        .map_err(EngineError::from_io)?;
    Ok(())
}
