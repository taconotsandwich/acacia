//! ORCA half-plane computation. Foundation stubs; filled in by the rvo
//! fan-out branch.

#![allow(dead_code)] // foundation stub wired by the rvo branch

use glam::Vec2;

/// A 2D half-plane constraint of the form `n . (v - p) >= 0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrcaPlane {
    /// Point on the half-plane boundary.
    pub point: Vec2,
    /// Outward normal of the half-plane.
    pub normal: Vec2,
}

/// Compute the ORCA half-plane between two agents on a collision course.
///
/// Foundation stub: returns a degenerate plane through the origin. The rvo
/// branch will compute the actual ORCA construction.
pub(crate) fn compute_agent_orca_plane(
    _self_position: Vec2,
    _self_velocity: Vec2,
    _self_radius: f32,
    _other_position: Vec2,
    _other_velocity: Vec2,
    _other_radius: f32,
    _time_horizon: f32,
) -> OrcaPlane {
    OrcaPlane {
        point: Vec2::ZERO,
        normal: Vec2::Y,
    }
}
