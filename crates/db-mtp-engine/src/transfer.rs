use std::collections::VecDeque;

use crate::error::{EngineError, ErrorClass};
use crate::types::{TransferDirection, TransferRecord, TransferState};

const SPEED_WINDOW_SECS: f64 = 4.0;
const MIN_SPAN_SECS: f64 = 0.25;

#[derive(Debug, Default)]
pub struct SpeedTracker {
    samples: VecDeque<(f64, u64)>,
}

impl SpeedTracker {
    pub fn push(&mut self, now_secs: f64, bytes: u64) {
        if let Some(&(last_t, last_b)) = self.samples.back() {
            if now_secs < last_t {
                return;
            }
            if bytes < last_b {
                self.samples.clear();
            }
        }
        self.samples.push_back((now_secs, bytes));
        let cutoff = now_secs - SPEED_WINDOW_SECS;
        while self.samples.len() >= 2 && self.samples[1].0 <= cutoff {
            self.samples.pop_front();
        }
    }

    pub fn speed_bps(&self, now_secs: f64) -> u64 {
        let Some(&(first_t, first_b)) = self.samples.front() else {
            return 0;
        };
        let Some(&(last_t, last_b)) = self.samples.back() else {
            return 0;
        };
        let span = (now_secs.max(last_t) - first_t).max(0.0);
        if span < MIN_SPAN_SECS || last_b <= first_b {
            return 0;
        }
        ((last_b - first_b) as f64 / span).round().max(0.0) as u64
    }

    pub fn eta_seconds(&self, now_secs: f64, remaining_bytes: u64) -> Option<u64> {
        if remaining_bytes == 0 {
            return Some(0);
        }
        let speed = self.speed_bps(now_secs);
        if speed == 0 {
            return None;
        }
        Some(remaining_bytes.div_ceil(speed))
    }
}

pub struct TransferMachine {
    record: TransferRecord,
}

impl TransferMachine {
    pub fn new(
        id: String,
        device_id: String,
        direction: TransferDirection,
        local_path: String,
        remote_path: String,
        filename: String,
        now_ms: i64,
    ) -> Self {
        let (source_label, destination_label) = match direction {
            TransferDirection::Download => (remote_path.clone(), local_path.clone()),
            TransferDirection::Upload => (local_path.clone(), remote_path.clone()),
            TransferDirection::DeviceToDevice => (local_path.clone(), remote_path.clone()),
        };
        Self {
            record: TransferRecord {
                id,
                device_id,
                direction,
                local_path,
                remote_path,
                filename,
                source_label,
                destination_label,
                cut: false,
                verified: false,
                source_deleted: false,
                warning: None,
                bytes_transferred: 0,
                total_bytes: None,
                speed_bps: 0,
                eta_seconds: None,
                state: TransferState::Queued,
                error: None,
                created_unix_ms: now_ms,
                finished_unix_ms: None,
            },
        }
    }

    pub fn set_cut(&mut self, cut: bool) {
        self.record.cut = cut;
    }

    pub fn set_labels(&mut self, source_label: String, destination_label: String) {
        self.record.source_label = source_label;
        self.record.destination_label = destination_label;
    }

    pub fn mark_verified(&mut self) {
        self.record.verified = true;
    }

    pub fn mark_source_deleted(&mut self) {
        self.record.source_deleted = true;
    }

    pub fn set_warning(&mut self, warning: String) {
        self.record.warning = Some(warning);
    }

    pub fn record(&self) -> &TransferRecord {
        &self.record
    }

    pub fn update_resolved_local(&mut self, local_path: &std::path::Path) {
        self.record.local_path = local_path.to_string_lossy().into_owned();
        if self.record.direction == TransferDirection::Download {
            self.record.destination_label = self.record.local_path.clone();
        }
        if let Some(name) = local_path.file_name().and_then(|s| s.to_str()) {
            self.record.filename = name.to_string();
        }
    }

    pub fn update_resolved_remote(&mut self, remote_path: String, filename: String) {
        self.record.remote_path = remote_path;
        if matches!(
            self.record.direction,
            TransferDirection::Upload | TransferDirection::DeviceToDevice
        ) {
            self.record.destination_label = self.record.remote_path.clone();
        }
        self.record.filename = filename;
    }

    pub fn start(&mut self, total_bytes: Option<u64>) -> Result<(), EngineError> {
        if self.record.state != TransferState::Queued {
            return Err(EngineError::new(
                ErrorClass::Protocol,
                "Only queued transfers can start.",
            ));
        }
        self.record.state = TransferState::Running;
        self.record.total_bytes = total_bytes;
        Ok(())
    }

    pub fn update_progress(&mut self, bytes: u64, speed_bps: u64, eta_seconds: Option<u64>) {
        if self.record.state != TransferState::Running {
            return;
        }
        self.record.bytes_transferred = bytes;
        self.record.speed_bps = speed_bps;
        self.record.eta_seconds = eta_seconds;
    }

    pub fn complete(&mut self, now_ms: i64) -> Result<(), EngineError> {
        if self.record.state != TransferState::Running {
            return Err(EngineError::new(
                ErrorClass::Protocol,
                "Only running transfers can complete.",
            ));
        }
        if let Some(total) = self.record.total_bytes {
            self.record.bytes_transferred = total;
        }
        self.record.state = TransferState::Completed;
        self.record.speed_bps = 0;
        self.record.eta_seconds = Some(0);
        self.record.finished_unix_ms = Some(now_ms);
        Ok(())
    }

    pub fn fail(&mut self, now_ms: i64, message: String) -> Result<(), EngineError> {
        if !matches!(
            self.record.state,
            TransferState::Queued | TransferState::Running
        ) {
            return Err(EngineError::new(
                ErrorClass::Protocol,
                "Transfer is already in a terminal state.",
            ));
        }
        self.record.state = TransferState::Failed;
        self.record.error = Some(message);
        self.record.speed_bps = 0;
        self.record.eta_seconds = None;
        self.record.finished_unix_ms = Some(now_ms);
        Ok(())
    }

    pub fn cancel(&mut self, now_ms: i64) -> Result<(), EngineError> {
        if !matches!(
            self.record.state,
            TransferState::Queued | TransferState::Running
        ) {
            return Err(EngineError::new(
                ErrorClass::Protocol,
                "Transfer is already in a terminal state.",
            ));
        }
        self.record.state = TransferState::Cancelled;
        self.record.speed_bps = 0;
        self.record.eta_seconds = None;
        self.record.finished_unix_ms = Some(now_ms);
        Ok(())
    }

    pub fn state(&self) -> TransferState {
        self.record.state
    }
}
