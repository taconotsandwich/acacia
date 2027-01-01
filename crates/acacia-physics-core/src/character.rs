//! Kinematic character controller components, motion buffer, and swept-slide solver.

use core::ops::{Deref, DerefMut};

use acacia_core::{Entity, Vector2, Vector3};
use acacia_ecs::component::{Component, ComponentClone, EnableableComponent, MapEntities};
use acacia_ecs::{PhysicsLayerMask, Resource};
use bitflags::bitflags;
use hashbrown::HashMap;
use serde::{Deserialize, Serialize};

use crate::engine;
use crate::math::PhysicsVector;

/// Maximum distance a character is pushed out of an initial overlap in a single
/// frame so deep penetrations resolve smoothly over multiple steps.
pub const MAX_DEPENETRATION_PER_FRAME: f32 = 2.0;

/// Why a `CharacterController2D` or `CharacterController3D` setter or script
/// call was refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum CharacterControllerError {
    /// The named value has a component that is NaN or infinite.
    #[error("{0} must contain only finite values")]
    NotFinite(&'static str),
    /// The node is dead.
    #[error("the node is dead")]
    DeadNode,
    /// The app has no character motion buffer of the call's dimension, or does
    /// not expose it to scripts.
    #[error("the character motion buffer is not in this app")]
    MissingMotionBuffer,
    /// The node has no character controller.
    #[error("the node has no character controller")]
    MissingController,
    /// The named field of the shape is out of its range.
    #[error("the character shape is refused: {0}")]
    InvalidShape(&'static str),
    #[error("skin_width must be finite and positive, got {0}")]
    InvalidSkinWidth(f32),
    #[error("slope_limit must be finite and non-negative, got {0}")]
    InvalidSlopeLimit(f32),
    #[error("step_height must be finite and non-negative, got {0}")]
    InvalidStepHeight(f32),
    #[error("snap_to_ground must be finite and non-negative, got {0}")]
    InvalidSnapToGround(f32),
    #[error("max_iterations must be at least 1")]
    InvalidMaxIterations,
}

/// Shape swept by a [`CharacterController`] during motion resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(bound(serialize = "V: Serialize", deserialize = "V: Deserialize<'de>"))]
#[non_exhaustive]
pub enum CharacterShape<V> {
    /// A capsule along the up axis: a segment of `half_height` to each side
    /// of the middle, with caps of `radius`.
    Capsule { half_height: f32, radius: f32 },
    /// A box of `half_extents`.
    Box { half_extents: V },
}

bitflags! {
    /// Contact sides encountered during a character motion step.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CollisionFlags: u32 {
        const NONE = 0;
        const SIDES = 1;
        const ABOVE = 2;
        const BELOW = 4;
    }
}

/// Kinematic-body character controller parameterized over 2D (`Vector2`) or
/// 3D (`Vector3`). The shape, limits and layers are settings; the ground and
/// velocity are what the last move left and only the engine writes them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, bound(serialize = "V: Serialize", deserialize = "V: Deserialize<'de>"))]
pub struct CharacterController<V: PhysicsVector> {
    shape: CharacterShape<V>,
    pub(crate) skin_width: f32,
    pub(crate) slope_limit: f32,
    pub(crate) step_height: f32,
    snap_to_ground: f32,
    layers: PhysicsLayerMask,
    max_iterations: u32,
    #[serde(skip)]
    is_grounded: bool,
    #[serde(skip)]
    ground_normal: V,
    #[serde(skip)]
    velocity: V,
    #[serde(skip)]
    ground_entity: Option<Entity>,
}

impl<V: PhysicsVector> Default for CharacterController<V> {
    fn default() -> Self {
        Self {
            shape: CharacterShape::Capsule {
                half_height: 0.5,
                radius: 0.3,
            },
            skin_width: 0.02,
            slope_limit: core::f32::consts::FRAC_PI_4,
            step_height: 0.3,
            snap_to_ground: 0.1,
            layers: PhysicsLayerMask::ALL,
            max_iterations: 4,
            is_grounded: false,
            ground_normal: V::ZERO,
            velocity: V::ZERO,
            ground_entity: None,
        }
    }
}

