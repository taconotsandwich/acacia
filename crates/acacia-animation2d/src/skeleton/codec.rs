//! Typed-payload binary codecs for `Skeleton2D` and `Skin2D` `.acaciadata` artifacts.

use std::fmt;

use acacia_binary::{BinaryError, typed_payload};
use acacia_core::Asset;

use super::asset::{Skeleton2D, StoredSkeleton2D};
use super::skin::{Skin2D, StoredSkin2D};
use super::types::SkeletonValidationError;

#[derive(Debug)]
pub enum SkeletonCodecError {
    Binary(BinaryError),
    Validation(SkeletonValidationError),
}

impl fmt::Display for SkeletonCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary(err) => write!(f, "binary envelope failure: {err}"),
            Self::Validation(err) => write!(f, "skeleton validation failure: {err}"),
        }
    }
}

impl std::error::Error for SkeletonCodecError {}

impl From<BinaryError> for SkeletonCodecError {
    fn from(value: BinaryError) -> Self {
        Self::Binary(value)
    }
}

impl From<SkeletonValidationError> for SkeletonCodecError {
    fn from(value: SkeletonValidationError) -> Self {
        Self::Validation(value)
    }
}

#[cfg(any(feature = "authoring", feature = "render"))]
pub fn encode_skeleton_2d(stored: &StoredSkeleton2D) -> Result<Vec<u8>, SkeletonCodecError> {
    let _ = Skeleton2D::from_stored(stored.clone())?;
    Ok(typed_payload::encode(Skeleton2D::TYPE_NAME, stored)?)
}

pub fn decode_skeleton_2d(bytes: &[u8]) -> Result<Skeleton2D, SkeletonCodecError> {
    let stored: StoredSkeleton2D = typed_payload::decode(Skeleton2D::TYPE_NAME, bytes)?;
    Ok(Skeleton2D::from_stored(stored)?)
}

#[cfg(any(feature = "authoring", feature = "render"))]
pub fn encode_skin_2d(stored: &StoredSkin2D) -> Result<Vec<u8>, SkeletonCodecError> {
    let _ = Skin2D::from_stored(stored, None)?;
    Ok(typed_payload::encode(Skin2D::TYPE_NAME, stored)?)
}

pub fn decode_skin_2d(bytes: &[u8]) -> Result<Skin2D, SkeletonCodecError> {
    let stored: StoredSkin2D = typed_payload::decode(Skin2D::TYPE_NAME, bytes)?;
    Ok(Skin2D::from_stored(&stored, None)?)
}
