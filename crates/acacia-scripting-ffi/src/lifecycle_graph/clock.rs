use std::sync::{Mutex, PoisonError};

use acacia_app::Time;
use acacia_ecs::World;
use acacia_script_time::time::{TimeSnapshot, with_script_time_snapshot};

/// The `"game"` clock scale and pause that declared callbacks set, which the
/// phase or the event waves they ran in apply to `Time`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ClockSets {
    scale: Option<f32>,
    paused: Option<bool>,
}

impl ClockSets {
    /// Applies the sets to `Time`, so what runs next reads them there.
    pub(crate) fn apply(self, world: &mut World) {
        if self == Self::default() {
            return;
        }
        let Some(mut time) = world.get_resource_mut::<Time>() else {
            return;
        };
        if let Some(paused) = self.paused {
            time.set_paused(paused);
        }
        if let Some(scale) = self.scale
            && let Err(error) = time.set_time_scale(scale)
        {
            tracing::warn!(%error, "a managed callback's time scale was not applied");
        }
    }
}

/// The clock that the declared callbacks of one phase, or of one run of event
/// waves, read and set: a snapshot of `Time` and the sets made on it. A
/// declared callback has no world access, so it cannot reach `Time` itself.
#[derive(Default)]
pub(crate) struct DispatchClock {
    time: TimeSnapshot,
    sets: Mutex<ClockSets>,
}

impl DispatchClock {
    /// A clock at `time`, with no sets.
    pub(crate) fn at(time: TimeSnapshot) -> Self {
        Self {
            time,
            sets: Mutex::default(),
        }
    }

    /// The snapshot, with the scale and pause the callbacks set so far.
    pub(crate) fn time(&self) -> TimeSnapshot {
        let sets = *self.sets.lock().unwrap_or_else(PoisonError::into_inner);
        TimeSnapshot {
            scale: sets.scale.unwrap_or(self.time.scale),
            paused: sets.paused.unwrap_or(self.time.paused),
            ..self.time
        }
    }

    /// Runs a declared callback with this clock as its thread's snapshot, and
    /// records the scale and pause it set. Of two callbacks that set the same
    /// one, the later wins.
    pub(crate) fn run<T>(&self, callback: impl FnOnce() -> T) -> T {
        let given = self.time();
        let (output, left) = with_script_time_snapshot(given, callback);
        let scale = (left.scale.to_bits() != given.scale.to_bits()).then_some(left.scale);
        let paused = (left.paused != given.paused).then_some(left.paused);
        if scale.is_some() || paused.is_some() {
            let mut sets = self.sets.lock().unwrap_or_else(PoisonError::into_inner);
            sets.scale = scale.or(sets.scale);
            sets.paused = paused.or(sets.paused);
        }
        output
    }

    /// Puts `Time`'s scale and pause into the snapshot, once a world-exclusive
    /// callback with no sets left pending may have changed them.
    pub(crate) fn set_clock(&mut self, scale: f32, paused: bool) {
        self.time.scale = scale;
        self.time.paused = paused;
    }

    /// Takes the sets recorded since the clock began or was last applied.
    pub(crate) fn take_sets(&self) -> ClockSets {
        core::mem::take(&mut *self.sets.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// `Time`'s scale and pause, for [`DispatchClock::set_clock`] after a
/// world-exclusive callback.
pub(crate) fn engine_clock(world: &World) -> Option<(f32, bool)> {
    world
        .get_resource::<Time>()
        .map(|time| (time.time_scale(), time.paused()))
}
