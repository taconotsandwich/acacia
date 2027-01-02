//! The 2D errors a C# exception names, beside the shared animation ones of
//! `acacia_animation_ffi::refusal`. The numbers are `RefusalKind`'s in C#.

use std::fmt::Display;

use acacia_animation2d::skeleton::RuntimeSkin2DError;
use acacia_animation2d::{Animator2DError, SpritePlayError};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_refusal;

const ANIMATOR_2D: u8 = 5;
const SPRITE_PLAY: u8 = 6;
const RUNTIME_SKIN_2D: u8 = 7;

fn record(status: StatusCode, kind: u8, code: u8, error: &impl Display) -> StatusCode {
    set_refusal(kind, code, &error.to_string());
    status
}

pub(crate) fn refuse_animator(error: &Animator2DError) -> StatusCode {
    record(StatusCode::InvalidArgument, ANIMATOR_2D, *error as u8, error)
}

pub(crate) fn refuse_sprite(error: &SpritePlayError) -> StatusCode {
    record(StatusCode::InvalidArgument, SPRITE_PLAY, *error as u8, error)
}

pub(crate) fn refuse_runtime_skin(status: StatusCode, error: &RuntimeSkin2DError) -> StatusCode {
    record(status, RUNTIME_SKIN_2D, *error as u8, error)
}
