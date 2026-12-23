//! Ragdoll requests as Rust scripts and the C ABI make them: what a transition
//! checks before it starts, and the state a script reads back.

use crate::components::Animator3D;
use crate::ragdoll::{RagdollControl, RagdollState, RagdollTransitionError};
use crate::update_mode::AnimationUpdateMode;

/// The animator a ragdoll request runs on: present, and ticking on the fixed
/// clock when `require_fixed` asks for it. A request deferred to later needs
/// only the animator now; the clock is checked when the request runs.
pub fn check_animator(animator: Option<&Animator3D>, require_fixed: bool) -> Result<(), RagdollTransitionError> {
    let animator = animator.ok_or(RagdollTransitionError::MissingAnimator)?;
    if require_fixed && animator.update_mode() != AnimationUpdateMode::Fixed {
        return Err(RagdollTransitionError::UpdateMode);
    }
    Ok(())
}

/// A transition into or out of the ragdoll of a node with `animator` and
/// `control`, blending over `seconds`.
pub fn check_transition(
    animator: Option<&Animator3D>,
    control: Option<&RagdollControl>,
    seconds: f32,
) -> Result<f32, RagdollTransitionError> {
    check_animator(animator, true)?;
    if control.is_none() {
        return Err(RagdollTransitionError::Unconfigured);
    }
    if !RagdollControl::valid_transition_seconds(seconds) {
        return Err(RagdollTransitionError::Duration);
    }
    Ok(seconds)
}

/// Start a checked transition: toward the simulated bodies when `simulate`,
/// back to the animated pose otherwise.
pub fn apply_transition(control: &mut RagdollControl, simulate: bool, seconds: f32) {
    control.begin_transition(simulate, seconds);
}

/// What a script reads of a ragdoll controller.
pub fn state(control: &RagdollControl) -> RagdollState {
    RagdollState {
        phase: control.phase(),
        weight: control.weight(),
        owns_root_motion: control.owns_root_motion(),
    }
}
