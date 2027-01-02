//! Authored [`RagdollMapping2D`] component, blend state ([`RagdollControl2D`]),
//! validation, and pure 2D bone/body pose mapping helpers.

use acacia_core::engine::EntityBits;
use std::collections::HashSet;
use std::fmt;

use acacia_animation_core::{RagdollPhase, RagdollState};
use acacia_api_desc as desc;
use acacia_binary::Value;
#[cfg(feature = "physics-2d")]
use acacia_core::Vector2;
#[cfg(feature = "physics-2d")]
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, NodePose2D};
use acacia_ecs::Component;
use acacia_node::node_component::field_error;
use acacia_node::{DescriptorField, NodeError};
use glam::Affine2;
#[cfg(feature = "physics-2d")]
use glam::{Mat2, Vec2};

use crate::skeleton::Skeleton2D;
#[cfg(feature = "physics-2d")]
use crate::skeleton::{BonePose2D, SkeletonPose2D, compute_bone_world_affine};

#[cfg(feature = "physics-2d")]
const DET_EPSILON: f32 = 1e-6;
#[cfg(feature = "physics-2d")]
const AXIS_EPSILON_SQ: f32 = 1e-8;

/// Authored driving mode of a [`RagdollMapping2D`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RagdollMode2D {
    /// Kinematic physics bodies follow animated bone world poses.
    #[default]
    Animated = 0,
    /// Dynamic physics bodies simulate freely and drive mapped bones.
    Ragdoll = 1,
}

impl RagdollMode2D {
    pub(crate) const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Animated),
            1 => Some(Self::Ragdoll),
            _ => None,
        }
    }
}

impl DescriptorField for RagdollMode2D {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec!["Animated".to_string(), "Ragdoll".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::Animated
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Animated => "Animated",
                Self::Ragdoll => "Ragdoll",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "Animated" => Ok(Self::Animated),
            "Ragdoll" => Ok(Self::Ragdoll),
            other => Err(field_error(
                component,
                field,
                format!("must be Animated or Ragdoll, got '{other}'"),
            )),
        }
    }
}

/// One authored row of a [`RagdollMapping2D`]: a named 2D skeleton bone paired
/// with its linked 2D physics body entity and physics blend weight.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RagdollBoneEntry2D {
    pub bone_name: String,
    pub body_entity: Option<Entity>,
    /// `0.0` leaves this bone animated; `1.0` takes the simulated body pose.
    pub physics_weight: f32,
}

impl RagdollBoneEntry2D {
    /// Replaces [`Self::bone_name`].
    pub fn with_bone_name(mut self, bone_name: impl Into<String>) -> Self {
        self.bone_name = bone_name.into();
        self
    }

    /// Replaces [`Self::body_entity`].
    pub fn with_body_entity(mut self, body_entity: Entity) -> Self {
        self.body_entity = Some(body_entity);
        self
    }
}

impl Default for RagdollBoneEntry2D {
    fn default() -> Self {
        Self {
            bone_name: String::new(),
            body_entity: None,
            physics_weight: 1.0,
        }
    }
}

impl RagdollBoneEntry2D {
    pub fn new(bone_name: impl Into<String>, body_entity: Option<Entity>) -> Self {
        Self {
            bone_name: bone_name.into(),
            body_entity,
            physics_weight: 1.0,
        }
    }

    pub fn with_physics_weight(mut self, physics_weight: f32) -> Self {
        self.physics_weight = physics_weight;
        self
    }
}

impl acacia_ecs::component::MapEntities for RagdollBoneEntry2D {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        if let Some(body) = &mut self.body_entity {
            *body = map(*body);
        }
    }
}

/// Runtime fixed-step transition state between animated and simulated 2D ragdoll poses.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RagdollControl2D {
    weight: f32,
    start_weight: f32,
    target_weight: f32,
    elapsed: f32,
    duration: f32,
    simulating: bool,
    recovery_pending: bool,
}

impl RagdollControl2D {
    pub fn weight(&self) -> f32 {
        self.weight
    }

    pub fn target_weight(&self) -> f32 {
        self.target_weight
    }

