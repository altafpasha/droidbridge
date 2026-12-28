use std::time::Duration;

use db_mtp_engine::MtpManager;
use db_mtp_engine::error::ErrorClass;
use db_mtp_engine::types::{
    ConflictPolicy, DeviceState, EntryKind, TransferDirection, TransferRequest, TransferState,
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
