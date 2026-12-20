//! CPU triangle parameterization, atlas packing and continuous UV validation.
pub mod error;
mod ffi;
pub mod mapping;
pub mod overlay;
pub mod packing;
pub mod quality;
pub mod regions;
pub mod selection;
pub mod types;
pub mod unwrapping;
pub mod validation;

use error::{Result, UvError};
pub use ffi::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_TRIANGLES: usize = 500_000;
const MAX_CHARTS: usize = 65_536;

fn check_cancel(token: &AtomicBool) -> Result<()> {
    if token.load(Ordering::Relaxed) {
        Err(UvError::Cancelled)
    } else {
        Ok(())
    }
}

fn worker_pool(count: usize) -> Result<Option<rayon::ThreadPool>> {
    if count == 1 {
        return Ok(None);
    }
    rayon::ThreadPoolBuilder::new()
        .num_threads(count)
        .build()
        .map(Some)
        .map_err(|_| UvError::WorkerSetupFailed)
}
