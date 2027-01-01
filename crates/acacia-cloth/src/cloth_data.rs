use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, Entity, Vector3};
use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::engine;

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
///
/// `max_distance` is how far the vertex may travel from the position it was
/// generated at; `0` means it may not travel at all, i.e. the vertex is pinned.
/// [`crate::generate::vertex_inv_mass`] is the single place that reads it, and
/// [`Default`] leaves it at `0`, so an author who adds an entry gets a pinned
/// vertex — the Unity `ClothSkinningCoefficient` convention.
///
/// `collision_sphere_distance` is the radius of the collision sphere the vertex
/// carries into a contact with a body collider, read by
/// [`crate::collision::vertex_collision_radius`]. It inflates the particle where
/// `world_collision_distance` inflates the collider, so a vertex that authors
/// one is held that much further off every capsule and sphere. The engine has no
/// skinned pose to hang the PhysX backstop reading off — a cloth's particles are
/// generated from the mesh and simulated from there — and this crate has
/// documented the field as a radius since it was declared.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[repr(C)]
#[non_exhaustive]
pub struct ClothSkinningCoefficient {
    pub max_distance: f32,
    pub collision_sphere_distance: f32,
}

impl ClothSkinningCoefficient {
    /// This coefficient letting the vertex move `max_distance` from its
    /// skinned position.
    #[must_use]
    pub fn with_max_distance(mut self, max_distance: f32) -> Self {
        self.max_distance = max_distance;
        self
    }

    /// This coefficient with a collision sphere of radius
    /// `collision_sphere_distance` around the vertex.
    #[must_use]
    pub fn with_collision_sphere_distance(mut self, collision_sphere_distance: f32) -> Self {
        self.collision_sphere_distance = collision_sphere_distance;
        self
    }
}

/// World-space capsule the contact stage resolves a particle against.
///
/// Derived every tick from the capsule `Collider3D` of an entity the cloth
/// lists in `Cloth::colliders`; nothing authors one directly.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CapsuleColliderDef {
    pub start: Vec3,
    pub end: Vec3,
    pub radius: f32,
}

/// World-space sphere the contact stage resolves a particle against.
///
/// Derived every tick from a sphere `Collider3D`, the same way
/// [`CapsuleColliderDef`] is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SphereColliderDef {
    pub center: Vec3,
    pub radius: f32,
}

