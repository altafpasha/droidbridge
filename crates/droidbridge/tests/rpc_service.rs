use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use droidbridge::guard::{check_request, constant_time_eq};
use droidbridge::host::{generate_token, remove_rpc_file_if_ours, write_rpc_file};
use droidbridge::options::OptionsStore;
use droidbridge::{Hub, rpc};
use mtp_rs::virtual_device::{
    VirtualDeviceConfig, VirtualStorageConfig, register_virtual_device, unregister_virtual_device,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct VirtualGuard(u64);
impl Drop for VirtualGuard {
    fn drop(&mut self) {
        unregister_virtual_device(self.0);
    }
}

#[test]
fn http_guard_rejects_foreign_host_and_origin() {
    let ok_native = Request::post("/jsonrpc")
        .header(header::HOST, "127.0.0.1:4123")
        .body(Body::empty())
        .unwrap();
    assert_eq!(check_request(&ok_native, 4123), Ok(()));

    let ok_localhost = Request::post("/jsonrpc")
        .header(header::HOST, "localhost:4123")
        .body(Body::empty())
        .unwrap();
    assert_eq!(check_request(&ok_localhost, 4123), Ok(()));

    for bad_host in ["evil.com:4123", "127.0.0.1:9999", "127.0.0.1"] {
        let req = Request::post("/jsonrpc")
            .header(header::HOST, bad_host)
            .body(Body::empty())
            .unwrap();
        assert_eq!(check_request(&req, 4123), Err(StatusCode::FORBIDDEN));
    }

    for bad_origin in [
        "https://evil.example",
        "http://localhost:4123",
        "http://127.0.0.1:9999",
        "null",
    ] {
        let req = Request::post("/jsonrpc")
            .header(header::HOST, "127.0.0.1:4123")
            .header(header::ORIGIN, bad_origin)
            .body(Body::empty())
            .unwrap();
        assert_eq!(check_request(&req, 4123), Err(StatusCode::FORBIDDEN));
    }
}

#[test]
fn constant_time_eq_and_rpc_file_lifecycle() {
    assert!(constant_time_eq(b"abcdef", b"abcdef"));
    assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
    assert!(!constant_time_eq(b"abcdef", b"abcde"));

    let token = generate_token();
    assert_eq!(token.len(), 64);
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));

    let dir = tempfile::tempdir().unwrap();
    write_rpc_file(dir.path(), 55555, &token).unwrap();
    let v: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("rpc.json")).unwrap()).unwrap();
    assert_eq!(v["port"], 55555);
    assert_eq!(v["token"], token);
    assert_eq!(v["pid"], std::process::id());

    // Mismatched pid must NOT remove rpc.json
    remove_rpc_file_if_ours(dir.path(), std::process::id() + 1);
    assert!(dir.path().join("rpc.json").is_file());

    // Matching pid removes rpc.json
    remove_rpc_file_if_ours(dir.path(), std::process::id());
    assert!(!dir.path().join("rpc.json").exists());
}

#[test]
fn options_store_validates_and_persists_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let store = OptionsStore::load(dir.path());
    assert_eq!(
        store.get().conflict_policy,
        db_mtp_engine::ConflictPolicy::Rename
    );

    let err = store
        .update(
            dir.path(),
            &json!({ "default_download_dir": "relative/path" }),
        )
        .unwrap_err();
    assert!(err.contains("absolute"));

    let abs = dir.path().join("Downloads");
    let updated = store
        .update(
            dir.path(),
            &json!({
                "default_download_dir": abs.to_string_lossy(),
                "conflict_policy": "fail",
                "show_hidden_files": true
            }),
        )
        .unwrap();
    assert_eq!(updated.conflict_policy, db_mtp_engine::ConflictPolicy::Fail);
    assert!(updated.show_hidden_files);

    let reloaded = OptionsStore::load(dir.path());
    assert_eq!(reloaded.get(), updated);
}