impl<V: PhysicsVector> CharacterController<V> {
    /// The shape the character sweeps.
    pub fn shape(&self) -> &CharacterShape<V> {
        &self.shape
    }

    pub fn set_shape(&mut self, value: CharacterShape<V>) -> Result<(), CharacterControllerError> {
        engine::check_character_shape(&value)?;
        self.shape = value;
        Ok(())
    }

    pub fn with_shape(mut self, value: CharacterShape<V>) -> Result<Self, CharacterControllerError> {
        self.set_shape(value)?;
        Ok(self)
    }

    /// The gap the character keeps to the colliders around it.
    pub fn skin_width(&self) -> f32 {
        self.skin_width
    }

    pub fn set_skin_width(&mut self, value: f32) -> Result<(), CharacterControllerError> {
        self.skin_width = engine::check_skin_width(value)?;
        Ok(())
    }

    pub fn with_skin_width(mut self, value: f32) -> Result<Self, CharacterControllerError> {
        self.set_skin_width(value)?;
        Ok(self)
    }

    /// The steepest slope the character walks up, in radians.
    pub fn slope_limit(&self) -> f32 {
        self.slope_limit
    }

    pub fn set_slope_limit(&mut self, value: f32) -> Result<(), CharacterControllerError> {
        self.slope_limit = engine::check_slope_limit(value)?;
        Ok(())
    }

    pub fn with_slope_limit(mut self, value: f32) -> Result<Self, CharacterControllerError> {
        self.set_slope_limit(value)?;
        Ok(self)
    }

    /// The highest obstacle the character steps over.
    pub fn step_height(&self) -> f32 {
        self.step_height
    }

    pub fn set_step_height(&mut self, value: f32) -> Result<(), CharacterControllerError> {
        self.step_height = engine::check_step_height(value)?;
        Ok(())
    }

    pub fn with_step_height(mut self, value: f32) -> Result<Self, CharacterControllerError> {
        self.set_step_height(value)?;
        Ok(self)
    }

    /// How far below the character the ground still pulls it down.
    pub fn snap_to_ground(&self) -> f32 {
        self.snap_to_ground
    }

    pub fn set_snap_to_ground(&mut self, value: f32) -> Result<(), CharacterControllerError> {
        self.snap_to_ground = engine::check_snap_to_ground(value)?;
        Ok(())
    }

    pub fn with_snap_to_ground(mut self, value: f32) -> Result<Self, CharacterControllerError> {
        self.set_snap_to_ground(value)?;
        Ok(self)
    }

    /// The layers the character collides with.
    pub fn layers(&self) -> PhysicsLayerMask {
        self.layers
    }

    pub fn set_layers(&mut self, value: PhysicsLayerMask) {
        self.layers = value;
    }

    pub fn with_layers(mut self, value: PhysicsLayerMask) -> Self {
        self.layers = value;
        self
    }

    /// How many surfaces one move slides along at most.
    pub fn max_iterations(&self) -> u32 {
        self.max_iterations
    }

    pub fn set_max_iterations(&mut self, value: u32) -> Result<(), CharacterControllerError> {
        self.max_iterations = engine::check_max_iterations(value)?;
        Ok(())
    }

    pub fn with_max_iterations(mut self, value: u32) -> Result<Self, CharacterControllerError> {
        self.set_max_iterations(value)?;
        Ok(self)
    }

    /// Whether the last move left the character on the ground.
    pub fn is_grounded(&self) -> bool {
        self.is_grounded
    }

    /// The normal of the ground the character stands on; zero in the air.
    pub fn ground_normal(&self) -> V {
        self.ground_normal
    }

    /// The displacement of the last move.
    pub fn velocity(&self) -> V {
        self.velocity
    }

    /// The entity the character stands on.
    pub fn ground_entity(&self) -> Option<Entity> {
        self.ground_entity
    }
}

impl<V: PhysicsVector> Component for CharacterController<V> {
    const ENABLEABLE: bool = true;

    const CLONE: ComponentClone<Self> = ComponentClone::copy_mapping_entities();

    fn name() -> &'static str {
        V::CHARACTER_CONTROLLER_NAME
    }
}

impl<V: PhysicsVector> EnableableComponent for CharacterController<V> {}

