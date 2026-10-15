//! Immutable tween definitions and shared native playback for Rust and C#.

// Instrumentation is opt-in and excluded from ordinary runtime builds.
#[cfg(feature = "measurement")]
#[doc(hidden)]
pub mod measurement;

macro_rules! measure_stage {
    ($stage:ident) => {
        #[cfg(feature = "measurement")]
        let _measurement = crate::measurement::Scope::new(crate::measurement::Stage::$stage);
    };
}
macro_rules! measure_count {
    ($field:ident) => {
        #[cfg(feature = "measurement")]
        crate::measurement::count(|metrics| metrics.$field += 1);
    };
}

mod adapters;
mod arena;
pub mod bindings;
mod capacity;
pub mod clip;
mod color;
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
mod output;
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
pub use capacity::{TweenCapacity, TweenStatistics};
pub use clip::TweenClip;
pub use color::{TweenColor, TweenRgba};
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
pub use runtime::{TweenPreview, diagnostics::TweenAdvanceDiagnostic};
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

#[derive(Default)]
pub struct TweenPlugin {
    pub capacity: TweenCapacity,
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
        runtime::maintain(world);
        runtime::preflight(world, delta_seconds, TweenClock::Manual, None)?;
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

    pub fn copy_scheduled_diagnostics(
        world: &acacia_ecs::World,
        destination: &mut [TweenAdvanceDiagnostic],
    ) -> usize {
        runtime::diagnostics::copy(world, destination)
    }

    pub fn copy_snapshots(world: &acacia_ecs::World, destination: &mut [TweenSnapshot]) -> usize {
        runtime::copy_snapshots(world, destination)
    }

    /// Terminate this world's playbacks and release queued callback ownership.
    /// Arena generations and capacities survive so old handles remain stale.
    pub fn reset(world: &mut acacia_ecs::world::World) -> TweenDispatchReport {
        runtime::session::reset(world)
    }
}

impl TweenPlugin {
    pub fn initialize(
        world: &mut acacia_ecs::World,
        capacity: impl Into<TweenCapacity>,
    ) -> Result<(), TweenError> {
        let capacity = capacity.into();
        capacity.validate()?;
        let existing = world
            .get_resource::<runtime::TweenRuntime>()
            .map(|runtime| runtime.limits());
        if let Some(existing) = existing {
            if existing != capacity {
                return Err(TweenError::InitializationMismatch);
            }
        } else {
            world.insert_resource(runtime::TweenRuntime::with_capacity(capacity)?);
        }
        if world.get_resource::<TweenRegistry>().is_none() {
            world.insert_resource(TweenRegistry::default());
        }
        if world.get_resource::<CompletionQueueFfi>().is_none() {
            world.insert_resource(CompletionQueueFfi::default());
        }
        if world.get_resource::<output::OutputQueue>().is_none() {
            world.insert_resource(output::OutputQueue::new(capacity.callbacks as usize));
        }
        // Write ordering queries hierarchy even for targets without transforms.
        // Provision the global and thread-local type caches before advancement.
        let _ = acacia_core::ComponentTypeId::of::<acacia_ecs::hierarchy::Parent>();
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

    pub(crate) fn ensure_initialized(world: &mut acacia_ecs::World) -> Result<(), TweenError> {
        let capacity = world
            .get_resource::<runtime::TweenRuntime>()
            .map_or_else(TweenCapacity::default, |runtime| runtime.limits());
        Self::initialize(world, capacity)
    }

    pub fn get_statistics(world: &acacia_ecs::World) -> TweenStatistics {
        world
            .get_resource::<runtime::TweenRuntime>()
            .map_or_else(TweenStatistics::default, |runtime| {
                runtime.statistics(world)
            })
    }
}

impl Plugin for TweenPlugin {
    fn build(&self, app: &mut App) {
        Self::initialize(&mut app.world, self.capacity)
            .expect("valid, matching tween capacity configuration");
        runtime::schedule::install(app);
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