#[tokio::test]
async fn json_rpc_server_auth_and_end_to_end_virtual_mtp() {
    let data = tempfile::tempdir().unwrap();
    let downloads = tempfile::tempdir().unwrap();
    let backing = tempfile::tempdir().unwrap();
    std::fs::write(backing.path().join("readme.txt"), b"droidbridge").unwrap();

    let serial = "db-rpc-e2e-001";
    let vinfo = register_virtual_device(&VirtualDeviceConfig {
        manufacturer: "Google".into(),
        model: "Pixel RPC".into(),
        serial: serial.into(),
        storages: vec![VirtualStorageConfig {
            description: "Internal Storage".into(),
            capacity: 64 * 1024 * 1024,
            backing_dir: backing.path().to_path_buf(),
            read_only: false,
        }],
        event_poll_interval: Duration::ZERO,
        watch_backing_dirs: false,
        ..Default::default()
    });
    let _vguard = VirtualGuard(vinfo.location_id);

    let token = generate_token();
    let hub = Arc::new(Hub::new(
        token.clone(),
        data.path().to_path_buf(),
        downloads.path().to_path_buf(),
    ));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    write_rpc_file(data.path(), port, &token).unwrap();

    let app = rpc::router(Arc::clone(&hub), port);
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let url = format!("http://127.0.0.1:{port}/jsonrpc");
    let res: Value = tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .build()
            .into();

        // 1. Unauthorized call rejected
        let unauth_text = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .send(json!({ "jsonrpc": "2.0", "id": 1, "method": "db.getVersion", "params": ["token:wrong"] }).to_string())
            .unwrap()
            .into_body()
            .read_to_string()
            .unwrap();
        let unauth: Value = serde_json::from_str(&unauth_text).unwrap();
        assert_eq!(unauth["error"]["code"], -32001);

        // 2. Foreign Origin rejected with 403
        let forbidden = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Origin", "https://attacker.example")
            .send(json!({ "jsonrpc": "2.0", "id": 2, "method": "db.getVersion", "params": [format!("token:{token}")] }).to_string())
            .unwrap();
        assert_eq!(forbidden.status(), 403);

        // 3. Refresh & connect & list
        let call = |method: &str, arg: Value| -> Value {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": method,
                "params": [format!("token:{token}"), arg]
            });
            let text = agent
                .post(&url)
                .header("Content-Type", "application/json")
                .send(body.to_string())
                .unwrap()
                .into_body()
                .read_to_string()
                .unwrap();
            serde_json::from_str(&text).unwrap()
        };

        let ver = call("db.getVersion", json!({}));
        assert_eq!(ver["result"]["version"], env!("CARGO_PKG_VERSION"));

        let devs = call("db.refreshDevices", json!({}));
        assert!(devs["result"].as_array().unwrap().iter().any(|d| d["id"] == serial));

        let conn = call("db.connect", json!({ "device_id": serial }));
        let skey = conn["result"]["storages"][0]["storage_key"].as_str().unwrap().to_string();

        let listed = call("db.list", json!({ "device_id": serial, "path": skey }));
        assert_eq!(listed["result"][0]["name"], "readme.txt");

        let mk = call("db.createDirectory", json!({ "device_id": serial, "path": format!("{skey}/Photos") }));
        assert_eq!(mk["result"]["name"], "Photos");

        let ren = call("db.rename", json!({ "device_id": serial, "path": format!("{skey}/Photos"), "new_name": "CameraRoll" }));
        assert_eq!(ren["result"]["name"], "CameraRoll");

        // Upload a local file via db.upload and download it back via db.download
        let local_src = downloads.path().join("upload-rpc.txt");
        std::fs::write(&local_src, b"rpc-transfer-payload").unwrap();
        let up = call("db.upload", json!({
            "device_id": serial,
            "local_path": local_src.to_string_lossy(),
            "remote_path": format!("{skey}/CameraRoll/upload-rpc.txt"),
            "conflict_policy": "fail"
        }));
        let up_id = up["result"]["id"].as_str().unwrap().to_string();
        for _ in 0..80 {
            let st = call("db.getTransfer", json!({ "transfer_id": &up_id }));
            if st["result"]["state"] == "completed" {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let st = call("db.getTransfer", json!({ "transfer_id": &up_id }));
        assert_eq!(st["result"]["state"], "completed");

        let local_dst = downloads.path().join("downloaded-rpc.txt");
        let dl = call("db.download", json!({
            "device_id": serial,
            "remote_path": format!("{skey}/CameraRoll/upload-rpc.txt"),
            "local_path": local_dst.to_string_lossy(),
            "conflict_policy": "overwrite"
        }));
        let dl_id = dl["result"]["id"].as_str().unwrap().to_string();
        for _ in 0..80 {
            let st = call("db.getTransfer", json!({ "transfer_id": &dl_id }));
            if st["result"]["state"] == "completed" {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(std::fs::read(&local_dst).unwrap(), b"rpc-transfer-payload");

        let state = call("db.getState", json!({}));
        assert_eq!(state["result"]["transfers"].as_array().unwrap().len(), 2);

        // Verify db.probeConflicts & db.paste over JSON-RPC
        let probe = call("db.probeConflicts", json!({
            "items": [{ "transport": "android", "device_id": serial, "path": format!("{skey}/readme.txt") }],
            "destination": { "transport": "local", "path": downloads.path().to_string_lossy() },
            "cut": false,
            "conflict_policy": "fail"
        }));
        assert_eq!(probe["result"].as_array().unwrap().len(), 0);

        let pasted = call("db.paste", json!({
            "items": [{ "transport": "android", "device_id": serial, "path": format!("{skey}/readme.txt") }],
            "destination": { "transport": "local", "path": downloads.path().to_string_lossy() },
            "cut": false,
            "conflict_policy": "overwrite"
        }));
        let paste_tx_id = pasted["result"]["transfers"][0]["id"].as_str().unwrap().to_string();
        for _ in 0..80 {
            let st = call("db.getTransfer", json!({ "transfer_id": &paste_tx_id }));
            if st["result"]["state"] == "completed" {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(std::fs::read(downloads.path().join("readme.txt")).unwrap(), b"droidbridge");

        let del = call("db.delete", json!({ "device_id": serial, "path": format!("{skey}/CameraRoll") }));
        assert_eq!(del["result"]["deleted"], true);

        call("db.shutdown", json!({}))
    })
    .await
    .unwrap();

    assert_eq!(res["result"]["shutting_down"], true);
    server.abort();
}
