//! Rust-backed tweening for component property interpolation. See spec 7f.

pub mod completion;
pub mod ease;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod lifecycle;
pub mod pool;
pub mod property;
pub mod registry;
pub mod system;
mod time;
pub mod value;

// Re-exports (only types that exist so far; expanded as batches complete)
pub use completion::{CompletionQueueFfi, CompletionTable, TweenCompleted, TweenCompletedFfiEntry};
pub use lifecycle::{TweenOutcome, TweenTerminated};
pub use pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
pub use property::TweenProperty;
pub use registry::TweenRegistry;
pub use system::{tween_system_exclusive, tween_system_tick};
pub use value::TweenValueKind;

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

pub struct TweenPlugin {
    pub capacity: u32,
}

impl Default for TweenPlugin {
    fn default() -> Self {
        Self { capacity: 4096 }
    }
}

impl TweenPlugin {
    /// Terminate this world's playbacks and release queued callback ownership.
    /// Pool generations and capacities survive so old handles remain stale.
    pub fn reset(world: &mut acacia_ecs::world::World) {
        lifecycle::reset(world);
    }
}

impl Plugin for TweenPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_event::<completion::TweenCompleted>();
        if app.world.get_resource::<pool::TweenPool>().is_none() {
            app.add_resource(pool::TweenPool::new(self.capacity));
        }
        if app
            .world
            .get_resource::<registry::TweenRegistry>()
            .is_none()
        {
            app.add_resource(registry::TweenRegistry::default());
        }
        if app
            .world
            .get_resource::<completion::CompletionTable>()
            .is_none()
        {
            app.add_resource(completion::CompletionTable::new((self.capacity / 4).max(1)));
        }
        if app
            .world
            .get_resource::<completion::CompletionQueueFfi>()
            .is_none()
        {
            app.add_resource(completion::CompletionQueueFfi::default());
        }
        app.add_exclusive_system(Phase::Update, system::tween_system_exclusive);
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
