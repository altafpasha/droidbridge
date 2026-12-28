use std::path::{Path, PathBuf};
use std::sync::Mutex;

use db_mtp_engine::ConflictPolicy;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppOptions {
    #[serde(default)]
    pub default_download_dir: Option<String>,
    #[serde(default)]
    pub conflict_policy: ConflictPolicy,
    #[serde(default = "default_true")]
    pub preserve_timestamps: bool,
    #[serde(default = "default_true")]
    pub auto_connect: bool,
    #[serde(default)]
    pub show_hidden_files: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AppOptions {
    fn default() -> Self {
        Self {
            default_download_dir: None,
            conflict_policy: ConflictPolicy::Rename,
            preserve_timestamps: true,
            auto_connect: true,
            show_hidden_files: false,
        }
    }
}

pub struct OptionsStore {
    inner: Mutex<AppOptions>,
}

impl OptionsStore {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("options.json");
        let loaded = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<AppOptions>(&bytes).ok())
            .map(sanitize)
            .unwrap_or_default();
        Self {
            inner: Mutex::new(loaded),
        }
    }

    pub fn get(&self) -> AppOptions {
        self.inner.lock().unwrap().clone()
    }

    pub fn effective_download_dir(&self, fallback: &Path) -> PathBuf {
        let guard = self.inner.lock().unwrap();
        guard
            .default_download_dir
            .as_deref()
            .filter(|s| !s.is_empty() && Path::new(s).is_absolute())
            .map(PathBuf::from)
            .unwrap_or_else(|| fallback.to_path_buf())
    }

    pub fn update(&self, data_dir: &Path, patch: &Value) -> Result<AppOptions, String> {
        let obj = patch
            .as_object()
            .ok_or_else(|| "Options payload must be a JSON object.".to_string())?;
        let mut next = self.inner.lock().unwrap().clone();

        if let Some(v) = obj.get("default_download_dir") {
            if v.is_null() {
                next.default_download_dir = None;
            } else if let Some(s) = v.as_str() {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    next.default_download_dir = None;
                } else if trimmed.contains('\0') || !Path::new(trimmed).is_absolute() {
                    return Err("default_download_dir must be an absolute path.".to_string());
                } else {
                    next.default_download_dir = Some(trimmed.to_string());
                }
            } else {
                return Err("default_download_dir must be a string or null.".to_string());
            }
        }

        if let Some(v) = obj.get("conflict_policy") {
            next.conflict_policy = serde_json::from_value(v.clone()).map_err(|_| {
                "conflict_policy must be rename, fail, skip, or overwrite.".to_string()
            })?;
        }
        if let Some(v) = obj.get("preserve_timestamps") {
            next.preserve_timestamps = v
                .as_bool()
                .ok_or_else(|| "preserve_timestamps must be a boolean.".to_string())?;
        }
        if let Some(v) = obj.get("auto_connect") {
            next.auto_connect = v
                .as_bool()
                .ok_or_else(|| "auto_connect must be a boolean.".to_string())?;
        }
        if let Some(v) = obj.get("show_hidden_files") {
            next.show_hidden_files = v
                .as_bool()
                .ok_or_else(|| "show_hidden_files must be a boolean.".to_string())?;
        }

        write_atomic_options(data_dir, &next)?;
        *self.inner.lock().unwrap() = next.clone();
        Ok(next)
    }
}

fn sanitize(mut opts: AppOptions) -> AppOptions {
    if let Some(dir) = &opts.default_download_dir
        && (dir.trim().is_empty() || dir.contains('\0') || !Path::new(dir).is_absolute())
    {
        opts.default_download_dir = None;
    }
    opts
}

fn write_atomic_options(data_dir: &Path, opts: &AppOptions) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let tmp = data_dir.join("options.json.tmp");
    let target = data_dir.join("options.json");
    let bytes = serde_json::to_vec_pretty(opts).map_err(|e| e.to_string())?;
    write_restricted(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn write_restricted(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, bytes)
    }
}
