use std::time::Duration;

use db_mtp_engine::MtpManager;
use db_mtp_engine::error::ErrorClass;
use db_mtp_engine::types::{
    ConflictPolicy, DeviceState, EntryKind, PasteRequest, TransferDirection, TransferEndpoint,
    TransferRequest, TransferState,
};
use mtp_rs::virtual_device::{
    VirtualDeviceConfig, VirtualStorageConfig, register_virtual_device, rekey_virtual_object,
    unregister_virtual_device,
};
use sha2::{Digest, Sha256};

struct VirtualDeviceGuard {
    location_id: u64,
}

impl Drop for VirtualDeviceGuard {
    fn drop(&mut self) {
        unregister_virtual_device(self.location_id);
    }
}

fn sha256_bytes(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    format!("{:x}", h.finalize())
}

async fn wait_transfer(mgr: &MtpManager, id: &str) -> db_mtp_engine::TransferRecord {
    for _ in 0..200 {
        let rec = mgr.get_transfer(id).await.unwrap();
        if matches!(
            rec.state,
            TransferState::Completed | TransferState::Failed | TransferState::Cancelled
        ) {
            return rec;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("transfer {id} did not finish in time");
}

#[tokio::test]
async fn virtual_device_crud_stale_handle_and_disconnect_lifecycle() {
    let internal = tempfile::tempdir().unwrap();
    let sdcard = tempfile::tempdir().unwrap();
    let serial = "db-test-crud-001";

    std::fs::create_dir_all(internal.path().join("DCIM/Camera")).unwrap();
    std::fs::write(internal.path().join("DCIM/Camera/hello.txt"), b"hello mtp").unwrap();
    std::fs::write(sdcard.path().join("music.mp3"), b"mp3data").unwrap();

    let info = register_virtual_device(&VirtualDeviceConfig {
        manufacturer: "Google".into(),
        model: "Pixel Test".into(),
        serial: serial.into(),
        storages: vec![
            VirtualStorageConfig {
                description: "Internal shared storage".into(),
                capacity: 64 * 1024 * 1024,
                backing_dir: internal.path().to_path_buf(),
                read_only: false,
            },
            VirtualStorageConfig {
                description: "SD Card".into(),
                capacity: 32 * 1024 * 1024,
                backing_dir: sdcard.path().to_path_buf(),
                read_only: false,
            },
        ],
        event_poll_interval: Duration::ZERO,
        watch_backing_dirs: false,
        ..Default::default()
    });
    let guard = VirtualDeviceGuard {
        location_id: info.location_id,
    };

    let dl_dir = tempfile::tempdir().unwrap();
    let mgr = MtpManager::new(dl_dir.path().to_path_buf());

    let devices = mgr.refresh_devices().await.unwrap();
    let dev = devices
        .iter()
        .find(|d| d.id == serial)
        .expect("virtual device listed");
    assert_eq!(dev.state, DeviceState::Available);

    let details = mgr.connect(serial).await.unwrap();
    assert_eq!(details.device.state, DeviceState::Ready);
    assert_eq!(details.storages.len(), 2);

    let s0 = &details.storages[0].storage_key;
    let s1 = &details.storages[1].storage_key;

    let root_entries = mgr.list(serial, s0).await.unwrap();
    assert_eq!(root_entries.len(), 1);
    assert_eq!(root_entries[0].name, "DCIM");
    assert_eq!(root_entries[0].kind, EntryKind::Directory);

    let sd_entries = mgr.list(serial, s1).await.unwrap();
    assert_eq!(sd_entries.len(), 1);
    assert_eq!(sd_entries[0].name, "music.mp3");

    // Create directory, rename, stat, and recursive delete
    let created = mgr
        .create_directory(serial, &format!("{s0}/Documents"))
        .await
        .unwrap();
    assert_eq!(created.kind, EntryKind::Directory);
    assert_eq!(created.name, "Documents");

    let renamed = mgr
        .rename(serial, &format!("{s0}/Documents"), "WorkDocs")
        .await
        .unwrap();
    assert_eq!(renamed.name, "WorkDocs");
    assert!(internal.path().join("WorkDocs").is_dir());

    // Simulate Android MediaProvider handle re-keying while path cache is warm
    let _ = mgr
        .list(serial, &format!("{s0}/DCIM/Camera"))
        .await
        .unwrap();
    let rekeyed = rekey_virtual_object(serial, std::path::Path::new("DCIM/Camera/hello.txt"));
    assert!(rekeyed.is_some());
    let stat_after_rekey = mgr
        .stat(serial, &format!("{s0}/DCIM/Camera/hello.txt"))
        .await
        .unwrap();
    assert_eq!(stat_after_rekey.size, 9);

    // Put nested file and verify recursive delete removes non-empty folder
    std::fs::write(internal.path().join("WorkDocs/note.txt"), b"note").unwrap();
    mgr.delete(serial, &format!("{s0}/WorkDocs")).await.unwrap();
    assert!(!internal.path().join("WorkDocs").exists());

    // Unregistering device marks it disconnected on next refresh
    drop(guard);
    let after = mgr.refresh_devices().await.unwrap();
    let gone = after.iter().find(|d| d.id == serial).unwrap();
    assert_eq!(gone.state, DeviceState::Disconnected);
    let err = mgr.list(serial, s0).await.unwrap_err();
    assert_eq!(err.class, ErrorClass::DeviceDisconnected);
}

#[tokio::test]
async fn streaming_large_file_upload_download_and_conflicts() {
    let internal = tempfile::tempdir().unwrap();
    let local_dir = tempfile::tempdir().unwrap();
    let serial = "db-test-stream-002";

    let info = register_virtual_device(&VirtualDeviceConfig {
        manufacturer: "Samsung".into(),
        model: "Galaxy Test".into(),
        serial: serial.into(),
        storages: vec![VirtualStorageConfig {
            description: "Internal Storage".into(),
            capacity: 256 * 1024 * 1024,
            backing_dir: internal.path().to_path_buf(),
            read_only: false,
        }],
        event_poll_interval: Duration::ZERO,
        watch_backing_dirs: false,
        ..Default::default()
    });
    let _guard = VirtualDeviceGuard {
        location_id: info.location_id,
    };

    let mgr = MtpManager::new(local_dir.path().to_path_buf());
    mgr.refresh_devices().await.unwrap();
    let details = mgr.connect(serial).await.unwrap();
    let s0 = details.storages[0].storage_key.clone();

    // Create a 10 MiB deterministic file locally
    let mut payload = Vec::with_capacity(10 * 1024 * 1024);
    for i in 0..(10 * 1024 * 1024) {
        payload.push(((i * 31 + 7) % 251) as u8);
    }
    let expected_hash = sha256_bytes(&payload);
    let src_path = local_dir.path().join("big-video.bin");
    std::fs::write(&src_path, &payload).unwrap();

    // Upload streaming
    let up_tx = mgr
        .start_transfer(TransferRequest {
            device_id: serial.into(),
            direction: TransferDirection::Upload,
            local_path: src_path.to_string_lossy().into_owned(),
            remote_path: format!("{s0}/big-video.bin"),
            conflict_policy: ConflictPolicy::Fail,
            ..Default::default()
        })
        .await
        .unwrap();
    let up_done = wait_transfer(&mgr, &up_tx.id).await;
    assert_eq!(
        up_done.state,
        TransferState::Completed,
        "err={:?}",
        up_done.error
    );
    assert_eq!(up_done.bytes_transferred, payload.len() as u64);

    // Verify conflict policy Rename uploads as "big-video (1).bin"
    let up_rename = mgr
        .start_transfer(TransferRequest {
            device_id: serial.into(),
            direction: TransferDirection::Upload,
            local_path: src_path.to_string_lossy().into_owned(),
            remote_path: format!("{s0}/big-video.bin"),
            conflict_policy: ConflictPolicy::Rename,
            ..Default::default()
        })
        .await
        .unwrap();
    let up_rename_done = wait_transfer(&mgr, &up_rename.id).await;
    assert_eq!(up_rename_done.state, TransferState::Completed);
    assert!(internal.path().join("big-video (1).bin").is_file());

    // Download streaming back to a new local path and check exact SHA-256
    let dst_path = local_dir.path().join("downloaded.bin");
    let dl_tx = mgr
        .start_transfer(TransferRequest {
            device_id: serial.into(),
            direction: TransferDirection::Download,
            local_path: dst_path.to_string_lossy().into_owned(),
            remote_path: format!("{s0}/big-video.bin"),
            conflict_policy: ConflictPolicy::Fail,
            ..Default::default()
        })
        .await
        .unwrap();
    let dl_done = wait_transfer(&mgr, &dl_tx.id).await;
    assert_eq!(
        dl_done.state,
        TransferState::Completed,
        "err={:?}",
        dl_done.error
    );
    let actual_bytes = std::fs::read(&dst_path).unwrap();
    assert_eq!(sha256_bytes(&actual_bytes), expected_hash);

    // List and clear finished transfers
    assert_eq!(mgr.list_transfers().await.len(), 3);
    assert_eq!(mgr.clear_finished_transfers().await, 3);
    assert_eq!(mgr.list_transfers().await.len(), 0);
}

#[tokio::test]
async fn transfer_cancellation_cleans_up_partial_download() {
    let internal = tempfile::tempdir().unwrap();
    let local_dir = tempfile::tempdir().unwrap();
    let serial = "db-test-cancel-003";

    // Create a 32 MiB file on the virtual device so cancellation catches it cleanly or immediately
    let big = vec![0xABu8; 32 * 1024 * 1024];
    std::fs::write(internal.path().join("archive.bin"), &big).unwrap();

    let info = register_virtual_device(&VirtualDeviceConfig {
        manufacturer: "OnePlus".into(),
        model: "Cancel Test".into(),
        serial: serial.into(),
        storages: vec![VirtualStorageConfig {
            description: "Internal Storage".into(),
            capacity: 256 * 1024 * 1024,
            backing_dir: internal.path().to_path_buf(),
            read_only: false,
        }],
        event_poll_interval: Duration::ZERO,
        watch_backing_dirs: false,
        ..Default::default()
    });
    let _guard = VirtualDeviceGuard {
        location_id: info.location_id,
    };

    let mgr = MtpManager::new(local_dir.path().to_path_buf());
    mgr.refresh_devices().await.unwrap();
    let details = mgr.connect(serial).await.unwrap();
    let s0 = details.storages[0].storage_key.clone();

    let dst = local_dir.path().join("cancelled.bin");
    let tx = mgr
        .start_transfer(TransferRequest {
            device_id: serial.into(),
            direction: TransferDirection::Download,
            local_path: dst.to_string_lossy().into_owned(),
            remote_path: format!("{s0}/archive.bin"),
            conflict_policy: ConflictPolicy::Overwrite,
            ..Default::default()
        })
        .await
        .unwrap();
    let _ = mgr.cancel_transfer(&tx.id).await.unwrap();
    let final_rec = wait_transfer(&mgr, &tx.id).await;
    // Fast local virtual device may either cancel mid-stream or complete before cancel arrives;
    // if cancelled, final file and .dbpart must not remain.
    if final_rec.state == TransferState::Cancelled {
        assert!(!dst.exists());
        let leftover_parts = std::fs::read_dir(local_dir.path())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".dbpart."));
        assert!(!leftover_parts);
    } else {
        assert_eq!(final_rec.state, TransferState::Completed);
    }
}

