//! The refused call a C# animation exception names the reason of.

use std::fmt::Display;

use acacia_animation_core::{
    AnimationCheckpointError, AnimationPlayError, GraphInstanceError, MontageSectionError, RagdollTransitionError,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_refusal;

/// An error of a script call on an animator, with the numbers C# knows it by.
pub trait AnimationRefusal: Display {
    /// The number of the error type: `RefusalKind` in C#.
    const KIND: u8;

    /// The value of the C# enum member of the same name.
    fn code(&self) -> u8;
}

/// Record `error` as the last error, for the C# exception of its type, and
/// return `status`.
pub fn refuse_as<E: AnimationRefusal>(status: StatusCode, error: &E) -> StatusCode {
    set_refusal(E::KIND, error.code(), &error.to_string());
    status
}

/// [`refuse_as`] with [`StatusCode::InvalidArgument`].
pub fn refuse<E: AnimationRefusal>(error: &E) -> StatusCode {
    refuse_as(StatusCode::InvalidArgument, error)
}

/// Status of a refused ragdoll transition.
pub fn refuse_ragdoll(error: RagdollTransitionError) -> StatusCode {
    let status = match error {
        RagdollTransitionError::MissingAnimator | RagdollTransitionError::MissingMapping => {
            StatusCode::ComponentNotFound
        }
        _ => StatusCode::InvalidArgument,
    };
    refuse_as(status, &error)
}

impl AnimationRefusal for AnimationPlayError {
    const KIND: u8 = 0;

    fn code(&self) -> u8 {
        *self as u8
    }
}

impl AnimationRefusal for GraphInstanceError {
    const KIND: u8 = 1;

    fn code(&self) -> u8 {
        *self as u8
    }
}

impl AnimationRefusal for MontageSectionError {
    const KIND: u8 = 2;

    fn code(&self) -> u8 {
        *self as u8
    }
}

impl AnimationRefusal for RagdollTransitionError {
    const KIND: u8 = 3;

    fn code(&self) -> u8 {
        *self as u8
    }
}

impl AnimationRefusal for AnimationCheckpointError {
    const KIND: u8 = 4;

    fn code(&self) -> u8 {
        match self {
            Self::MissingAnimator => 0,
            Self::NoCheckpointStore => 1,
            Self::WorldDropped => 2,
            Self::Pending => 3,
            Self::CaptureRejected(_) => 4,
            _ => 5,
        }
    }
}
