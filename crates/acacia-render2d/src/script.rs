//! Script-facing API re-exports.

#[cfg(feature = "render")]
pub use crate::Camera2D;
pub use crate::Sprite;
#[cfg(feature = "render")]
pub use crate::SpriteRenderer;
pub use crate::TextureAtlas;
