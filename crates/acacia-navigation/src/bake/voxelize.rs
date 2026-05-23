//! Heightfield rasterization. Foundation stub; filled in by the baking
//! fan-out branch.

#![allow(dead_code)] // foundation stub wired by the baking branch

use super::{BakeSurface, NavMeshBakeSettings};
use crate::agent_type::AgentType;

/// A single column span in the voxelized heightfield.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct HeightfieldSpan {
    /// Bottom of the solid span (in cell-height units).
    pub min: u16,
    /// Top of the solid span (in cell-height units).
    pub max: u16,
    /// Whether the span surface is walkable (passes slope / clearance checks).
    pub walkable: bool,
}

/// Voxelized heightfield produced from input surface triangles.
#[derive(Clone, Debug, Default)]
pub(crate) struct Heightfield {
    pub width: u32,
    pub height: u32,
    pub spans: Vec<Vec<HeightfieldSpan>>,
}

/// Rasterize input surfaces into a heightfield.
///
/// Foundation stub: returns an empty heightfield.
pub(crate) fn rasterize_surfaces(
    _surfaces: &[BakeSurface],
    _agent_type: &AgentType,
    _settings: &NavMeshBakeSettings,
) -> Heightfield {
    Heightfield::default()
}
