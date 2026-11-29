//! `AeronEngineError`, the error every fallible `AeronEngine` method returns to Swift.

use std::fmt;

#[derive(Debug, uniffi::Error)]
pub enum AeronEngineError {
    OperationFailed { message: String },
}

impl fmt::Display for AeronEngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OperationFailed { message } => write!(f, "{message}"),
        }
    }
}

impl From<String> for AeronEngineError {
    fn from(message: String) -> Self {
        Self::OperationFailed { message }
    }
}
