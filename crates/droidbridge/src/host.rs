use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::options::write_restricted;

pub struct Places {
    pub data: PathBuf,
    pub downloads: PathBuf,
    pub rustyfiles: Option<PathBuf>,
}

pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("DroidBridge");
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|p| !p.is_empty()) {
        return PathBuf::from(xdg).join("droidbridge");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/droidbridge");
    }
    std::env::temp_dir().join("DroidBridge")
}

pub fn default_downloads_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        let dl = PathBuf::from(home).join("Downloads");
        if dl.is_dir() {
            return dl;
        }
    }
    std::env::temp_dir()
}

pub fn places() -> Places {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    places_in(&exe_dir)
}

pub fn places_in(exe_dir: &Path) -> Places {
    let v: Value = std::fs::read(exe_dir.join("host.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let path = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    Places {
        data: path("data").unwrap_or_else(default_data_dir),
        downloads: path("downloads").unwrap_or_else(default_downloads_dir),
        rustyfiles: path("rustyfiles").filter(|p| p.is_file()),
    }
}

pub fn generate_token() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("OS CSPRNG");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn write_rpc_file(data_dir: &Path, port: u16, token: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let v = json!({
        "port": port,
        "token": token,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
    });
    let tmp = data_dir.join("rpc.json.tmp");
    let target = data_dir.join("rpc.json");
    let bytes = serde_json::to_vec_pretty(&v).unwrap_or_default();
    write_restricted(&tmp, &bytes)?;
    std::fs::rename(&tmp, &target)?;
    Ok(())
}

pub fn remove_rpc_file_if_ours(data_dir: &Path, expected_pid: u32) {
    let path = data_dir.join("rpc.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        return;
    };
    if v.get("pid").and_then(Value::as_u64) == Some(u64::from(expected_pid)) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn call(port: u16, token: &str, method: &str, arg: Value) -> Result<Value, String> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": [format!("token:{token}"), arg],
    })
    .to_string();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let text = agent
        .post(&format!("http://127.0.0.1:{port}/jsonrpc"))
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| e.to_string())?
        .into_body()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    match v.get("error") {
        Some(e) => Err(e
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("RPC error")
            .to_string()),
        None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
    }
}

fn running(data_dir: &Path) -> Option<(u16, String)> {
    let v: Value = serde_json::from_slice(&std::fs::read(data_dir.join("rpc.json")).ok()?).ok()?;
    let port = u16::try_from(v.get("port")?.as_u64()?).ok()?;
    let token = v.get("token")?.as_str()?.to_string();
    match call(port, &token, "db.getVersion", json!({})) {
        Ok(_) => Some((port, token)),
        Err(e) if e.to_lowercase().contains("timeout") => Some((port, token)),
        Err(_) => None,
    }
}

pub fn connect(p: &Places) -> Result<(u16, String), String> {
    if let Some(r) = running(&p.data) {
        return Ok(r);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&p.data).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(p.data.join("rpc.json"));
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("serve")
        .arg("--data")
        .arg(&p.data)
        .arg("--downloads")
        .arg(&p.downloads)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn().map_err(|e| e.to_string())?;

    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(150));
        if let Some(r) = running(&p.data) {
            return Ok(r);
        }
    }
    Err("droidbridge service did not start within 15 seconds.".into())
}
