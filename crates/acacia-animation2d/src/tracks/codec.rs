//! Typed-payload binary codecs for `AnimationClip2D` `.acaciadata` artifacts.

use std::fmt;

use acacia_binary::{BinaryError, typed_payload};
use acacia_core::Asset;

use super::clip::{AnimationClip2D, AnimationClip2DValidationError, StoredAnimationClip2D};

#[derive(Debug)]
pub enum AnimationClip2DCodecError {
    Binary(BinaryError),
    Validation(AnimationClip2DValidationError),
}

impl fmt::Display for AnimationClip2DCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary(err) => write!(f, "binary envelope failure: {err}"),
            Self::Validation(err) => write!(f, "2D animation clip validation failure: {err}"),
        }
    }
}

impl std::error::Error for AnimationClip2DCodecError {}

impl From<BinaryError> for AnimationClip2DCodecError {
    fn from(value: BinaryError) -> Self {
        Self::Binary(value)
    }
}

impl From<AnimationClip2DValidationError> for AnimationClip2DCodecError {
    fn from(value: AnimationClip2DValidationError) -> Self {
        Self::Validation(value)
    }
}

#[cfg(any(feature = "authoring", feature = "render"))]
pub fn encode_animation_clip_2d(stored: &StoredAnimationClip2D) -> Result<Vec<u8>, AnimationClip2DCodecError> {
    let _ = AnimationClip2D::from_stored(stored.clone())?;
    Ok(typed_payload::encode(AnimationClip2D::TYPE_NAME, stored)?)
}

pub fn decode_animation_clip_2d(bytes: &[u8]) -> Result<AnimationClip2D, AnimationClip2DCodecError> {
    let stored: StoredAnimationClip2D = typed_payload::decode(AnimationClip2D::TYPE_NAME, bytes)?;
    Ok(AnimationClip2D::from_stored(stored)?)
}
