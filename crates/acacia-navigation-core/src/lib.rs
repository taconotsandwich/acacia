//! Dimension-agnostic navigation data, search, serialization, and avoidance.

pub mod agent_type;
pub mod area;
pub mod bvh;
mod cluster;
pub mod navmesh;
pub mod off_mesh_link;
#[doc(hidden)]
pub mod pathfind;
pub mod rvo;
pub mod serialize;
