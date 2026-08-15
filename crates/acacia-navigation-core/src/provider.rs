//! Dimension-neutral runtime query boundary for navigation agents.

use glam::Vec3;

use crate::path::NavPath3D;

/// Path and generation data consumed by dimension-specific agent systems.
pub trait NavigationQueryProvider {
    fn navmesh_generation(&self, agent_type_id: u32) -> u32;
    fn tiled_navmesh_generation(&self, agent_type_id: u32) -> u64;
    fn find_path(&self, start: Vec3, goal: Vec3, agent_type_id: u32) -> NavPath3D;
}