    pub fn simulating(&self) -> bool {
        self.simulating
    }

    pub fn phase(&self) -> RagdollPhase {
        if self.target_weight > 0.0 {
            if self.weight == 1.0 {
                RagdollPhase::Simulated
            } else {
                RagdollPhase::Entering
            }
        } else if self.simulating {
            RagdollPhase::Recovering
        } else {
            RagdollPhase::Animated
        }
    }

    pub fn state(&self) -> RagdollState {
        RagdollState::new(self.phase(), self.weight, self.simulating)
    }

    pub fn begin_transition(&mut self, simulate: bool, seconds: f32) {
        if !seconds.is_finite() || seconds < 0.0 {
            return;
        }
        let target = if simulate { 1.0 } else { 0.0 };
        if self.target_weight == target {
            return;
        }
        self.start_weight = self.weight;
        self.target_weight = target;
        self.elapsed = 0.0;
        self.duration = seconds;
        self.recovery_pending = !simulate && self.simulating;
    }

    pub fn advance(&mut self, dt: f32) {
        if !dt.is_finite() || dt < 0.0 {
            return;
        }
        self.elapsed = (self.elapsed + dt).min(self.duration);
        let alpha = if self.duration == 0.0 {
            1.0
        } else {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        };
        self.weight = self.start_weight + (self.target_weight - self.start_weight) * alpha;
        self.simulating = self.target_weight > 0.0 || self.weight > 0.0;
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn take_recovery(&mut self) -> bool {
        std::mem::take(&mut self.recovery_pending)
    }
}

/// Specific validation or coupling failure for a [`RagdollMapping2D`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RagdollError2D {
    EmptyMapping,
    UnknownBone(String),
    DuplicateBone(String),
    MissingBody(String),
    DuplicateBody(Entity),
    InvalidPhysicsWeight(String),
    InvalidRecoveryRoot(String),
    UnavailableBody(Entity),
    InvalidTransform(&'static str),
    MissingSkeleton,
    FixedUpdateRequired,
}

impl fmt::Display for RagdollError2D {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyMapping => write!(f, "ragdoll mapping has no bone entries"),
            Self::UnknownBone(name) => write!(f, "ragdoll bone '{name}' does not exist in skeleton"),
            Self::DuplicateBone(name) => write!(f, "ragdoll bone '{name}' is mapped more than once"),
            Self::MissingBody(name) => write!(f, "ragdoll bone '{name}' names no rigid body"),
            Self::DuplicateBody(entity) => write!(f, "ragdoll body {entity:?} is mapped more than once"),
            Self::InvalidPhysicsWeight(name) => {
                write!(f, "ragdoll bone '{name}' needs a finite physics weight in [0, 1]")
            }
            Self::InvalidRecoveryRoot(name) => {
                write!(
                    f,
                    "ragdoll recovery root '{name}' must name a mapped bone with nonzero weight"
                )
            }
            Self::UnavailableBody(entity) => {
                write!(
                    f,
                    "ragdoll body {entity:?} is unavailable, static, or owned by another controller"
                )
            }
            Self::InvalidTransform(ctx) => write!(f, "ragdoll transform '{ctx}' is non-finite or singular"),
            Self::MissingSkeleton => write!(f, "ragdoll controller has no loaded Skeleton2D"),
            Self::FixedUpdateRequired => write!(f, "ragdoll coupling requires AnimationUpdateMode::Fixed"),
        }
    }
}

impl std::error::Error for RagdollError2D {}

#[cfg(feature = "physics-2d")]
#[derive(Debug, Clone, Copy)]
pub(crate) struct RagdollBodyTarget2D {
    pub bone_index: u16,
    pub body_entity: Entity,
    pub effective_weight: f32,
    pub body_from_bone: NodePose2D,
    pub target_pos: Vec2,
    pub target_angle: f32,
}

