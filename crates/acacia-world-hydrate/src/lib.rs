//! Load imported asset artifacts straight into a live `World`.
//!
//! Editor-time worlds have no built runtime catalog: a fresh project's meshes
//! and materials exist only as artifacts in its import store, so the
//! `AssetServer` catalog path resolves none of them. These hydrators read
//! those artifacts through a caller-supplied `ArtifactReader`, hand back the
//! ones that do not decode, and set the handles loaded directly, which is what
//! lets an editor viewport draw imported geometry before anything has been
//! packaged.
//!
//! Both the interactive viewport and the offscreen screenshot renderer hydrate
//! through this crate, so what a screenshot shows matches what the viewport
//! draws.

#![forbid(unsafe_code)]

mod material;
mod mesh;
#[cfg(test)]
#[path = "tests/artifacts.rs"]
mod test_artifacts;

pub use material::{clear_direct_hydrated_material_assets, hydrate_material_assets};
pub use mesh::{hydrate_mesh_assets, rehydrate_mesh_assets, remove_mesh_assets};
