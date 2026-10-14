//! Immutable tween definitions and shared native playback for Rust and C#.

mod arena;
pub mod bindings;
pub mod clip;
pub mod completion;
pub mod curve;
pub mod dispatch;
pub mod ease;
pub mod effects;
pub mod error;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod handle;
pub mod id;
pub mod lifecycle;
pub mod registry;
pub mod repeat;
pub mod runtime;
pub mod sequence;
mod serialization;
pub mod settings;
pub mod target;
mod time;
pub mod tween;
pub mod tween_ease;
pub mod typed_binding;
pub mod value;
mod wire;

pub use bindings::TweenBindings;
pub use clip::TweenClip;
pub use completion::{CompletionQueueFfi, TweenCompleted, TweenCompletedFfiEntry};
pub use curve::{TweenCurve, TweenCurveInterpolation, TweenCurveKey};
pub use dispatch::{TweenCallbackFailure, TweenDispatchReport};
pub use effects::{TweenEffectValue, TweenEffects, TweenPunchSettings, TweenShakeSettings};
pub use error::TweenError;
pub use handle::{
    TweenCancellationToken, TweenHandle, TweenPlaybackState, TweenResult, TweenSnapshot,
};
pub use id::TweenId;
pub use lifecycle::{TweenOutcome, TweenTerminated};
pub use registry::TweenRegistry;
pub use repeat::TweenRepeat;
pub use runtime::TweenPreview;
pub use sequence::TweenSequence;
pub use settings::{
    TweenClock, TweenConflictPolicy, TweenCycleMode, TweenSettings, TweenUpdatePhase,
};
pub use target::{TweenAxis, TweenTarget, TweenType, TweenVector};
pub use tween::Tween;
pub use tween_ease::TweenEase;
pub use typed_binding::TweenBinding;
pub use value::TweenValue;
pub use value::TweenValueKind;

use acacia_app::{App, Plugin};

pub struct TweenPlugin {
    pub capacity: u32,
}

impl Default for TweenPlugin {
    fn default() -> Self {
        Self { capacity: 4096 }
    }
}

impl TweenPlugin {
    pub fn drain_callbacks(world: &mut acacia_ecs::World) -> TweenDispatchReport {
        dispatch::drain_callbacks(world)
    }

    /// Advance Manual playback in phase order without dispatching user callbacks.
    pub fn advance_manual(
        world: &mut acacia_ecs::World,
        delta_seconds: f64,
    ) -> Result<(), TweenError> {
        error::validate_time(delta_seconds)?;
        for phase in [
            TweenUpdatePhase::EarlyUpdate,
            TweenUpdatePhase::FixedUpdate,
            TweenUpdatePhase::Update,
            TweenUpdatePhase::LateUpdate,
        ] {
            runtime::advance(world, delta_seconds, TweenClock::Manual, phase)?;
        }
        Ok(())
    }

    pub fn copy_snapshots(world: &acacia_ecs::World, destination: &mut [TweenSnapshot]) -> usize {
        runtime::copy_snapshots(world, destination)
    }

    /// Terminate this world's playbacks and release queued callback ownership.
    /// Arena generations and capacities survive so old handles remain stale.
    pub fn reset(world: &mut acacia_ecs::world::World) {
        lifecycle::reset(world);
        runtime::reset(world);
    }
}

impl TweenPlugin {
    pub fn initialize(world: &mut acacia_ecs::World, capacity: u32) -> Result<(), TweenError> {
        if capacity == 0 {
            return Err(TweenError::InvalidValue);
        }
        if world.get_resource::<runtime::TweenRuntime>().is_none() {
            world.insert_resource(runtime::TweenRuntime::new(capacity));
        }
        if world.get_resource::<TweenRegistry>().is_none() {
            world.insert_resource(TweenRegistry::default());
        }
        if world.get_resource::<CompletionQueueFfi>().is_none() {
            world.insert_resource(CompletionQueueFfi::default());
        }
        world.register_event::<TweenCompleted>();
        world.register_event::<TweenTerminated>();
        let capacity = world
            .get_resource::<runtime::TweenRuntime>()
            .expect("initialized runtime")
            .capacity();
        world
            .events()
            .send_queue::<TweenCompleted>()
            .reserve(capacity);
        world
            .events()
            .send_queue::<TweenTerminated>()
            .reserve(capacity);
        world
            .get_resource_mut::<CompletionQueueFfi>()
            .expect("initialized queue")
            .pending
            .reserve(capacity);
        Ok(())
    }
}

impl Plugin for TweenPlugin {
    fn build(&self, app: &mut App) {
        Self::initialize(&mut app.world, self.capacity).expect("tween capacity must be positive");
        runtime::schedule::install(app);
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
