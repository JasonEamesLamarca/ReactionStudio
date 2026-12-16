//! Shared types for ReactionStudio: errors, time, cancellation.
pub mod paths;
pub mod sys;
pub mod time;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Errors shared by all engine crates.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("media error: {0}")]
    Media(String),
    #[error("cancelled")]
    Cancelled,
    #[error("unsupported: {0}")]
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Cooperative cancellation flag shared between a job and its controller.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    /// The shared flag, for C callbacks that poll it (valid while this token lives).
    pub fn flag(&self) -> &AtomicBool {
        &self.0
    }
    /// `Err(Error::Cancelled)` once cancelled; call at loop boundaries.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}
