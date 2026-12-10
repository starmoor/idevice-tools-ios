use thiserror::Error;

#[derive(Debug, Error)]
pub enum AptError {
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

impl AptError {
    pub fn code(&self) -> i32 {
        match self {
            AptError::InvalidArg(_) => -1,
            AptError::NoDevice => -2,
            AptError::Usbmuxd(_) => -3,
            AptError::Pairing(_) => -4,
            AptError::Service(_) => -5,
            AptError::Io(_) => -6,
            AptError::Json(_) | AptError::Internal(_) => -7,
        }
    }
}

impl From<idevice::IdeviceError> for AptError {
    fn from(e: idevice::IdeviceError) -> Self {
        let msg = e.to_string();
        if msg.contains("pair") || msg.contains("Pair") || msg.contains("Passcode") {
            AptError::Pairing(msg)
        } else {
            AptError::Service(msg)
        }
    }
}

pub type AptResult<T> = Result<T, AptError>;
