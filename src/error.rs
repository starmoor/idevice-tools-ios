use thiserror::Error;

#[derive(Debug, Error)]
pub enum IdtError {
    #[error("invalid argument: {0}")]
    InvalidArg(String),
    #[error("no Apple device found over USB")]
    NoDevice,
    #[error("usbmuxd error: {0}")]
    Usbmuxd(String),
    #[error("pairing error: {0}")]
    Pairing(String),
    #[error("device service error: {0}")]
    Service(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("internal error: {0}")]
    Internal(String),
}

impl IdtError {
    pub fn code(&self) -> i32 {
        match self {
            IdtError::InvalidArg(_) => -1,
            IdtError::NoDevice => -2,
            IdtError::Usbmuxd(_) => -3,
            IdtError::Pairing(_) => -4,
            IdtError::Service(_) => -5,
            IdtError::Io(_) => -6,
            IdtError::Json(_) | IdtError::Internal(_) => -7,
        }
    }
}

impl From<idevice::IdeviceError> for IdtError {
    fn from(e: idevice::IdeviceError) -> Self {
        use std::error::Error;
        let msg = match e.source() {
            Some(src) => format!("{e}: {src}"),
            None => e.to_string(),
        };
        if msg.contains("pair") || msg.contains("Pair") || msg.contains("Passcode") {
            IdtError::Pairing(msg)
        } else {
            IdtError::Service(msg)
        }
    }
}

pub type IdtResult<T> = Result<T, IdtError>;
