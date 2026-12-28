pub mod guard;
pub mod host;
pub mod options;
pub mod rpc;

use std::path::PathBuf;
use std::sync::Arc;

use db_mtp_engine::MtpManager;
use tokio::sync::Notify;

use crate::options::OptionsStore;

pub struct Hub {
    pub token: String,
    pub data_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub manager: Arc<MtpManager>,
    pub options: OptionsStore,
    pub shutdown_notify: Arc<Notify>,
}

impl Hub {
    pub fn new(token: String, data_dir: PathBuf, downloads_dir: PathBuf) -> Self {
        let options = OptionsStore::load(&data_dir);
        let effective_dl = options.effective_download_dir(&downloads_dir);
        let manager = MtpManager::new(effective_dl);
        Self {
            token,
            data_dir,
            downloads_dir,
            manager,
            options,
            shutdown_notify: Arc::new(Notify::new()),
        }
    }
}
