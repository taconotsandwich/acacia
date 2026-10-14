//! Rust-backed tweening for component property interpolation. See spec 7f.

mod arena;
pub mod bindings;
pub mod clip;
pub mod completion;
pub mod curve;
pub mod ease;
pub mod error;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod handle;
pub mod lifecycle;
pub mod pool;
pub mod property;
pub mod registry;
pub mod runtime;
pub mod sequence;
pub mod settings;
pub mod system;
pub mod target;
mod time;
pub mod tween;
pub mod tween_ease;
pub mod value;

// Re-exports (only types that exist so far; expanded as batches complete)
pub use bindings::TweenBindings;
pub use clip::TweenClip;
pub use completion::{CompletionQueueFfi, CompletionTable, TweenCompleted, TweenCompletedFfiEntry};
pub use curve::{TweenCurve, TweenCurveInterpolation, TweenCurveKey};
pub use error::TweenError;
pub use handle::{
    TweenCancellationToken, TweenHandle, TweenPlaybackState, TweenResult, TweenSnapshot,
};
pub use lifecycle::{TweenOutcome, TweenTerminated};
pub use pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
pub use property::TweenProperty;
pub use registry::TweenRegistry;
pub use sequence::TweenSequence;
pub use settings::{
    TweenClock, TweenConflictPolicy, TweenCycleMode, TweenSettings, TweenUpdatePhase,
};
pub use system::{tween_system_exclusive, tween_system_tick};
pub use target::{TweenAxis, TweenTarget, TweenType, TweenVector};
pub use tween::Tween;
pub use tween_ease::TweenEase;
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
        runtime::reset(world);
    }
}

impl Plugin for TweenPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_event::<completion::TweenCompleted>();
        if app.world.get_resource::<runtime::TweenRuntime>().is_none() {
            app.add_resource(runtime::TweenRuntime::new(self.capacity));
        }
        runtime::schedule::install(app);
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
        app.schedule.upsert_exclusive_system(
            Phase::Update,
            acacia_ecs::ScheduleNodeKey::new(u64::from_be_bytes(*b"ACTWEEN1"), 4),
            "acacia_tween_legacy",
            system::tween_system_exclusive,
        );
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