/// Authored links from named 2D skeleton bones to independently authored 2D
/// rigid bodies, supporting kinematic animated tracking, dynamic ragdoll
/// simulation, and smooth blend-back recovery.
#[derive(Debug, Clone, PartialEq, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.RagdollMapping2D",
    icon = acacia_node::EditorIcons::LINK,
    category = Physics,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct RagdollMapping2D {
    #[node_component(rename = "Mode", default = RagdollMode2D::Animated)]
    mode: RagdollMode2D,
    #[node_component(
        rename = "BlendDuration",
        display = "Blend Duration",
        group = crate::node_descriptors::BlendDurationKey
    )]
    blend_duration: f32,
    #[node_component(rename = "RecoveryRootBone", display = "Recovery Root Bone")]
    recovery_root_bone: String,
    #[node_component(rename = "Bones", group = crate::node_descriptors::RagdollBonesTable2D)]
    #[entities]
    bones: Vec<RagdollBoneEntry2D>,
    #[node_component(skip, default = RagdollControl2D::default())]
    control: RagdollControl2D,
    #[node_component(skip, default = Vec::new())]
    controller_from_body: Vec<Option<Affine2>>,
    #[node_component(skip, default = Vec::new())]
    body_from_bone: Vec<NodePose2D>,
}

impl Default for RagdollMapping2D {
    fn default() -> Self {
        Self {
            mode: RagdollMode2D::Animated,
            blend_duration: 0.25,
            recovery_root_bone: String::new(),
            bones: Vec::new(),
            control: RagdollControl2D::default(),
            controller_from_body: Vec::new(),
            body_from_bone: Vec::new(),
        }
    }
}

impl RagdollMapping2D {
    pub fn mode(&self) -> RagdollMode2D {
        self.mode
    }

    /// Switches authored mode; the next valid fixed-step preparation starts an
    /// immediate handoff for `Ragdoll` or blends back over [`Self::blend_duration`]
    /// for `Animated`.
    pub fn set_mode(&mut self, mode: RagdollMode2D) {
        self.mode = mode;
    }

    pub fn with_mode(mut self, mode: RagdollMode2D) -> Self {
        self.set_mode(mode);
        self
    }

    /// Begins blending into ragdoll simulation over `duration` seconds.
    pub(crate) fn enter_ragdoll(&mut self, duration: f32) -> bool {
        if !duration.is_finite() || duration < 0.0 {
            return false;
        }
        self.mode = RagdollMode2D::Ragdoll;
        self.control.begin_transition(true, duration);
        true
    }

    /// Begins blending back to animated poses over `duration` seconds.
    pub(crate) fn recover_to_animated(&mut self, duration: f32) -> bool {
        if !duration.is_finite() || duration < 0.0 {
            return false;
        }
        self.mode = RagdollMode2D::Animated;
        self.control.begin_transition(false, duration);
        true
    }

    pub fn blend_duration(&self) -> f32 {
        self.blend_duration
    }

    pub fn set_blend_duration(&mut self, seconds: f32) {
        if seconds.is_finite() && seconds >= 0.0 {
            self.blend_duration = seconds;
        }
    }

    pub fn with_blend_duration(mut self, seconds: f32) -> Self {
        self.set_blend_duration(seconds);
        self
    }

    pub fn recovery_root_bone(&self) -> &str {
        &self.recovery_root_bone
    }

    pub fn set_recovery_root_bone(&mut self, bone_name: impl Into<String>) {
        self.recovery_root_bone = bone_name.into();
    }

    pub fn with_recovery_root_bone(mut self, bone_name: impl Into<String>) -> Self {
        self.recovery_root_bone = bone_name.into();
        self
    }

    pub fn bones(&self) -> &[RagdollBoneEntry2D] {
        &self.bones
    }

    pub fn set_bones(&mut self, bones: Vec<RagdollBoneEntry2D>) {
        self.bones = bones;
        self.forget_body_frames();
    }

    pub fn with_bones(mut self, bones: Vec<RagdollBoneEntry2D>) -> Self {
        self.set_bones(bones);
        self
    }

    pub fn phase(&self) -> RagdollPhase {
        self.control.phase()
    }

    pub fn blend_weight(&self) -> f32 {
        self.control.weight()
    }