/// A clone redirects the ground the controller stands on, when the clone
/// copies it too.
impl<V: PhysicsVector> MapEntities for CharacterController<V> {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.ground_entity.map_entities(map);
    }
}

/// Per-frame queued character displacements aggregated before motion
/// resolution. Each dimension wraps it in a resource type of its own.
pub struct CharacterMotionBuffer<V: PhysicsVector> {
    pub motions: Vec<(Entity, V)>,
    pub motion_map: HashMap<Entity, V>,
}

impl<V: PhysicsVector> Default for CharacterMotionBuffer<V> {
    fn default() -> Self {
        Self {
            motions: Vec::new(),
            motion_map: HashMap::new(),
        }
    }
}

impl<V: PhysicsVector> CharacterMotionBuffer<V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn move_by(&mut self, entity: Entity, motion: V) {
        self.motions.push((entity, motion));
    }

    pub fn drain(&mut self) -> Vec<(Entity, V)> {
        let mut drained = Vec::with_capacity(self.motions.len());
        drained.append(&mut self.motions);
        drained
    }

    pub fn len(&self) -> usize {
        self.motions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.motions.is_empty()
    }

    /// Fold all pending per-entity motions into `self.motion_map`, reusing
    /// its backing allocation across frames.
    pub fn aggregate_motions(&mut self) {
        self.motion_map.clear();
        for (entity, motion) in self.motions.drain(..) {
            let entry = self.motion_map.entry(entity).or_insert(V::ZERO);
            *entry += motion;
        }
    }
}

// A resource type per dimension rather than an alias of the shared buffer,
// so a script reaches each by its own name.
macro_rules! motion_buffer {
    ($name:ident, $vector:ty, $doc:literal) => {
        #[doc = $doc]
        #[derive(Default)]
        pub struct $name(CharacterMotionBuffer<$vector>);

        impl $name {
            pub fn new() -> Self {
                Self::default()
            }
        }

        impl Deref for $name {
            type Target = CharacterMotionBuffer<$vector>;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl DerefMut for $name {
            fn deref_mut(&mut self) -> &mut Self::Target {
                &mut self.0
            }
        }

        impl Resource for $name {}
    };
}

motion_buffer!(
    CharacterMotionBuffer2D,
    Vector2,
    "The 2D character motions queued for the next update."
);
motion_buffer!(
    CharacterMotionBuffer3D,
    Vector3,
    "The 3D character motions queued for the next update."
);

#[cfg(feature = "native-scripts")]
mod script_world;

/// Hit record returned by a backend character shapecast query.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterHit<V> {
    pub entity: Entity,
    pub normal: V,
    pub distance: f32,
}

/// Dimension-specific world queries required by [`resolve_character_motion`].
pub trait CharacterWorldQuery<V: PhysicsVector> {
    fn depenetration(
        &self,
        shape: &CharacterShape<V>,
        position: V,
        skin_width: f32,
        layers: PhysicsLayerMask,
        ignore: Option<Entity>,
    ) -> V;

    fn shape_cast(
        &self,
        shape: &CharacterShape<V>,
        origin: V,
        direction: V,
        max_distance: f32,
        layers: PhysicsLayerMask,
        ignore: Option<Entity>,
    ) -> Option<CharacterHit<V>>;
}

