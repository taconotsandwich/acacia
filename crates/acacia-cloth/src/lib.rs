#![forbid(unsafe_code)]

pub mod script;

#[cfg(all(test, feature = "runtime"))]
#[path = "tests/authored_ledger/mod.rs"]
mod authored_ledger;
#[cfg(feature = "runtime")]
pub mod cloth_data;
#[cfg(feature = "runtime")]
pub mod collider_sync;
#[cfg(feature = "runtime")]
pub mod collision;
#[cfg(feature = "runtime")]
pub mod constraint;
#[cfg(feature = "runtime")]
pub mod engine;
#[cfg(feature = "runtime")]
pub mod generate;
#[cfg(feature = "runtime-render")]
pub mod mesh_output;
#[cfg(feature = "runtime-render")]
pub mod mesh_source;
#[cfg(feature = "runtime")]
pub mod node_descriptor;
#[cfg(feature = "runtime-render")]
pub mod plugin;
#[cfg(feature = "runtime")]
pub mod self_collision;
#[cfg(feature = "runtime")]
pub mod simulation_plugin;
#[cfg(feature = "runtime")]
pub mod solver;

#[cfg(feature = "runtime")]
pub use cloth_data::{
    BendConstraint, CapsuleColliderDef, ClothCapsuleCollider, ClothData, ClothParticle, ClothSkinningCoefficient,
    ClothSphereCollider, DistanceConstraint, SphereColliderDef,
};
#[cfg(feature = "runtime")]
pub use collider_sync::{cloth_collider_sync_system, resolve_capsule, resolve_sphere};
#[cfg(feature = "runtime")]
pub use constraint::{generate_bend_constraints, generate_stretch_constraints};
#[cfg(feature = "runtime")]
pub use generate::{ClothGeometry, apply_pinning, clear_generated_geometry, vertex_inv_mass};
#[cfg(feature = "runtime-render")]
pub use mesh_output::{ClothMeshOutput, cloth_mesh_output_sync_system, cloth_mesh_output_upload_system};
#[cfg(feature = "runtime-render")]
pub use mesh_source::{ClothGeometryCache, cloth_geometry_system, resolve_cloth_geometry};
#[cfg(feature = "runtime")]
pub use node_descriptor::register_cloth_descriptor;
#[cfg(feature = "runtime-render")]
pub use plugin::ClothPlugin;
#[cfg(feature = "runtime")]
pub use simulation_plugin::{ClothSimulationPlugin, cloth_fixed_update_system};
#[cfg(feature = "runtime")]
pub use solver::simulate;
