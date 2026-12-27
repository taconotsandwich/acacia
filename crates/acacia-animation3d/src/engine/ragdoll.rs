//! Ragdoll requests as Rust scripts and the C ABI make them: what a transition
//! checks before it starts, and the state a script reads back.

use crate::components::Animator3D;
use crate::ragdoll::{RagdollControl, RagdollMapping3D};
use acacia_animation_core::{AnimationUpdateMode, RagdollState, RagdollTransitionError};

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

/// A transition into or out of the ragdoll of a node with `animator` and an
/// authored `mapping`, blending over `seconds`. A node without a mapping is
/// refused even when the `RagdollControl` the engine added beside its mapping
/// outlived it, since no body would follow.
pub fn check_transition(
    animator: Option<&Animator3D>,
    mapping: Option<&RagdollMapping3D>,
    seconds: f32,
) -> Result<f32, RagdollTransitionError> {
    check_animator(animator, true)?;
    if mapping.is_none() {
        return Err(RagdollTransitionError::MissingMapping);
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

/// What a script reads of the ragdoll of a node with an authored `mapping` and
/// its `control`: nothing without a mapping, even when a control outlived it.
pub fn state(mapping: Option<&RagdollMapping3D>, control: Option<&RagdollControl>) -> Option<RagdollState> {
    mapping.and(control).map(|control| RagdollState {
        phase: control.phase(),
        weight: control.weight(),
        owns_root_motion: control.owns_root_motion(),
    })
}
