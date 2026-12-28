//! Shared foundation: errors, bounds-checked readers, bit IO, the KRC container and integrity checks.

pub mod bits;
pub mod bytes;
pub mod io;
pub mod key;
pub mod krc;
pub mod pool;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("corrupt archive: {0}")]
    Corrupt(String),
    #[error("truncated archive: {0}")]
    Truncated(String),
    #[error("limit exceeded: {0}")]
    Limit(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("integrity failure: {0}")]
    Integrity(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn corrupt<T>(what: impl Into<String>) -> Result<T> {
    Err(Error::Corrupt(what.into()))
}

/// Bounds the resources a decoder may use, whatever the archive claims.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub memory: u64,
    pub output: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { memory: 4 << 30, output: 1 << 44 }
    }
}

impl Limits {
    /// Checks a size taken from an archive before anything is allocated for it.
    pub fn alloc(&self, bytes: u64, what: &str) -> Result<usize> {
        if bytes > self.memory {
            return Err(Error::Limit(format!("{what} needs {bytes} bytes, limit {}", self.memory)));
        }
        usize::try_from(bytes).map_err(|_| Error::Limit(what.into()))
    }
}
