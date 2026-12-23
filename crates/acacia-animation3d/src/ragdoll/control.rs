use acacia_derive::Component;

/// Fixed-step blend controller for a RagdollMapping. The root names the mapped
/// bone used to retain the character's position when recovering (often pelvis,
/// not skeleton bone zero). Recovery retains the controller's facing and scale;
/// game code selects the get-up animation and facing, not the physics backend.
#[derive(Debug, Clone, PartialEq, Component, serde::Serialize, serde::Deserialize)]
pub struct RagdollControl {
    root_bone: u16,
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

    pub fn new(root_bone: u16) -> Self {
        Self {
            root_bone,
            weight: 0.0,
            start_weight: 0.0,
            target_weight: 0.0,
            elapsed: 0.0,
            duration: 0.0,
            simulating: false,
            recovery_pending: false,
            owns_root_motion: false,
        }
    }

    pub fn root_bone(&self) -> u16 {
        self.root_bone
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

    /// The next fixed tick hands bodies the current pose and kinematic velocity.
    /// A zero duration requests an immediate handoff; positive durations blend.
    pub fn enter(&mut self, seconds: f32) -> Result<(), super::RagdollError> {
        self.transition(true, seconds)
    }

    /// Blend toward the still-running graph. At the start of recovery, retain
    /// the visible root's position instead of dragging it back to the old origin.
    /// Body simulation continues until the blend completes. Reversal starts at
    /// the current weight and does not reset body pose or velocity.
    pub fn recover(&mut self, seconds: f32) -> Result<(), super::RagdollError> {
        self.transition(false, seconds)
    }

    fn transition(&mut self, simulate: bool, seconds: f32) -> Result<(), super::RagdollError> {
        if !Self::valid_transition_seconds(seconds) {
            return Err(super::RagdollError::Duration);
        }
        self.begin_transition(simulate, seconds);
        Ok(())
    }

    /// Whether `seconds` can time a transition: finite and not negative.
    pub(crate) fn valid_transition_seconds(seconds: f32) -> bool {
        seconds.is_finite() && seconds >= 0.0
    }

    /// Start blending toward simulation, or back to animation, over a
    /// duration [`Self::valid_transition_seconds`] accepts.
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
