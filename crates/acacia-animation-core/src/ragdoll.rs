#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RagdollPhase {
    Animated,
    Entering,
    Simulated,
    Recovering,
}

/// Where a ragdoll controller is between animation and simulation, as a
/// script reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RagdollState {
    pub phase: RagdollPhase,
    /// Zero shows the animated pose; one shows the simulated bodies.
    pub weight: f32,
    pub owns_root_motion: bool,
}

/// Why a request to enter or leave a ragdoll did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RagdollTransitionError {
    #[error("entity has no Animator3D")]
    MissingAnimator,
    #[error("ragdoll requires Animator3D.UpdateMode = Fixed")]
    UpdateMode,
    #[error("entity has no RagdollMapping3D; author one on the prefab")]
    MissingMapping,
    #[error("ragdoll transition duration must be finite and nonnegative")]
    Duration,
}