/// Why a write to a [`Cloth`] setting was rejected.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ClothConfigError {
    #[error("{field} must be finite and in 0..=1, got {value}")]
    OutOfUnitInterval { field: &'static str, value: f32 },
    #[error("{field} must be finite and non-negative, got {value}")]
    NegativeOrNonFinite { field: &'static str, value: f32 },
    #[error("{field} must have finite components")]
    NonFiniteVec3 { field: &'static str },
    #[error("solver frequency must be > 0")]
    ZeroSolverFrequency,
    /// The node is dead or has no cloth.
    #[error("the node is dead or has no cloth")]
    MissingCloth,
}

/// Main cloth simulation component.
///
/// Contains all simulation state and parameters for a single cloth instance.
#[derive(Clone, Debug, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct Cloth {
    /// Mesh the cloth's particles and constraints are generated from.
    /// [`AssetId::NIL`] (the default) means the cloth has no authored geometry:
    /// it stays empty and the solver has nothing to iterate.
    ///
    /// Held as a bare [`AssetId`] rather than an `AssetRef<Mesh>` because
    /// `Mesh` lives in acacia-mesh, which the gpu-free `runtime` feature does
    /// not pull in — the same reason `ParticleEffect::texture` holds a bare id.
    /// The two serialize identically (an asset id string) and the node loader
    /// derives the load dependency from the descriptor's `AssetRef` field type,
    /// not from the Rust type, so the mesh is still fetched with the node.
    pub(crate) mesh: AssetId,

    /// Mesh id [`Self::particles`] and the constraint lists were last generated
    /// from; [`AssetId::NIL`] when nothing has been generated.
    ///
    /// Derived bookkeeping, never serialized: generation output must not reach
    /// the authored document, and a loaded cloth must re-derive from whatever
    /// [`Self::mesh`] names now. Only `runtime-render` generates geometry, so
    /// only it keeps the field.
    #[cfg(feature = "runtime-render")]
    #[serde(skip)]
    pub(crate) generated_mesh: AssetId,

    pub(crate) particles: Vec<ClothParticle>,
    pub(crate) stretch_constraints: Vec<DistanceConstraint>,
    pub(crate) bend_constraints: Vec<BendConstraint>,
    /// Per-vertex coefficients, index-aligned with [`Self::particles`]. Shorter
    /// than the particle list (empty, by default) leaves the remaining vertices
    /// free.
    pub(crate) coefficients: Vec<ClothSkinningCoefficient>,

    // Simulation parameters
    /// Stretch constraint stiffness, 0..1, default 1.0.
    pub(crate) stretch_stiffness: f32,
    /// Bend constraint stiffness, 0..1, default 0.0.
    pub(crate) bend_stiffness: f32,
    /// Velocity damping factor, 0..1, default 0.0.
    pub(crate) damping: f32,
    /// Constant external acceleration applied to all particles (wind, etc.).
    pub(crate) external_acceleration: Vector3,
    /// Whether gravity is applied.
    pub(crate) use_gravity: bool,
    /// Gravity vector (only used when `use_gravity` is true).
    pub(crate) gravity: Vector3,
    /// Surface friction coefficient, 0..1. The share of a contacting particle's
    /// motion along the collider surface that the contact rubs off; 0 (the
    /// default) leaves a contact frictionless.
    pub(crate) friction: f32,
    /// Self-collision distance. 0 = disabled. Belongs below the mesh's shortest
    /// edge, or the pass and the stretch constraints disagree forever.
    pub(crate) self_collision_distance: f32,
    /// World collision skin thickness.
    pub(crate) world_collision_distance: f32,
    /// Number of constraint solver substeps per tick. Default 10.
    pub(crate) solver_frequency: u32,

    // Body colliders
    /// Entities whose sphere or capsule `Collider3D` the cloth collides with,
    /// in authored order.
    ///
    /// Authored as node references: [`crate::node_descriptor`] saves each as
    /// its node id and resolves it back on load, so serde skips the field, as
    /// an entity handle is a generational index into one running world and
    /// means nothing in a document.
    #[serde(skip)]
    #[entities]
    pub(crate) colliders: Vec<Entity>,

    /// World-space capsules the contact stage reads, rebuilt from
    /// [`Self::colliders`] before every solver tick by
    /// [`crate::collider_sync::cloth_collider_sync_system`].
    ///
    /// Derived bookkeeping: a collider whose entity has gone away is simply
    /// absent from the next rebuild, so the solver never has to know that an
    /// entity can die.
    #[serde(skip)]
    pub(crate) resolved_capsules: Vec<CapsuleColliderDef>,
    /// World-space spheres the contact stage reads, derived from
    /// [`Self::colliders`] the same way [`Self::resolved_capsules`] is.
    #[serde(skip)]
    pub(crate) resolved_spheres: Vec<SphereColliderDef>,
    /// Last tick's resolved capsules, retained only to derive collider velocity.
    #[serde(skip)]
    pub(crate) previous_resolved_capsules: Vec<CapsuleColliderDef>,
    /// Last tick's resolved spheres, retained only to derive collider velocity.
    #[serde(skip)]
    pub(crate) previous_resolved_spheres: Vec<SphereColliderDef>,
    /// The entity each of [`Self::resolved_capsules`] came from.
    #[serde(skip)]
    #[entities]
    pub(crate) resolved_capsule_sources: Vec<Entity>,
    /// The entity each of [`Self::resolved_spheres`] came from.
    #[serde(skip)]
    #[entities]
    pub(crate) resolved_sphere_sources: Vec<Entity>,
    /// Listed entities that contributed nothing last tick, kept so a skip is
    /// reported when it starts rather than on every tick it lasts.
    #[serde(skip)]
    #[entities]
    pub(crate) skipped_colliders: Vec<Entity>,
}

impl Default for Cloth {
    fn default() -> Self {
        Self {
            mesh: AssetId::NIL,
            #[cfg(feature = "runtime-render")]
            generated_mesh: AssetId::NIL,
            particles: Vec::new(),
            stretch_constraints: Vec::new(),
            bend_constraints: Vec::new(),
            coefficients: Vec::new(),
            stretch_stiffness: 1.0,
            bend_stiffness: 0.0,
            damping: 0.0,
            external_acceleration: Vector3::ZERO,
            use_gravity: true,
            gravity: Vector3::new(0.0, -9.81, 0.0),
            friction: 0.0,
            self_collision_distance: 0.0,
            world_collision_distance: 0.0,
            solver_frequency: 10,
            colliders: Vec::new(),
            resolved_capsules: Vec::new(),
            resolved_spheres: Vec::new(),
            previous_resolved_capsules: Vec::new(),
            previous_resolved_spheres: Vec::new(),
            resolved_capsule_sources: Vec::new(),
            resolved_sphere_sources: Vec::new(),
            skipped_colliders: Vec::new(),
        }
    }
}

/// Script accessors. Setters validate through [`crate::engine`], the same
/// checks the C ABI runs, and leave the cloth unchanged on `Err`.
impl Cloth {
    /// Stretch constraint stiffness, 0..1.
    pub fn stretch_stiffness(&self) -> f32 {
        self.stretch_stiffness
    }

    /// Set the stretch constraint stiffness; rejects a value outside 0..1.
    pub fn set_stretch_stiffness(&mut self, value: f32) -> Result<(), ClothConfigError> {
        let value = engine::check_set_stretch_stiffness(self, value)?;
        engine::apply_set_stretch_stiffness(self, value);
        Ok(())
    }

    /// This cloth with the given stretch constraint stiffness.
    pub fn with_stretch_stiffness(mut self, value: f32) -> Result<Self, ClothConfigError> {
        self.set_stretch_stiffness(value)?;
        Ok(self)
    }

    /// Bend constraint stiffness, 0..1.
    pub fn bend_stiffness(&self) -> f32 {
        self.bend_stiffness
    }

    /// Set the bend constraint stiffness; rejects a value outside 0..1.
    pub fn set_bend_stiffness(&mut self, value: f32) -> Result<(), ClothConfigError> {
        let value = engine::check_set_bend_stiffness(self, value)?;
        engine::apply_set_bend_stiffness(self, value);
        Ok(())
    }

    /// This cloth with the given bend constraint stiffness.
    pub fn with_bend_stiffness(mut self, value: f32) -> Result<Self, ClothConfigError> {
        self.set_bend_stiffness(value)?;
        Ok(self)
    }

    /// Velocity damping factor, 0..1.
    pub fn damping(&self) -> f32 {
        self.damping
    }

    /// Set the velocity damping factor; rejects a value outside 0..1.
    pub fn set_damping(&mut self, value: f32) -> Result<(), ClothConfigError> {
        let value = engine::check_set_damping(self, value)?;
        engine::apply_set_damping(self, value);
        Ok(())
    }

    /// This cloth with the given velocity damping factor.
    pub fn with_damping(mut self, value: f32) -> Result<Self, ClothConfigError> {
        self.set_damping(value)?;
        Ok(self)
    }

    /// Constant acceleration applied to every particle.
    pub fn external_acceleration(&self) -> Vector3 {
        self.external_acceleration
    }

    /// Set the constant acceleration; rejects a non-finite component.
    pub fn set_external_acceleration(&mut self, value: Vector3) -> Result<(), ClothConfigError> {
        let value = engine::check_set_external_acceleration(self, value.to_glam())?;
        engine::apply_set_external_acceleration(self, value);
        Ok(())
    }

    /// This cloth with the given constant acceleration.
    pub fn with_external_acceleration(mut self, value: Vector3) -> Result<Self, ClothConfigError> {
        self.set_external_acceleration(value)?;
        Ok(self)
    }

    /// Whether [`Self::gravity`] is applied.
    pub fn use_gravity(&self) -> bool {
        self.use_gravity
    }

    /// Turn gravity on or off.
    pub fn set_use_gravity(&mut self, value: bool) {
        engine::apply_set_use_gravity(self, value);
    }

    /// This cloth with gravity on or off.
    #[must_use]
    pub fn with_use_gravity(mut self, value: bool) -> Self {
        self.set_use_gravity(value);
        self
    }

    /// Gravity applied to every particle while [`Self::use_gravity`] is on.
    pub fn gravity(&self) -> Vector3 {
        self.gravity
    }

    /// Set the gravity vector; rejects a non-finite component.
    pub fn set_gravity(&mut self, value: Vector3) -> Result<(), ClothConfigError> {
        let value = engine::check_set_gravity(self, value.to_glam())?;
        engine::apply_set_gravity(self, value);
        Ok(())
    }

    /// This cloth with the given gravity vector.
    pub fn with_gravity(mut self, value: Vector3) -> Result<Self, ClothConfigError> {
        self.set_gravity(value)?;
        Ok(self)
    }

    /// Surface friction coefficient, 0..1.
    pub fn friction(&self) -> f32 {
        self.friction
    }

    /// Set the surface friction coefficient; rejects a value outside 0..1.
    pub fn set_friction(&mut self, value: f32) -> Result<(), ClothConfigError> {
        let value = engine::check_set_friction(self, value)?;
        engine::apply_set_friction(self, value);
        Ok(())
    }

    /// This cloth with the given surface friction coefficient.
    pub fn with_friction(mut self, value: f32) -> Result<Self, ClothConfigError> {
        self.set_friction(value)?;
        Ok(self)
    }

    /// Self-collision distance; 0 turns self-collision off.
    pub fn self_collision_distance(&self) -> f32 {
        self.self_collision_distance
    }

    /// Set the self-collision distance; rejects a negative or non-finite value.
    pub fn set_self_collision_distance(&mut self, value: f32) -> Result<(), ClothConfigError> {
        let value = engine::check_set_self_collision_distance(self, value)?;
        engine::apply_set_self_collision_distance(self, value);
        Ok(())
    }

    /// This cloth with the given self-collision distance.
    pub fn with_self_collision_distance(mut self, value: f32) -> Result<Self, ClothConfigError> {
        self.set_self_collision_distance(value)?;
        Ok(self)
    }

    /// Skin thickness added to every body collider.
    pub fn world_collision_distance(&self) -> f32 {
        self.world_collision_distance
    }

    /// Set the collider skin thickness; rejects a negative or non-finite value.
    pub fn set_world_collision_distance(&mut self, value: f32) -> Result<(), ClothConfigError> {
        let value = engine::check_set_world_collision_distance(self, value)?;
        engine::apply_set_world_collision_distance(self, value);
        Ok(())
    }

    /// This cloth with the given collider skin thickness.
    pub fn with_world_collision_distance(mut self, value: f32) -> Result<Self, ClothConfigError> {
        self.set_world_collision_distance(value)?;
        Ok(self)
    }

    /// Constraint solver substeps per fixed tick.
    pub fn solver_frequency(&self) -> u32 {
        self.solver_frequency
    }

    /// Set the substeps per fixed tick; rejects zero.
    pub fn set_solver_frequency(&mut self, value: u32) -> Result<(), ClothConfigError> {
        let value = engine::check_set_solver_frequency(self, value)?;
        engine::apply_set_solver_frequency(self, value);
        Ok(())
    }

    /// This cloth with the given substeps per fixed tick.
    pub fn with_solver_frequency(mut self, value: u32) -> Result<Self, ClothConfigError> {
        self.set_solver_frequency(value)?;
        Ok(self)
    }
}

#[cfg(test)]
#[path = "tests/cloth_data/mod.rs"]
mod tests;
