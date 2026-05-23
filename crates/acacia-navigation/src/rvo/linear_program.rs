//! 2D/3D linear program solver for velocity selection under ORCA half-plane
//! constraints. Foundation stubs; filled in by the rvo fan-out branch.

#![allow(dead_code)] // foundation stub wired by the rvo branch

use glam::Vec2;

use super::orca::OrcaPlane;

/// Solve a 2D LP: find the velocity closest to `preferred` that satisfies all
/// half-plane constraints and lies within a disk of radius `max_speed`.
///
/// Foundation stub: returns `preferred` clamped to `max_speed`. The rvo branch
/// will implement the incremental LP described by van den Berg et al.
pub(crate) fn solve_lp_2d(_planes: &[OrcaPlane], preferred: Vec2, max_speed: f32) -> Vec2 {
    let len = preferred.length();
    if len > max_speed && len > 0.0 {
        preferred * (max_speed / len)
    } else {
        preferred
    }
}

/// 3D LP fallback used when the 2D LP is infeasible. Selects the safest
/// velocity by minimizing the maximum constraint violation.
///
/// Foundation stub: returns `Vec2::ZERO`.
pub(crate) fn solve_lp_3d_fallback(_planes: &[OrcaPlane], _begin: usize, _max_speed: f32) -> Vec2 {
    Vec2::ZERO
}