#[tokio::test]
async fn paste_recursive_folders_empty_dirs_conflicts_cut_and_retry() {
    let internal = tempfile::tempdir().unwrap();
    let mac_src = tempfile::tempdir().unwrap();
    let mac_dst = tempfile::tempdir().unwrap();
    let serial = "db-test-paste-004";

    // Build Android tree with nested folders and an empty folder
    std::fs::create_dir_all(internal.path().join("Album/Sub")).unwrap();
    std::fs::create_dir_all(internal.path().join("EmptyPhoneDir")).unwrap();
    std::fs::write(internal.path().join("Album/cover.jpg"), b"cover-bytes").unwrap();
    std::fs::write(internal.path().join("Album/Sub/shot.jpg"), b"shot-bytes").unwrap();
    std::fs::write(internal.path().join("single.txt"), b"single-file").unwrap();

    // Build Mac tree with nested folders and an empty folder
    std::fs::create_dir_all(mac_src.path().join("MacDocs/Nested")).unwrap();
    std::fs::create_dir_all(mac_src.path().join("MacEmpty")).unwrap();
    std::fs::write(mac_src.path().join("MacDocs/notes.md"), b"mac-notes").unwrap();
    std::fs::write(
        mac_src.path().join("MacDocs/Nested/spec.txt"),
        b"nested-spec",
    )
    .unwrap();
    std::fs::write(mac_src.path().join("local-move.bin"), b"move-payload").unwrap();

    let info = register_virtual_device(&VirtualDeviceConfig {
        manufacturer: "OnePlus".into(),
        model: "13R Test".into(),
        serial: serial.into(),
        storages: vec![VirtualStorageConfig {
            description: "Internal Storage".into(),
            capacity: 256 * 1024 * 1024,
            backing_dir: internal.path().to_path_buf(),
            read_only: false,
        }],
        event_poll_interval: Duration::ZERO,
        watch_backing_dirs: false,
        ..Default::default()
    });
    let _guard = VirtualDeviceGuard {
        location_id: info.location_id,
    };

    let mgr = MtpManager::new(mac_dst.path().to_path_buf());
    mgr.refresh_devices().await.unwrap();
    let details = mgr.connect(serial).await.unwrap();
    let s0 = details.storages[0].storage_key.clone();

    // 1. Copy Android multi-item (file + recursive folder + empty folder) -> Mac
    let res = mgr
        .paste(PasteRequest {
            items: vec![
                TransferEndpoint::Android {
                    device_id: serial.into(),
                    path: format!("{s0}/Album"),
                },
                TransferEndpoint::Android {
                    device_id: serial.into(),
                    path: format!("{s0}/EmptyPhoneDir"),
                },
                TransferEndpoint::Android {
                    device_id: serial.into(),
                    path: format!("{s0}/single.txt"),
                },
            ],
            destination: TransferEndpoint::Local {
                path: mac_dst.path().to_string_lossy().into_owned(),
            },
            cut: false,
            conflict_policy: ConflictPolicy::Fail,
        })
        .await
        .unwrap();
    assert_eq!(res.created_dirs, 3);
    assert_eq!(res.transfers.len(), 3);
    for t in &res.transfers {
        let done = wait_transfer(&mgr, &t.id).await;
        assert_eq!(done.state, TransferState::Completed, "err={:?}", done.error);
        assert!(done.verified);
        assert!(!done.source_deleted);
    }
    assert_eq!(
        std::fs::read(mac_dst.path().join("Album/cover.jpg")).unwrap(),
        b"cover-bytes"
    );
    assert_eq!(
        std::fs::read(mac_dst.path().join("Album/Sub/shot.jpg")).unwrap(),
        b"shot-bytes"
    );
    assert!(mac_dst.path().join("EmptyPhoneDir").is_dir());
    assert_eq!(
        std::fs::read(mac_dst.path().join("single.txt")).unwrap(),
        b"single-file"
    );

    // 2. Probe conflict and test Keep Both (Rename) + Skip without overwriting original
    std::fs::write(mac_dst.path().join("single.txt"), b"existing-mac-version").unwrap();
    let probe = mgr
        .probe_conflicts(&PasteRequest {
            items: vec![
                TransferEndpoint::Android {
                    device_id: serial.into(),
                    path: format!("{s0}/single.txt"),
                },
                TransferEndpoint::Android {
                    device_id: serial.into(),
                    path: format!("{s0}/Album"),
                },
            ],
            destination: TransferEndpoint::Local {
                path: mac_dst.path().to_string_lossy().into_owned(),
            },
            cut: false,
            conflict_policy: ConflictPolicy::Fail,
        })
        .await
        .unwrap();
    assert!(probe.iter().any(|c| c.name == "single.txt"));
    assert!(probe.iter().any(|c| c.name == "cover.jpg"));

    let rename_res = mgr
        .paste(PasteRequest {
            items: vec![TransferEndpoint::Android {
                device_id: serial.into(),
                path: format!("{s0}/single.txt"),
            }],
            destination: TransferEndpoint::Local {
                path: mac_dst.path().to_string_lossy().into_owned(),
            },
            cut: false,
            conflict_policy: ConflictPolicy::Rename,
        })
        .await
        .unwrap();
    let renamed_done = wait_transfer(&mgr, &rename_res.transfers[0].id).await;
    assert_eq!(renamed_done.state, TransferState::Completed);
    assert_eq!(
        std::fs::read(mac_dst.path().join("single.txt")).unwrap(),
        b"existing-mac-version"
    );
    assert_eq!(
        std::fs::read(mac_dst.path().join("single (1).txt")).unwrap(),
        b"single-file"
    );

    // 3. Copy Mac recursive folder + empty folder -> Android
    let up_res = mgr
        .paste(PasteRequest {
            items: vec![
                TransferEndpoint::Local {
                    path: mac_src
                        .path()
                        .join("MacDocs")
                        .to_string_lossy()
                        .into_owned(),
                },
                TransferEndpoint::Local {
                    path: mac_src
                        .path()
                        .join("MacEmpty")
                        .to_string_lossy()
                        .into_owned(),
                },
            ],
            destination: TransferEndpoint::Android {
                device_id: serial.into(),
                path: s0.clone(),
            },
            cut: false,
            conflict_policy: ConflictPolicy::Fail,
        })
        .await
        .unwrap();
    assert_eq!(up_res.created_dirs, 3);
    assert_eq!(up_res.transfers.len(), 2);
    for t in &up_res.transfers {
        let done = wait_transfer(&mgr, &t.id).await;
        assert_eq!(done.state, TransferState::Completed, "err={:?}", done.error);
        assert!(done.verified);
    }
    assert_eq!(
        std::fs::read(internal.path().join("MacDocs/notes.md")).unwrap(),
        b"mac-notes"
    );
    assert_eq!(
        std::fs::read(internal.path().join("MacDocs/Nested/spec.txt")).unwrap(),
        b"nested-spec"
    );
    assert!(internal.path().join("MacEmpty").is_dir());

    // 4. Cut Mac file & Mac folder -> Android (source deleted only after completion)
    let cut_mac = mgr
        .paste(PasteRequest {
            items: vec![
                TransferEndpoint::Local {
                    path: mac_src
                        .path()
                        .join("local-move.bin")
                        .to_string_lossy()
                        .into_owned(),
                },
                TransferEndpoint::Local {
                    path: mac_src
                        .path()
                        .join("MacDocs")
                        .to_string_lossy()
                        .into_owned(),
                },
            ],
            destination: TransferEndpoint::Android {
                device_id: serial.into(),
                path: format!("{s0}/MacEmpty"),
            },
            cut: true,
            conflict_policy: ConflictPolicy::Overwrite,
        })
        .await
        .unwrap();
    for t in &cut_mac.transfers {
        let done = wait_transfer(&mgr, &t.id).await;
        assert_eq!(done.state, TransferState::Completed);
        assert!(done.source_deleted);
    }
    // Wait briefly for async folder cleanup
    for _ in 0..40 {
        if !mac_src.path().join("MacDocs").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!mac_src.path().join("local-move.bin").exists());
    assert!(!mac_src.path().join("MacDocs").exists());
    assert_eq!(
        std::fs::read(internal.path().join("MacEmpty/local-move.bin")).unwrap(),
        b"move-payload"
    );
    assert_eq!(
        std::fs::read(internal.path().join("MacEmpty/MacDocs/Nested/spec.txt")).unwrap(),
        b"nested-spec"
    );

    // 5. Failed transfer + retry after fixing destination / conflict
    let fail_tx = mgr
        .start_transfer(TransferRequest {
            device_id: serial.into(),
            direction: TransferDirection::Download,
            local_path: mac_dst
                .path()
                .join("single.txt")
                .to_string_lossy()
                .into_owned(),
            remote_path: format!("{s0}/single.txt"),
            conflict_policy: ConflictPolicy::Fail,
            ..Default::default()
        })
        .await
        .unwrap();
    let failed = wait_transfer(&mgr, &fail_tx.id).await;
    assert_eq!(failed.state, TransferState::Failed);
    std::fs::remove_file(mac_dst.path().join("single.txt")).unwrap();
    let retried = mgr.retry_transfer(&failed.id).await.unwrap();
    let retried_done = wait_transfer(&mgr, &retried.id).await;
    assert_eq!(retried_done.state, TransferState::Completed);
    assert_eq!(
        std::fs::read(mac_dst.path().join("single.txt")).unwrap(),
        b"single-file"
    );

    // 6. Cut safety on conflict Skip: Android source MUST remain untouched
    std::fs::write(mac_dst.path().join("single.txt"), b"keep-me").unwrap();
    let skip_cut = mgr
        .paste(PasteRequest {
            items: vec![TransferEndpoint::Android {
                device_id: serial.into(),
                path: format!("{s0}/single.txt"),
            }],
            destination: TransferEndpoint::Local {
                path: mac_dst.path().to_string_lossy().into_owned(),
            },
            cut: true,
            conflict_policy: ConflictPolicy::Skip,
        })
        .await
        .unwrap();
    let skip_done = wait_transfer(&mgr, &skip_cut.transfers[0].id).await;
    assert_eq!(skip_done.state, TransferState::Completed);
    assert!(!skip_done.source_deleted);
    assert!(internal.path().join("single.txt").is_file());
    assert_eq!(
        std::fs::read(mac_dst.path().join("single.txt")).unwrap(),
        b"keep-me"
    );
}

