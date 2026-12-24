use acacia_derive::Component;

/// Fixed-step blend state of a [`RagdollMapping`](super::RagdollMapping),
/// which the engine adds beside every mapping and alone writes. Scripts start
/// a transition through `Animator3D`. Recovery keeps the mapping's recovery
/// root bone in place and retains the controller's facing and scale; game code
/// selects the get-up animation and facing, not the physics backend.
#[derive(Debug, Clone, Default, PartialEq, Component, serde::Serialize, serde::Deserialize)]
pub struct RagdollControl {
    weight: f32,
    start_weight: f32,
    target_weight: f32,
    elapsed: f32,
    duration: f32,
    simulating: bool,
    recovery_pending: bool,
    owns_root_motion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RagdollPhase {
    Animated,
    Entering,
    Simulated,
    Recovering,
}

impl RagdollControl {
    pub(crate) fn valid_state(&self) -> bool {
        [self.weight, self.start_weight, self.target_weight]
            .iter()
            .all(|weight| weight.is_finite() && (0.0..=1.0).contains(weight))
            && (self.target_weight == 0.0 || self.target_weight == 1.0)
            && self.elapsed.is_finite()
            && self.duration.is_finite()
            && self.elapsed >= 0.0
            && self.duration >= self.elapsed
            && (!self.recovery_pending || (self.simulating && self.target_weight == 0.0))
            && (!self.owns_root_motion || self.simulating)
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }

    pub fn phase(&self) -> RagdollPhase {
        if self.target_weight > 0.0 {
            if self.weight == 1.0 {
                RagdollPhase::Simulated
            } else {
                RagdollPhase::Entering
            }
        } else if self.simulating {
            RagdollPhase::Recovering
        } else {
            RagdollPhase::Animated
        }
    }

    pub fn owns_root_motion(&self) -> bool {
        self.owns_root_motion
    }

    /// Whether `seconds` can time a transition: finite and not negative.
    pub(crate) fn valid_transition_seconds(seconds: f32) -> bool {
        seconds.is_finite() && seconds >= 0.0
    }

    /// Start blending toward simulation, or back to animation, over a
    /// duration [`Self::valid_transition_seconds`] accepts. Entering hands
    /// the bodies the current pose and kinematic velocity on the next fixed
    /// tick, at once for a zero duration. Recovery keeps the visible root's
    /// position instead of dragging it back to the old origin, and simulation
    /// continues until its blend completes. Reversing starts from the current
    /// weight and keeps the bodies' pose and velocity; a repeated request
    /// changes nothing.
    pub(crate) fn begin_transition(&mut self, simulate: bool, seconds: f32) {
        let target = if simulate { 1.0 } else { 0.0 };
        if self.target_weight == target {
            return;
        }
        self.start_weight = self.weight;
        self.target_weight = target;
        self.elapsed = 0.0;
        self.duration = seconds;
        self.recovery_pending = !simulate && self.simulating;
    }

    #[cfg(any(feature = "physics", test))]
    pub(crate) fn advance(&mut self, dt: f32) {
        self.elapsed = (self.elapsed + dt).min(self.duration);
        let alpha = if self.duration == 0.0 {
            1.0
        } else {
            self.elapsed / self.duration
        };
        self.weight = self.start_weight + (self.target_weight - self.start_weight) * alpha;
        self.simulating = self.target_weight > 0.0 || self.weight > 0.0;
        self.owns_root_motion = self.simulating;
    }

    #[cfg(feature = "physics")]
    pub(crate) fn simulating(&self) -> bool {
        self.simulating
    }

    #[cfg(feature = "physics")]
    pub(crate) fn take_recovery(&mut self) -> bool {
        std::mem::take(&mut self.recovery_pending)
    }

    #[cfg(feature = "physics")]
    pub(crate) fn release_root_motion(&mut self) {
        self.owns_root_motion = false;
    }
}

#[cfg(test)]
#[path = "../tests/ragdoll/control.rs"]
mod tests;
