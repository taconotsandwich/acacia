//! Cross-crate engine plumbing for `acacia-physics-core`.
//!
//! Writes the dimension crates' physics steps make to shared components that
//! scripts only read.

use crate::joint::Joint;
use crate::math::PhysicsVector;

/// Mark `joint` broken: the physics step removes its constraint once force or
/// torque exceed a break limit. Nothing clears the mark, so a broken joint is
/// never rebuilt.
pub fn break_joint<V: PhysicsVector, J>(joint: &mut Joint<V, J>) {
    joint.broken = true;
}