/// Resolve a character's desired displacement with initial depenetration,
/// iterative surface sliding, stair stepping, and downward ground snapping.
pub fn resolve_character_motion<V: PhysicsVector, W: CharacterWorldQuery<V> + ?Sized>(
    controller: &CharacterController<V>,
    start_position: V,
    motion: V,
    world: &W,
    ignore: Option<Entity>,
) -> (V, CollisionFlags, Option<Entity>, V) {
    let mut remaining = motion;
    let mut position = start_position;
    let mut flags = CollisionFlags::NONE;
    let mut ground_entity: Option<Entity> = None;
    let mut ground_normal = V::ZERO;

    let push = world.depenetration(
        &controller.shape,
        position,
        controller.skin_width,
        controller.layers,
        ignore,
    );
    if push != V::ZERO {
        let push_dist = push.length();
        let capped = push_dist.min(MAX_DEPENETRATION_PER_FRAME);
        position += push * (capped / push_dist);
    }

    for _ in 0..controller.max_iterations {
        if remaining.length_squared() < 1e-8 {
            break;
        }

        let direction = remaining.normalize_or_zero();
        let dist = remaining.length();

        if let Some(hit) = world.shape_cast(
            &controller.shape,
            position,
            direction,
            dist + controller.skin_width,
            controller.layers,
            ignore,
        ) {
            let safe_dist = (hit.distance - controller.skin_width).max(0.0);
            position += direction * safe_dist;

            let up_dot = hit.normal.dot(V::UP);
            if up_dot > 0.7 {
                flags |= CollisionFlags::BELOW;
            } else if up_dot < -0.7 {
                flags |= CollisionFlags::ABOVE;
            } else {
                flags |= CollisionFlags::SIDES;
            }

            let slope_angle = up_dot.acos();
            if slope_angle > controller.slope_limit && up_dot > 0.0 {
                let slide = remaining - hit.normal * remaining.dot(hit.normal);
                remaining = slide;
            } else {
                let moved = direction * safe_dist;
                remaining -= moved;
                let slide = remaining - hit.normal * remaining.dot(hit.normal);
                remaining = slide;
            }

            if flags.contains(CollisionFlags::SIDES) && controller.step_height > 0.0 {
                let step_up = V::UP * controller.step_height;
                let step_hit = world.shape_cast(
                    &controller.shape,
                    position + step_up,
                    direction,
                    dist,
                    controller.layers,
                    ignore,
                );
                if step_hit.is_none() || step_hit.as_ref().is_some_and(|h| h.distance > safe_dist + 0.01) {
                    let step_forward = position + step_up + direction * dist.min(0.5);
                    let ground_check = world.shape_cast(
                        &controller.shape,
                        step_forward,
                        -V::UP,
                        controller.step_height + 0.1,
                        controller.layers,
                        ignore,
                    );
                    if let Some(ground) = ground_check {
                        position = step_forward - V::UP * ground.distance;
                        remaining = V::ZERO;
                        flags |= CollisionFlags::BELOW;
                    }
                }
            }

            if flags.contains(CollisionFlags::BELOW) {
                ground_entity = Some(hit.entity);
                ground_normal = hit.normal;
            }
        } else {
            position += remaining;
            remaining = V::ZERO;
        }
    }

    // Only snap down when the requested motion is not rising; otherwise slow
    // upward jumps or launches would be pulled back to the ground plane.
    if controller.snap_to_ground > 0.0
        && motion.y() <= 0.0
        && !flags.contains(CollisionFlags::BELOW)
        && let Some(ground_hit) = world.shape_cast(
            &controller.shape,
            position,
            -V::UP,
            controller.snap_to_ground,
            controller.layers,
            ignore,
        )
    {
        let snap_dist = ground_hit.distance - controller.skin_width;
        if snap_dist > 0.0 {
            position -= V::UP * snap_dist;
        }
        flags |= CollisionFlags::BELOW;
        ground_entity = Some(ground_hit.entity);
        ground_normal = ground_hit.normal;
    }

    (position, flags, ground_entity, ground_normal)
}

/// Apply the output of [`resolve_character_motion`] to runtime state fields.
pub fn update_character_controller_state<V: PhysicsVector>(
    controller: &mut CharacterController<V>,
    prev_position: V,
    new_position: V,
    flags: CollisionFlags,
    ground_entity: Option<Entity>,
    ground_normal: V,
) {
    controller.is_grounded = flags.contains(CollisionFlags::BELOW);
    if controller.is_grounded {
        controller.ground_normal = if ground_normal == V::ZERO { V::UP } else { ground_normal };
        controller.ground_entity = ground_entity;
    } else {
        controller.ground_normal = V::ZERO;
        controller.ground_entity = None;
    }
    controller.velocity = new_position - prev_position;
}

/// Clear transient contact and velocity state when a controller becomes inactive.
pub fn clear_deactivated_controller_state<V: PhysicsVector>(controller: &mut CharacterController<V>) {
    controller.is_grounded = false;
    controller.ground_normal = V::ZERO;
    controller.velocity = V::ZERO;
    controller.ground_entity = None;
}
