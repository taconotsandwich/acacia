//! Script-facing API re-exports.

#[cfg(feature = "render")]
pub use crate::Animator2D;
#[cfg(feature = "render")]
pub use crate::Animator2DFinishedEvent;
pub use crate::SpriteAnimationClip;
#[cfg(feature = "render")]
pub use crate::SpritePlayError;
#[cfg(feature = "render")]
pub use crate::SpriteReplacement;
