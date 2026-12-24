//! Script-facing API re-exports.

pub use crate::SpriteAnimationClip;
#[cfg(feature = "render")]
pub use crate::SpriteAnimator;
#[cfg(feature = "render")]
pub use crate::SpriteAnimatorFinishedEvent;
#[cfg(feature = "render")]
pub use crate::SpritePlayError;
#[cfg(feature = "render")]
pub use crate::SpriteReplacement;
