use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeErrorKind {
    InvalidRequest,
    Unavailable,
    Stale,
    NotAllowed,
    NotFound,
    Busy,
    Io,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeError {
    pub kind: RuntimeErrorKind,
    pub code: &'static str,
    pub message: String,
}

impl RuntimeError {
    pub fn new(kind: RuntimeErrorKind, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            code,
            message: message.into(),
        }
    }

    pub fn internal(error: impl fmt::Display) -> Self {
        Self::new(
            RuntimeErrorKind::Internal,
            "runtime.internal",
            error.to_string(),
        )
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeError {}

pub type RuntimeResult<T> = std::result::Result<T, RuntimeError>;
