//! Simple Stupid Funnel Algorithm (SSFA) for smoothing an A* polygon
//! corridor into a straight-line waypoint sequence. Foundation stub; filled
//! in by the pathfind fan-out branch.

#![allow(dead_code)] // foundation stub wired by the pathfind branch

use glam::Vec3;

use super::Corridor;
use crate::navmesh::NavMesh;
use crate::path::NavPath;

/// Smooth an A* polygon corridor into a waypoint path using SSFA.
///
/// Foundation stub: returns [`NavPath::empty`].
pub(crate) fn smooth_corridor(
    _navmesh: &NavMesh,
    _corridor: &Corridor,
    _start: Vec3,
    _goal: Vec3,
) -> NavPath {
    NavPath::empty()
}
