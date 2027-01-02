use acacia_animation_core::{AnimationCheckpointError, AnimationPlayError, RagdollTransitionError};
use acacia_ffi_abi::last_error::take_refusal;
use acacia_scripting_core::StatusCode;

use crate::refusal::{refuse, refuse_ragdoll};

#[test]
fn a_refused_call_keeps_the_number_of_its_error() {
    assert_eq!(refuse(&AnimationPlayError::InvalidSpeed), StatusCode::InvalidArgument);
    assert_eq!(take_refusal(), 1);
    refuse(&AnimationCheckpointError::Pending);
    assert_eq!(take_refusal(), 4 * 256 + 3);
}

#[test]
fn a_refused_ragdoll_says_what_is_missing() {
    assert_eq!(
        refuse_ragdoll(RagdollTransitionError::MissingMapping),
        StatusCode::ComponentNotFound
    );
    assert_eq!(take_refusal(), 3 * 256 + 2);
    assert_eq!(
        refuse_ragdoll(RagdollTransitionError::Duration),
        StatusCode::InvalidArgument
    );
    assert_eq!(take_refusal(), 3 * 256 + 3);
}