    pub(crate) fn state(&self) -> RagdollState {
        self.control.state()
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn control(&self) -> RagdollControl2D {
        self.control
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn set_control(&mut self, control: RagdollControl2D) {
        self.control = control;
    }

    /// Resolves bone row `row`'s linked rigid body entity during node load.
    pub(crate) fn set_bone_body(&mut self, row: usize, body: Entity) {
        if let Some(entry) = self.bones.get_mut(row) {
            entry.body_entity = Some(body);
            self.forget_body_frames();
        }
    }

    pub(crate) fn forget_body_frames(&mut self) {
        self.controller_from_body.clear();
        self.body_from_bone.clear();
    }

    /// Validates all bone names, body references, uniqueness, weights, and optional recovery root.
    pub(crate) fn validate(&self, skeleton: &Skeleton2D) -> Result<(), RagdollError2D> {
        if self.bones.is_empty() {
            return Err(RagdollError2D::EmptyMapping);
        }
        let mut seen_bones = HashSet::with_capacity(self.bones.len());
        let mut seen_bodies = HashSet::with_capacity(self.bones.len());
        let mut root_found = self.recovery_root_bone.is_empty();

        for entry in &self.bones {
            let Some(bone_idx) = skeleton.bone_index(&entry.bone_name) else {
                return Err(RagdollError2D::UnknownBone(entry.bone_name.clone()));
            };
            if !seen_bones.insert(bone_idx) {
                return Err(RagdollError2D::DuplicateBone(entry.bone_name.clone()));
            }
            let Some(body) = entry.body_entity.filter(|&e| e != Entity::PLACEHOLDER) else {
                return Err(RagdollError2D::MissingBody(entry.bone_name.clone()));
            };
            if !seen_bodies.insert(body) {
                return Err(RagdollError2D::DuplicateBody(body));
            }
            if !entry.physics_weight.is_finite() || !(0.0..=1.0).contains(&entry.physics_weight) {
                return Err(RagdollError2D::InvalidPhysicsWeight(entry.bone_name.clone()));
            }
            if !self.recovery_root_bone.is_empty()
                && entry.bone_name == self.recovery_root_bone
                && entry.physics_weight > 0.0
            {
                root_found = true;
            }
        }
        if !root_found {
            return Err(RagdollError2D::InvalidRecoveryRoot(self.recovery_root_bone.clone()));
        }
        Ok(())
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn has_body_placements(&self) -> bool {
        self.controller_from_body.len() == self.bones.len() && self.controller_from_body.iter().all(Option::is_some)
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn place_bodies(
        &mut self,
        controller_world: Option<Affine2>,
        body_world: impl Fn(Entity) -> Option<Affine2>,
    ) -> Result<(), RagdollError2D> {
        self.controller_from_body.resize(self.bones.len(), None);
        let controller = controller_world.ok_or(RagdollError2D::InvalidTransform("missing controller transform"))?;
        if !is_invertible_affine(controller) {
            return Err(RagdollError2D::InvalidTransform("controller"));
        }
        let controller_inv = controller.inverse();
        let mut first_error = None;
        for (entry, placement) in self.bones.iter().zip(&mut self.controller_from_body) {
            if placement.is_some() {
                continue;
            }
            let Some(body) = entry.body_entity.filter(|&e| e != Entity::PLACEHOLDER) else {
                first_error.get_or_insert_with(|| RagdollError2D::MissingBody(entry.bone_name.clone()));
                continue;
            };
            match body_world(body) {
                Some(body_affine) if body_affine.is_finite() => {
                    *placement = Some(controller_inv * body_affine);
                }
                _ => {
                    first_error.get_or_insert(RagdollError2D::UnavailableBody(body));
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn has_body_offsets(&self) -> bool {
        self.body_from_bone.len() == self.bones.len()
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn rest_body_offsets(&self, skeleton: &Skeleton2D) -> Result<Vec<NodePose2D>, RagdollError2D> {
        self.validate(skeleton)?;
        let rest_pose = SkeletonPose2D::new(skeleton);
        let mut offsets = Vec::with_capacity(self.bones.len());
        for (row, entry) in self.bones.iter().enumerate() {
            let bone_idx = skeleton
                .bone_index(&entry.bone_name)
                .ok_or_else(|| RagdollError2D::UnknownBone(entry.bone_name.clone()))?;
            let bone_rest = rest_pose
                .bone_world_affine(bone_idx)
                .filter(|&a| is_invertible_affine(a))
                .ok_or(RagdollError2D::InvalidTransform("rest bone"))?;
            let body = entry
                .body_entity
                .ok_or_else(|| RagdollError2D::MissingBody(entry.bone_name.clone()))?;
            let placement = self
                .controller_from_body
                .get(row)
                .copied()
                .flatten()
                .ok_or(RagdollError2D::UnavailableBody(body))?;
            let local_affine = bone_rest.inverse() * placement;
            if !local_affine.is_finite() {
                return Err(RagdollError2D::InvalidTransform("body offset"));
            }
            let angle = affine_rotation_2d(local_affine)?;
            offsets.push(NodePose2D::new(
                local_affine.translation.to_script(),
                angle,
                Vector2::ONE,
            ));
        }
        Ok(offsets)
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn set_body_offsets(&mut self, offsets: Vec<NodePose2D>) {
        self.body_from_bone = offsets;
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn body_targets_into(
        &self,
        skeleton: &Skeleton2D,
        pose: &SkeletonPose2D,
        controller_world: Affine2,
        weight_scale: f32,
        out: &mut Vec<RagdollBodyTarget2D>,
    ) -> Result<(), RagdollError2D> {
        out.clear();
        self.validate(skeleton)?;
        if !is_invertible_affine(controller_world) {
            return Err(RagdollError2D::InvalidTransform("controller"));
        }
        if !self.has_body_offsets() {
            return Err(RagdollError2D::InvalidTransform("missing body offsets"));
        }
        for (row, entry) in self.bones.iter().enumerate() {
            let bone_idx = skeleton
                .bone_index(&entry.bone_name)
                .ok_or_else(|| RagdollError2D::UnknownBone(entry.bone_name.clone()))?;
            let body_entity = entry
                .body_entity
                .ok_or_else(|| RagdollError2D::MissingBody(entry.bone_name.clone()))?;
            let bone_skel = pose
                .bone_world_affine(bone_idx)
                .ok_or(RagdollError2D::InvalidTransform("bone world"))?;
            let body_from_bone = self.body_from_bone[row];
            let world_affine = controller_world * bone_skel * body_from_bone.to_matrix().to_glam();
            if !world_affine.is_finite() {
                return Err(RagdollError2D::InvalidTransform("body target"));
            }
            let target_angle = affine_rotation_2d(world_affine)?;
            out.push(RagdollBodyTarget2D {
                bone_index: bone_idx,
                body_entity,
                effective_weight: (entry.physics_weight * weight_scale).clamp(0.0, 1.0),
                body_from_bone,
                target_pos: world_affine.translation,
                target_angle,
            });
        }
        Ok(())
    }

    /// Resolves the recovery root bone index: `recovery_root_bone` if authored,
    /// otherwise the first mapped bone with positive physics weight.
    #[cfg(feature = "physics-2d")]
    pub(crate) fn resolved_recovery_root_index(&self, skeleton: &Skeleton2D) -> Option<u16> {
        if !self.recovery_root_bone.is_empty() {
            return skeleton.bone_index(&self.recovery_root_bone);
        }
        self.bones
            .iter()
            .find(|entry| entry.physics_weight > 0.0)
            .and_then(|entry| skeleton.bone_index(&entry.bone_name))
    }
}

/// Reconstructs parent-before-child local [`BonePose2D`]s and skeleton-space
/// world affines by blending animated bones toward simulated 2D rigid-body poses.
///
/// Unmapped descendants retain their animated local pose and naturally follow
/// their blended parents.
#[cfg(feature = "physics-2d")]
pub(crate) fn blend_physics_pose_2d_into(
    skeleton: &Skeleton2D,
    animated_locals: &[BonePose2D],
    pose: &SkeletonPose2D,
    controller_world: Affine2,
    targets: &[RagdollBodyTarget2D],
    mut body_pose: impl FnMut(Entity) -> Option<(Vec2, f32)>,
    (blended_locals, blended_world_affines): (&mut Vec<BonePose2D>, &mut Vec<Affine2>),
) -> Result<(), RagdollError2D> {
    let bone_count = skeleton.bones().len();
    if animated_locals.len() != bone_count || !is_invertible_affine(controller_world) {
        return Err(RagdollError2D::InvalidTransform("blend controller"));
    }

    let controller_inv = controller_world.inverse();
    let mut simulated = vec![None; bone_count];
    for target in targets {
        if target.effective_weight <= 0.0 {
            continue;
        }
        let Some((pos, angle)) = body_pose(target.body_entity) else {
            continue;
        };
        if !pos.is_finite() || !angle.is_finite() {
            return Err(RagdollError2D::InvalidTransform("simulated body pose"));
        }
        let body_world = Affine2::from_angle_translation(angle, pos);
        let bone_world = body_world * target.body_from_bone.to_matrix().to_glam().inverse();
        let bone_skel = controller_inv * bone_world;
        if !bone_skel.is_finite() {
            return Err(RagdollError2D::InvalidTransform("simulated bone pose"));
        }
        simulated[usize::from(target.bone_index)] = Some((bone_skel, target.effective_weight));
    }

    let flip_x = pose.flip_x();
    let flip_y = pose.flip_y();
    let flip_mat = Mat2::from_diagonal(Vec2::new(
        if flip_x { -1.0 } else { 1.0 },
        if flip_y { -1.0 } else { 1.0 },
    ));

    blended_locals.clear();
    blended_locals.reserve(bone_count);
    blended_world_affines.clear();
    blended_world_affines.reserve(bone_count);

    for (idx, bone) in skeleton.bones().iter().enumerate() {
        let parent_affine = bone.parent.map(|p| blended_world_affines[usize::from(p)]);
        let anim_local = animated_locals[idx];
        let local = if let Some((sim_skel, weight)) = simulated[idx] {
            let local_affine = match parent_affine {
                Some(pa) => {
                    if !is_invertible_affine(pa) {
                        return Err(RagdollError2D::InvalidTransform("parent bone"));
                    }
                    pa.inverse() * sim_skel
                }
                None => Affine2::from_mat2_translation(flip_mat * sim_skel.matrix2, flip_mat * sim_skel.translation),
            };
            let sim_pos = local_affine.translation;
            let sim_rot = affine_rotation_2d(local_affine)?;
            let delta_rot = Vec2::from_angle(sim_rot - anim_local.trs.rotation).to_angle();
            BonePose2D::new(
                NodePose2D::new(
                    anim_local.trs.position.lerp(sim_pos.to_script(), weight),
                    anim_local.trs.rotation + delta_rot * weight,
                    anim_local.trs.scale,
                ),
                anim_local.shear,
            )
        } else {
            anim_local
        };
        let inherit = pose.bone_inherit_mode(idx as u16).unwrap_or(bone.inherit);
        let world_affine = compute_bone_world_affine(local, inherit, parent_affine, flip_x, flip_y);
        blended_locals.push(local);
        blended_world_affines.push(world_affine);
    }

    Ok(())
}

#[cfg(feature = "physics-2d")]
pub(crate) fn is_invertible_affine(affine: Affine2) -> bool {
    affine.is_finite() && affine.matrix2.determinant().abs() > DET_EPSILON
}

#[cfg(feature = "physics-2d")]
fn affine_rotation_2d(affine: Affine2) -> Result<f32, RagdollError2D> {
    let x_axis = affine.matrix2.x_axis;
    if x_axis.length_squared() > AXIS_EPSILON_SQ {
        return Ok(x_axis.to_angle());
    }
    let y_axis = affine.matrix2.y_axis;
    if y_axis.length_squared() > AXIS_EPSILON_SQ {
        return Ok(Vec2::new(y_axis.y, -y_axis.x).to_angle());
    }
    Err(RagdollError2D::InvalidTransform("degenerate axis"))
}
