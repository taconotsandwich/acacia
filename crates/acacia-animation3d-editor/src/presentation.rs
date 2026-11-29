//! The animation editor's panel text: the clip preview's rows, montage,
//! motion database and retarget captions, a skeleton's structure, and the
//! viewport markers of each open preview.

pub mod clip_preview;
mod markers;
pub mod montage;
pub mod motion_database;
pub(crate) mod registration;
pub mod retarget;
pub(crate) mod skeleton;
#[cfg(feature = "animation2d")]
pub(crate) mod sprite_preview;
pub(crate) mod viewport;
