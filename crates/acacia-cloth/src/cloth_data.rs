use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Per-particle state for cloth simulation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClothParticle {
    pub position: Vec3,
    pub prev_position: Vec3,
    pub velocity: Vec3,
    /// Inverse mass. 0 = pinned (immovable).
    pub inv_mass: f32,
}

impl ClothParticle {
    /// Create a new particle at the given position with uniform mass.
    pub fn new(position: Vec3, inv_mass: f32) -> Self {
        Self {
            position,
            prev_position: position,
            velocity: Vec3::ZERO,
            inv_mass,
        }
    }
}

/// Stretch constraint between two particles.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DistanceConstraint {
    pub p1: usize,
    pub p2: usize,
    pub rest_length: f32,
}

/// Bend constraint between four particles sharing an edge.
///
/// Vertices p1 and p2 form the shared edge. p3 and p4 are the opposite
/// vertices in the two adjacent triangles.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BendConstraint {
    pub p1: usize,
    pub p2: usize,
    pub p3: usize,
    pub p4: usize,
    pub rest_angle: f32,
}

/// Per-vertex skinning coefficient.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[repr(C)]
pub struct ClothSkinningCoefficient {
    pub max_distance: f32,
    pub collision_sphere_distance: f32,
}

/// Simplified capsule collider definition for cloth-body collision.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CapsuleColliderDef {
    pub start: Vec3,
    pub end: Vec3,
    pub radius: f32,
}

/// Simplified sphere collider definition for cloth-body collision.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SphereColliderDef {
    pub center: Vec3,
    pub radius: f32,
}

/// Main cloth simulation component.
///
/// Contains all simulation state and parameters for a single cloth instance.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClothData {
    pub particles: Vec<ClothParticle>,
    pub stretch_constraints: Vec<DistanceConstraint>,
    pub bend_constraints: Vec<BendConstraint>,
    pub coefficients: Vec<ClothSkinningCoefficient>,

    // Simulation parameters
    /// Stretch constraint stiffness, 0..1, default 1.0.
    pub stretch_stiffness: f32,
    /// Bend constraint stiffness, 0..1, default 0.0.
    pub bend_stiffness: f32,
    /// Velocity damping factor, 0..1, default 0.0.
    pub damping: f32,
    /// Constant external acceleration applied to all particles (wind, etc.).
    pub external_acceleration: Vec3,
    /// Whether gravity is applied.
    pub use_gravity: bool,
    /// Gravity vector (only used when `use_gravity` is true).
    pub gravity: Vec3,
    /// Surface friction coefficient, 0..1.
    pub friction: f32,
    /// Self-collision distance. 0 = disabled.
    pub self_collision_distance: f32,
    /// World collision skin thickness.
    pub world_collision_distance: f32,
    /// Number of constraint solver substeps per tick. Default 10.
    pub solver_frequency: u32,

    // Body colliders
    pub capsule_colliders: Vec<CapsuleColliderDef>,
    pub sphere_colliders: Vec<SphereColliderDef>,
}

impl Component for ClothData {
    fn name() -> &'static str {
        "Cloth3D"
    }
}

impl Default for ClothData {
    fn default() -> Self {
        Self {
            particles: Vec::new(),
            stretch_constraints: Vec::new(),
            bend_constraints: Vec::new(),
            coefficients: Vec::new(),
            stretch_stiffness: 1.0,
            bend_stiffness: 0.0,
            damping: 0.0,
            external_acceleration: Vec3::ZERO,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            friction: 0.0,
            self_collision_distance: 0.0,
            world_collision_distance: 0.0,
            solver_frequency: 10,
            capsule_colliders: Vec::new(),
            sphere_colliders: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_name_matches_3d_public_api() {
        assert_eq!(ClothData::name(), "Cloth3D");
    }
}