#[tokio::test]
async fn cut_preserves_source_on_failure_and_disconnect_errors_cleanly() {
    let internal = tempfile::tempdir().unwrap();
    let mac_src = tempfile::tempdir().unwrap();
    let mac_dst = tempfile::tempdir().unwrap();
    let serial = "db-test-disconnect-005";

    std::fs::write(internal.path().join("keep.txt"), b"android-keep").unwrap();
    std::fs::write(mac_src.path().join("mac-keep.txt"), b"mac-keep").unwrap();

    let info = register_virtual_device(&VirtualDeviceConfig {
        manufacturer: "OnePlus".into(),
        model: "Disconnect Test".into(),
        serial: serial.into(),
        storages: vec![VirtualStorageConfig {
            description: "Internal Storage".into(),
            capacity: 64 * 1024 * 1024,
            backing_dir: internal.path().to_path_buf(),
            read_only: false,
        }],
        event_poll_interval: Duration::ZERO,
        watch_backing_dirs: false,
        ..Default::default()
    });
    let guard = VirtualDeviceGuard {
        location_id: info.location_id,
    };

    let mgr = MtpManager::new(mac_dst.path().to_path_buf());
    mgr.refresh_devices().await.unwrap();
    let details = mgr.connect(serial).await.unwrap();
    let s0 = details.storages[0].storage_key.clone();

    // Put a conflicting target on device and Cut with Fail -> must preserve local Mac source
    std::fs::write(internal.path().join("mac-keep.txt"), b"existing").unwrap();
    let fail_cut = mgr
        .start_transfer(TransferRequest {
            device_id: serial.into(),
            direction: TransferDirection::Upload,
            local_path: mac_src
                .path()
                .join("mac-keep.txt")
                .to_string_lossy()
                .into_owned(),
            remote_path: format!("{s0}/mac-keep.txt"),
            conflict_policy: ConflictPolicy::Fail,
            cut: true,
            ..Default::default()
        })
        .await
        .unwrap();
    let failed = wait_transfer(&mgr, &fail_cut.id).await;
    assert_eq!(failed.state, TransferState::Failed);
    assert!(!failed.source_deleted);
    assert!(mac_src.path().join("mac-keep.txt").is_file());

    // Disconnect Android device and verify paste fails cleanly with DeviceDisconnected
    drop(guard);
    let _ = mgr.refresh_devices().await.unwrap();
    let err = mgr
        .paste(PasteRequest {
            items: vec![TransferEndpoint::Local {
                path: mac_src
                    .path()
                    .join("mac-keep.txt")
                    .to_string_lossy()
                    .into_owned(),
            }],
            destination: TransferEndpoint::Android {
                device_id: serial.into(),
                path: s0,
            },
            cut: true,
            conflict_policy: ConflictPolicy::Overwrite,
        })
        .await
        .unwrap_err();
    assert_eq!(err.class, ErrorClass::DeviceDisconnected);
    assert!(mac_src.path().join("mac-keep.txt").is_file());
}
