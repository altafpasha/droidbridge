use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::{
    AppOptions, ConflictProbe, DeviceDetails, DeviceSummary, FileEntry, PasteReply,
    ServiceSnapshot, TransferItem,
};

#[derive(Clone)]
pub struct Places {
    pub data: PathBuf,
    pub downloads: PathBuf,
    pub engine: PathBuf,
}

impl Places {
    pub fn read(dir: &Path) -> Self {
        let v: Value = read_json(&dir.join("host.json")).unwrap_or_default();
        let path = |key: &str| v[key].as_str().filter(|s| !s.is_empty()).map(PathBuf::from);
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let rf_data = home
            .join("Library")
            .join("Application Support")
            .join("rustyfiles")
            .join("droidbridge");
        let default_data = if dir
            .to_string_lossy()
            .contains("rustyfiles/addons/droidbridge")
            || rf_data.join("rpc.json").is_file()
        {
            rf_data
        } else {
            home.join("Library")
                .join("Application Support")
                .join("DroidBridge")
        };
        let default_downloads = home.join("Downloads");
        Self {
            data: path("data").unwrap_or(default_data),
            downloads: path("downloads").unwrap_or(default_downloads),
            engine: dir.join("droidbridge"),
        }
    }

    fn start(&self) -> Result<(), String> {
        if !self.engine.is_file() {
            return Err(format!(
                "Could not find droidbridge service binary at {}.",
                self.engine.display()
            ));
        }
        Command::new(&self.engine)
            .arg("serve")
            .arg("--data")
            .arg(&self.data)
            .arg("--downloads")
            .arg(&self.downloads)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start droidbridge service: {e}"))
    }

    pub fn connect(&self) -> Result<(Client, ServiceSnapshot, bool), String> {
        let (client, spawned) = self.endpoint()?;
        let snapshot = client.snapshot()?;
        Ok((client, snapshot, spawned))
    }

    pub fn endpoint(&self) -> Result<(Client, bool), String> {
        let path = self.data.join("rpc.json");
        let until = Instant::now() + Duration::from_secs(15);
        let mut started = false;
        loop {
            if let Some(endpoint) = read_json::<Endpoint>(&path)
                && endpoint.port != 0
                && !endpoint.token.is_empty()
                && TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port)).is_ok()
            {
                let client = Client::new(endpoint);
                if client.rpc("db.getVersion", json!({})).is_ok() {
                    return Ok((client, started));
                }
            }
            if !started {
                self.start()?;
                started = true;
            }
            if Instant::now() >= until {
                return Err(
                    "DroidBridge background service did not respond within 15 seconds.".into(),
                );
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[derive(Clone, Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
}

#[derive(Clone)]
pub struct Client {
    endpoint: Endpoint,
    agent: ureq::Agent,
}

impl Client {
    fn new(endpoint: Endpoint) -> Self {
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .build()
            .into();
        Self { endpoint, agent }
    }

    pub fn rpc(&self, method: &str, arg: Value) -> Result<Value, String> {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": [format!("token:{}", self.endpoint.token), arg],
        });
        let body = self
            .agent
            .post(&format!("http://127.0.0.1:{}/jsonrpc", self.endpoint.port))
            .header("Content-Type", "application/json")
            .send(request.to_string())
            .map_err(|e| format!("Could not reach DroidBridge service: {e}"))?
            .into_body()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let mut reply: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if let Some(message) = reply["error"]["message"].as_str() {
            return Err(message.to_owned());
        }
        reply
            .get_mut("result")
            .map(Value::take)
            .ok_or_else(|| "Invalid response from DroidBridge service.".to_string())
    }

    pub fn snapshot(&self) -> Result<ServiceSnapshot, String> {
        ServiceSnapshot::parse(self.rpc("db.getState", json!({}))?)
    }

    pub fn shutdown(&self) -> Result<(), String> {
        self.rpc("db.shutdown", json!({})).map(|_| ())
    }

    pub fn refresh_devices(&self) -> Result<Vec<DeviceSummary>, String> {
        let v = self.rpc("db.refreshDevices", json!({}))?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn connect_device(&self, device_id: &str) -> Result<DeviceDetails, String> {
        let v = self.rpc("db.connect", json!({ "device_id": device_id }))?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn disconnect_device(&self, device_id: &str) -> Result<DeviceSummary, String> {
        let v = self.rpc("db.disconnect", json!({ "device_id": device_id }))?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn list_dir(&self, device_id: &str, path: &str) -> Result<Vec<FileEntry>, String> {
        let v = self.rpc("db.list", json!({ "device_id": device_id, "path": path }))?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn create_dir(&self, device_id: &str, path: &str) -> Result<FileEntry, String> {
        let v = self.rpc(
            "db.createDirectory",
            json!({ "device_id": device_id, "path": path }),
        )?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn rename_entry(
        &self,
        device_id: &str,
        path: &str,
        new_name: &str,
    ) -> Result<FileEntry, String> {
        let v = self.rpc(
            "db.rename",
            json!({ "device_id": device_id, "path": path, "new_name": new_name }),
        )?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn delete_entry(&self, device_id: &str, path: &str) -> Result<(), String> {
        self.rpc("db.delete", json!({ "device_id": device_id, "path": path }))?;
        Ok(())
    }

    pub fn download_file(
        &self,
        device_id: &str,
        remote_path: &str,
        local_path: Option<&str>,
    ) -> Result<TransferItem, String> {
        let mut arg = json!({ "device_id": device_id, "remote_path": remote_path });
        if let Some(local) = local_path {
            arg["local_path"] = json!(local);
        }
        let v = self.rpc("db.download", arg)?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn cancel_transfer(&self, transfer_id: &str) -> Result<TransferItem, String> {
        let v = self.rpc("db.cancelTransfer", json!({ "transfer_id": transfer_id }))?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn retry_transfer(&self, transfer_id: &str) -> Result<TransferItem, String> {
        let v = self.rpc("db.retryTransfer", json!({ "transfer_id": transfer_id }))?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn probe_conflicts(
        &self,
        items: &[Value],
        destination: Value,
        cut: bool,
        conflict_policy: &str,
    ) -> Result<Vec<ConflictProbe>, String> {
        let v = self.rpc(
            "db.probeConflicts",
            json!({
                "items": items,
                "destination": destination,
                "cut": cut,
                "conflict_policy": conflict_policy,
            }),
        )?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn paste(
        &self,
        items: &[Value],
        destination: Value,
        cut: bool,
        conflict_policy: &str,
    ) -> Result<PasteReply, String> {
        let v = self.rpc(
            "db.paste",
            json!({
                "items": items,
                "destination": destination,
                "cut": cut,
                "conflict_policy": conflict_policy,
            }),
        )?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    pub fn clear_finished(&self) -> Result<(), String> {
        self.rpc("db.clearFinishedTransfers", json!({}))?;
        Ok(())
    }

    pub fn set_options(&self, patch: Value) -> Result<AppOptions, String> {
        let v = self.rpc("db.setOptions", patch)?;
        serde_json::from_value(v).map_err(|e| e.to_string())
    }
}
