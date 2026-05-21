//! Rust-backed tweening for component property interpolation. See spec 7f.

pub mod completion;
pub mod ease;
pub mod pool;
pub mod property;
pub mod registry;
pub mod system;

// Re-exports (only types that exist so far; expanded as batches complete)
pub use pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
pub use property::TweenProperty;
pub use registry::TweenRegistry;

use acacia_app::{App, Plugin};

pub struct TweenPlugin {
    pub capacity: u32,
}

impl Default for TweenPlugin {
    fn default() -> Self {
        Self { capacity: 4096 }
    }
}

impl Plugin for TweenPlugin {
    fn build(&self, _app: &mut App) {}
}
