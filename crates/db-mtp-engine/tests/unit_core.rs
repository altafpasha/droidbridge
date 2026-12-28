use db_mtp_engine::error::ErrorClass;
use db_mtp_engine::path::{VirtualPath, resolve_conflict_name, validate_segment};
use db_mtp_engine::transfer::{SpeedTracker, TransferMachine};
use db_mtp_engine::types::{TransferDirection, TransferState};
use db_mtp_engine::EngineError;

#[test]
fn virtual_path_parses_storage_and_nested_segments() {
    let p = VirtualPath::parse("/00010001/DCIM/Camera/IMG_001.jpg").unwrap();
    assert_eq!(p.storage_key, "00010001");
    assert_eq!(p.segments, vec!["DCIM", "Camera", "IMG_001.jpg"]);
    assert_eq!(p.canonical(), "00010001/DCIM/Camera/IMG_001.jpg");
    assert_eq!(p.file_name(), Some("IMG_001.jpg"));
    assert_eq!(
        p.parent().unwrap().canonical(),
        "00010001/DCIM/Camera"
    );
    assert_eq!(
        VirtualPath::root("00010001").unwrap().parent(),
        None
    );
}

#[test]
fn virtual_path_rejects_traversal_backslashes_and_oversized_names() {
    for bad in [
        "",
        "/",
        "00010001/../etc/passwd",
        "00010001/./file",
        "00010001/foo\\bar",
        "00010001/foo\0bar",
        "nothex/DCIM",
    ] {
        let err = VirtualPath::parse(bad).unwrap_err();
        assert_eq!(err.class, ErrorClass::InvalidPath, "expected InvalidPath for {bad:?}");
    }

    let long_ascii = "a".repeat(255);
    assert_eq!(
        validate_segment(&long_ascii).unwrap_err().class,
        ErrorClass::NameTooLong
    );

    // 128 supplementary-plane emojis = 256 UTF-16 code units (> 254 limit)
    let long_emoji = "😀".repeat(128);
    assert_eq!(
        validate_segment(&long_emoji).unwrap_err().class,
        ErrorClass::NameTooLong
    );

    let max_emoji = "😀".repeat(127);
    assert!(validate_segment(&max_emoji).is_ok());
}

#[test]
fn conflict_resolution_generates_unique_case_insensitive_names() {
    let existing = vec![
        "Photo.JPG".to_string(),
        "photo (1).jpg".to_string(),
        "README".to_string(),
    ];
    assert_eq!(
        resolve_conflict_name(&existing, "photo.jpg"),
        "photo (2).jpg"
    );
    assert_eq!(
        resolve_conflict_name(&existing, "README"),
        "README (1)"
    );
    assert_eq!(
        resolve_conflict_name(&existing, "notes.txt"),
        "notes.txt"
    );
}

#[test]
fn mtp_error_mapping_preserves_actionable_classes() {
    let ex = EngineError::from_mtp(mtp_rs::Error::ExclusiveAccess);
    assert_eq!(ex.class, ErrorClass::ExclusiveAccess);

    let stale = EngineError::from_mtp(mtp_rs::Error::StaleHandle);
    assert_eq!(stale.class, ErrorClass::StaleHandle);

    let disc = EngineError::from_mtp(mtp_rs::Error::Disconnected);
    assert_eq!(disc.class, ErrorClass::DeviceDisconnected);

    let reset = EngineError::from_mtp(mtp_rs::Error::DeviceReset);
    assert_eq!(reset.class, ErrorClass::DeviceReset);

    let full = EngineError::from_mtp(mtp_rs::Error::StorageFull);
    assert_eq!(full.class, ErrorClass::StorageFull);
}

#[test]
fn transfer_state_machine_enforces_valid_transitions_and_cancel() {
    let mut tm = TransferMachine::new(
        "tx-1".into(),
        "dev-1".into(),
        TransferDirection::Download,
        "/tmp/out.bin".into(),
        "00010001/out.bin".into(),
        "out.bin".into(),
        1000,
    );
    assert_eq!(tm.state(), TransferState::Queued);
    tm.start(Some(1024)).unwrap();
    assert_eq!(tm.state(), TransferState::Running);
    tm.update_progress(512, 1024, Some(1));
    assert_eq!(tm.record().bytes_transferred, 512);
    tm.complete(2000).unwrap();
    assert_eq!(tm.state(), TransferState::Completed);

    // Terminal state cannot transition again
    assert!(tm.cancel(3000).is_err());

    let mut queued = TransferMachine::new(
        "tx-2".into(),
        "dev-1".into(),
        TransferDirection::Upload,
        "/tmp/in.bin".into(),
        "00010001/in.bin".into(),
        "in.bin".into(),
        1000,
    );
    queued.cancel(1500).unwrap();
    assert_eq!(queued.state(), TransferState::Cancelled);
}

#[test]
fn speed_tracker_computes_rate_and_eta() {
    let mut tracker = SpeedTracker::default();
    tracker.push(0.0, 0);
    tracker.push(1.0, 1_000_000);
    tracker.push(2.0, 2_000_000);
    let speed = tracker.speed_bps(2.0);
    assert!((900_000..=1_100_000).contains(&speed), "speed={speed}");
    assert_eq!(tracker.eta_seconds(2.0, 4_000_000), Some(4));
}
