//! The acacia-rendering3d package's editor. It describes the 3D cameras a
//! Play session draws with, and reads the project's imported meshes and
//! materials into the worlds drawn outside the World View, registering with
//! the editor runtime rather than the runtime knowing 3D rendering.

#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
mod camera_status;
#[cfg(feature = "runtime")]
mod imported_assets;
