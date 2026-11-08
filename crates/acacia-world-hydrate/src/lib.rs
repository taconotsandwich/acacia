//! Load imported asset artifacts straight into a live `World`.
//!
//! Editor-time worlds have no built runtime catalog: a fresh project's meshes,
//! materials, and animation clips exist only as artifacts in its import store,
//! so the `AssetServer` catalog path resolves none of them. These hydrators read
//! those artifacts through a caller-supplied `resolve` closure and set the
//! handles loaded directly, which is what lets an editor viewport draw imported
//! geometry before anything has been packaged.
//!
//! Both the interactive viewport and the offscreen screenshot renderer hydrate
//! through this crate, so what a screenshot shows matches what the viewport
//! draws.

#![forbid(unsafe_code)]

#[cfg(feature = "animation3d")]
mod animation;
mod material;
mod mesh;

#[cfg(feature = "animation3d")]
pub use animation::{hydrate_animation_assets, refresh_animation_assets};
pub use material::{clear_direct_hydrated_material_assets, hydrate_material_assets};
pub use mesh::{hydrate_mesh_assets, rehydrate_mesh_assets, remove_mesh_assets};
