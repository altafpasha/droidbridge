use mtp_rs::{Error as MtpError, UploadError};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorClass {
    NotFound,
    AlreadyExists,
    StaleHandle,
    AccessDenied,
    ExclusiveAccess,
    PermissionDenied,
    DeviceLockedOrNoStorage,
    DeviceDisconnected,
    DeviceReset,
    NameTooLong,
    InvalidPath,
    StorageFull,
    Unsupported,
    Busy,
    Cancelled,
    Timeout,
    Io,
    Protocol,
}

#[derive(Debug, Error)]
#[error("{message}")]
pub struct EngineError {
    pub class: ErrorClass,
    pub message: String,
    pub partial_handle: Option<u64>,
}

impl EngineError {
    pub fn new(class: ErrorClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
            partial_handle: None,
        }
    }

    pub fn with_partial(mut self, partial: Option<u64>) -> Self {
        self.partial_handle = partial;
        self
    }

    pub fn from_mtp(err: MtpError) -> Self {
        let message = err.to_string();
        let class = match err {
            MtpError::NotFound | MtpError::NoDevice => ErrorClass::NotFound,
            MtpError::AlreadyExists => ErrorClass::AlreadyExists,
            MtpError::StaleHandle => ErrorClass::StaleHandle,
            MtpError::AccessDenied => ErrorClass::AccessDenied,
            MtpError::ExclusiveAccess => ErrorClass::ExclusiveAccess,
            MtpError::PermissionDenied => ErrorClass::PermissionDenied,
            MtpError::Unsupported => ErrorClass::Unsupported,
            MtpError::Busy => ErrorClass::Busy,
            MtpError::StorageFull => ErrorClass::StorageFull,
            MtpError::Cancelled => ErrorClass::Cancelled,
            MtpError::Disconnected => ErrorClass::DeviceDisconnected,
            MtpError::DeviceReset => ErrorClass::DeviceReset,
            MtpError::Timeout | MtpError::NoAnswer | MtpError::NoAnswerAfterData => {
                ErrorClass::Timeout
            }
            MtpError::NameTooLong { .. } => ErrorClass::NameTooLong,
            MtpError::Io { .. } => ErrorClass::Io,
            MtpError::InvalidData { .. } | MtpError::Other { .. } | _ => ErrorClass::Protocol,
        };
        let actionable = match class {
            ErrorClass::ExclusiveAccess => {
                "Another macOS app (such as Photos, Image Capture, ptpcamerad, or Android File Transfer) holds exclusive USB access to this device. Close it and retry."
                    .to_string()
            }
            ErrorClass::DeviceReset => {
                "USB transfer was reset after cancellation; reconnecting to device.".to_string()
            }
            _ => message,
        };
        Self::new(class, actionable)
    }

    pub fn from_upload(err: UploadError) -> Self {
        let partial = err.partial.map(|h| h.0);
        Self::from_mtp(err.source).with_partial(partial)
    }

    pub fn from_io(err: std::io::Error) -> Self {
        Self::new(ErrorClass::Io, err.to_string())
    }
}
