//! The acacia-rendering2d package's editor. It composes the world transform
//! of a 2D node with the runtime's transform math, and describes the 2D
//! cameras a Play session draws with, registering with the editor and its
//! runtime rather than either knowing 2D rendering.

#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
mod camera_status;
#[cfg(feature = "tweening")]
mod tween_preview;
#[cfg(feature = "host")]
mod world_transform;
#[cfg(feature = "world-view")]
mod world_view;

#[cfg(all(test, feature = "host"))]
#[path = "tests/inspector.rs"]
mod tests;
