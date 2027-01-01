//! Rest-pose and runtime bone/slot/vertex evaluation for [`super::Skeleton2D`].

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Color, NodePose2D, Vector2};
#[cfg(feature = "render")]
use acacia_ecs::{Transform2D, WorldTransform2D, decompose_affine_2d};
use glam::{Affine2, Mat2, Vec2};

use super::asset::{Skeleton2D, UpdateOp2D};
use super::attachment::{PointAttachment2D, ResolvedAttachment2D, VertexVertices2D};
use super::skin::{RuntimeSkinData2D, Skin2D};
use super::types::{BoneInheritMode, BonePose2D};

const AXIS_EPSILON_SQ: f32 = 1e-8;

/// Evaluates one bone's skeleton-space [`Affine2`] from its local [`BonePose2D`],
/// [`BoneInheritMode`], optional parent skeleton-space [`Affine2`], and skeleton
/// root axis flips.
pub fn compute_bone_world_affine(
    local: BonePose2D,
    inherit: BoneInheritMode,
    parent: Option<Affine2>,
    flip_x: bool,
    flip_y: bool,
) -> Affine2 {
    let flip = Vec2::new(if flip_x { -1.0 } else { 1.0 }, if flip_y { -1.0 } else { 1.0 });
    let flip_mat = Mat2::from_diagonal(flip);
    let local_affine = local.to_affine();

    let Some(parent_affine) = parent else {
        return Affine2::from_mat2_translation(flip_mat * local_affine.matrix2, flip * local_affine.translation);
    };

    let world_translation = parent_affine.transform_point2(local.trs.position.to_glam());
    match inherit {
        BoneInheritMode::Normal => {
            Affine2::from_mat2_translation(parent_affine.matrix2 * local_affine.matrix2, world_translation)
        }
        BoneInheritMode::OnlyTranslation => {
            Affine2::from_mat2_translation(flip_mat * local_affine.matrix2, world_translation)
        }
        BoneInheritMode::NoRotationOrReflection => {
            let unflipped = flip_mat * parent_affine.matrix2;
            let ux = unflipped.x_axis;
            let len_sq = ux.length_squared();
            let scale_world = if len_sq > AXIS_EPSILON_SQ {
                let sigma_x = len_sq.sqrt();
                let sigma_y = unflipped.determinant().abs() / sigma_x;
                let c = ux.x / sigma_x;
                let s = ux.y / sigma_x;
                let rot = Mat2::from_cols(Vec2::new(c, s), Vec2::new(-s, c));
                rot * Mat2::from_diagonal(Vec2::new(sigma_x, sigma_y)) * rot.transpose()
            } else {
                let vy = unflipped.y_axis;
                let vy_len_sq = vy.length_squared();
                if vy_len_sq > AXIS_EPSILON_SQ {
                    let sigma_y = vy_len_sq.sqrt();
                    let c = vy.y / sigma_y;
                    let s = -vy.x / sigma_y;
                    let rot = Mat2::from_cols(Vec2::new(c, s), Vec2::new(-s, c));
                    rot * Mat2::from_diagonal(Vec2::new(0.0, sigma_y)) * rot.transpose()
                } else {
                    Mat2::ZERO
                }
            };
            Affine2::from_mat2_translation(flip_mat * scale_world * local_affine.matrix2, world_translation)
        }
        BoneInheritMode::NoScale | BoneInheritMode::NoScaleOrReflection => {
            let unflipped = flip_mat * parent_affine.matrix2;
            let ux = unflipped.x_axis;
            let len_sq = ux.length_squared();
            let (c, s) = if len_sq > AXIS_EPSILON_SQ {
                let inv = len_sq.sqrt().recip();
                (ux.x * inv, ux.y * inv)
            } else {
                let vy = unflipped.y_axis;
                let vy_len_sq = vy.length_squared();
                if vy_len_sq > AXIS_EPSILON_SQ {
                    let inv = vy_len_sq.sqrt().recip();
                    (vy.y * inv, -vy.x * inv)
                } else {
                    (1.0, 0.0)
                }
            };
            let rot = Mat2::from_cols(Vec2::new(c, s), Vec2::new(-s, c));
            let y_reflect = if inherit == BoneInheritMode::NoScale && unflipped.determinant() < 0.0 {
                -1.0
            } else {
                1.0
            };
            let unit_parent = rot * Mat2::from_diagonal(Vec2::new(1.0, y_reflect));
            Affine2::from_mat2_translation(flip_mat * unit_parent * local_affine.matrix2, world_translation)
        }
    }
}

/// Multiplies a slot's runtime [`Color`] by an attachment's authored [`Color`].
pub fn effective_slot_color(slot_color: Color, attachment_color: Color) -> Color {
    acacia_core::engine::color(
        slot_color.r() * attachment_color.r(),
        slot_color.g() * attachment_color.g(),
        slot_color.b() * attachment_color.b(),
        slot_color.a() * attachment_color.a(),
    )
}

/// Mutable runtime state of one draw slot on a [`SkeletonPose2D`].
#[derive(Debug, Clone, PartialEq)]
pub struct SlotState2D {
    pub color: Color,
    pub dark_color: Option<Color>,
    pub attachment: Option<String>,
    pub sequence_index: Option<u32>,
}

fn copy_opt_string(dst: &mut Option<String>, src: &Option<String>) {
    match (dst, src) {
        (Some(d), Some(s)) => d.clone_from(s),
        (d, s) => *d = s.clone(),
    }
}

/// Per-instance bone, slot, skin-activity, and skeleton-space transform state
/// evaluated against an immutable [`Skeleton2D`].
#[derive(Debug, Clone)]
pub struct SkeletonPose2D {
    local_poses: Vec<BonePose2D>,
    inherit_modes: Vec<BoneInheritMode>,
    bone_active: Vec<bool>,
    ik_active: Vec<bool>,
    transform_active: Vec<bool>,
    path_active: Vec<bool>,
    physics_active: Vec<bool>,
    world_affines: Vec<Affine2>,
    bone_eval_seq: Vec<u32>,
    eval_seq: u32,
    eval_pass_base: u32,
    slots: Vec<SlotState2D>,
    draw_order: Vec<u16>,
    flip_x: bool,
    flip_y: bool,
    #[cfg(test)]
    eval_counts: Vec<u32>,
}

impl SkeletonPose2D {
    /// Allocation-free empty pose placeholder before a [`Skeleton2D`] asset resolves.
    pub fn empty() -> Self {
        Self {
            local_poses: Vec::new(),
            inherit_modes: Vec::new(),
            bone_active: Vec::new(),
            ik_active: Vec::new(),
            transform_active: Vec::new(),
            path_active: Vec::new(),
            physics_active: Vec::new(),
            world_affines: Vec::new(),
            bone_eval_seq: Vec::new(),
            eval_seq: 0,
            eval_pass_base: 0,
            slots: Vec::new(),
            draw_order: Vec::new(),
            flip_x: false,
            flip_y: false,
            #[cfg(test)]
            eval_counts: Vec::new(),
        }
    }

    /// Initializes a pose instance at `skeleton`'s setup pose, evaluates all
    /// setup bone world transforms, and applies default-skin activity flags.
    pub fn new(skeleton: &Skeleton2D) -> Self {
        let bone_count = skeleton.bones().len();
        let slot_count = skeleton.slots().len();

        let local_poses = skeleton.bones().iter().map(|b| b.setup).collect();
        let inherit_modes = skeleton.bones().iter().map(|b| b.inherit).collect();
        let slots = skeleton
            .slots()
            .iter()
            .map(|s| SlotState2D {
                color: s.color,
                dark_color: s.dark_color,
                attachment: s.attachment.clone(),
                sequence_index: None,
            })
            .collect();
        let draw_order = (0..(slot_count as u16)).collect();

        let mut instance = Self {
            local_poses,
            inherit_modes,
            bone_active: vec![true; bone_count],
            ik_active: vec![true; skeleton.ik_constraints().len()],
            transform_active: vec![true; skeleton.transform_constraints().len()],
            path_active: vec![true; skeleton.path_constraints().len()],
            physics_active: vec![true; skeleton.physics_constraints().len()],
            world_affines: vec![Affine2::IDENTITY; bone_count],
            bone_eval_seq: vec![0; bone_count],
            eval_seq: 0,
            eval_pass_base: 0,
            slots,
            draw_order,
            flip_x: false,
            flip_y: false,
            #[cfg(test)]
            eval_counts: vec![0; bone_count],
        };
        instance.evaluate_bone_range(skeleton, 0, bone_count as u16);
        instance.refresh_skin_activity(skeleton, None, None);
        instance
    }

    pub fn bone_count(&self) -> usize {
        self.local_poses.len()
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn local_poses(&self) -> &[BonePose2D] {
        &self.local_poses
    }

    pub fn local_poses_mut(&mut self) -> &mut [BonePose2D] {
        &mut self.local_poses
    }

    pub fn bone_local_pose(&self, bone_index: u16) -> Option<BonePose2D> {
        self.local_poses.get(usize::from(bone_index)).copied()
    }

    pub fn set_bone_local_pose(&mut self, bone_index: u16, pose: BonePose2D) -> bool {
        if !pose.is_finite() {
            return false;
        }
        let Some(slot) = self.local_poses.get_mut(usize::from(bone_index)) else {
            return false;
        };
        *slot = pose;
        true
    }

    pub fn bone_inherit_mode(&self, bone_index: u16) -> Option<BoneInheritMode> {
        self.inherit_modes.get(usize::from(bone_index)).copied()
    }

    pub fn set_bone_inherit_mode(&mut self, bone_index: u16, mode: BoneInheritMode) -> bool {
        let Some(slot) = self.inherit_modes.get_mut(usize::from(bone_index)) else {
            return false;
        };
        *slot = mode;
        true
    }

    pub fn is_bone_active(&self, bone_index: u16) -> bool {
        self.bone_active.get(usize::from(bone_index)).copied().unwrap_or(false)
    }

    pub fn is_ik_active(&self, index: u16) -> bool {
        self.ik_active.get(usize::from(index)).copied().unwrap_or(false)
    }

    pub fn is_transform_active(&self, index: u16) -> bool {
        self.transform_active.get(usize::from(index)).copied().unwrap_or(false)
    }

    pub fn is_path_active(&self, index: u16) -> bool {
        self.path_active.get(usize::from(index)).copied().unwrap_or(false)
    }

    pub fn is_physics_active(&self, index: u16) -> bool {
        self.physics_active.get(usize::from(index)).copied().unwrap_or(false)
    }

    pub fn world_affines(&self) -> &[Affine2] {
        &self.world_affines
    }

    pub fn bone_world_affine(&self, bone_index: u16) -> Option<Affine2> {
        self.world_affines.get(usize::from(bone_index)).copied()
    }

    pub fn slots(&self) -> &[SlotState2D] {
        &self.slots
    }

    pub fn slots_mut(&mut self) -> &mut [SlotState2D] {
        &mut self.slots
    }

    pub fn slot(&self, slot_index: u16) -> Option<&SlotState2D> {
        self.slots.get(usize::from(slot_index))
    }

    pub fn slot_mut(&mut self, slot_index: u16) -> Option<&mut SlotState2D> {
        self.slots.get_mut(usize::from(slot_index))
    }

    pub fn draw_order(&self) -> &[u16] {
        &self.draw_order
    }

    /// Sets the slot draw order if `order` is a valid permutation of `0..slot_count`.
    pub fn set_draw_order(&mut self, order: &[u16]) -> bool {
        let count = self.slots.len();
        if order.len() != count {
            return false;
        }
        let mut seen = vec![false; count];
        for &slot in order {
            let idx = usize::from(slot);
            if idx >= count || seen[idx] {
                return false;
            }
            seen[idx] = true;
        }
        self.draw_order.copy_from_slice(order);
        true
    }

    pub fn flip_x(&self) -> bool {
        self.flip_x
    }

    pub fn flip_y(&self) -> bool {
        self.flip_y
    }

    pub fn set_flip(&mut self, flip_x: bool, flip_y: bool) {
        self.flip_x = flip_x;
        self.flip_y = flip_y;
    }

    pub fn reset_bones_to_setup(&mut self, skeleton: &Skeleton2D) {
        if skeleton.bones().len() != self.local_poses.len() {
            return;
        }
        for (i, bone) in skeleton.bones().iter().enumerate() {
            self.local_poses[i] = bone.setup;
            self.inherit_modes[i] = bone.inherit;
        }
    }

    pub fn reset_slots_to_setup(&mut self, skeleton: &Skeleton2D) {
        if skeleton.slots().len() != self.slots.len() {
            return;
        }
        for (i, slot) in skeleton.slots().iter().enumerate() {
            self.slots[i].color = slot.color;
            self.slots[i].dark_color = slot.dark_color;
            copy_opt_string(&mut self.slots[i].attachment, &slot.attachment);
            self.slots[i].sequence_index = None;
            self.draw_order[i] = i as u16;
        }
    }

    #[cfg(feature = "render")]
    pub(crate) fn copy_from(&mut self, other: &Self) {
        self.local_poses.clone_from(&other.local_poses);
        self.inherit_modes.clone_from(&other.inherit_modes);
        self.bone_active.clone_from(&other.bone_active);
        self.ik_active.clone_from(&other.ik_active);
        self.transform_active.clone_from(&other.transform_active);
        self.path_active.clone_from(&other.path_active);
        self.physics_active.clone_from(&other.physics_active);
        self.world_affines.clone_from(&other.world_affines);
        self.bone_eval_seq.clone_from(&other.bone_eval_seq);
        self.eval_seq = other.eval_seq;
        self.eval_pass_base = other.eval_pass_base;
        if self.slots.len() == other.slots.len() {
            for (dst, src) in self.slots.iter_mut().zip(&other.slots) {
                dst.color = src.color;
                dst.dark_color = src.dark_color;
                copy_opt_string(&mut dst.attachment, &src.attachment);
                dst.sequence_index = src.sequence_index;
            }
        } else {
            self.slots.clone_from(&other.slots);
        }
        self.draw_order.clone_from(&other.draw_order);
        self.flip_x = other.flip_x;
        self.flip_y = other.flip_y;
        #[cfg(test)]
        self.eval_counts.clone_from(&other.eval_counts);
    }

    pub fn reset_to_setup_pose(&mut self, skeleton: &Skeleton2D) {
        self.reset_bones_to_setup(skeleton);
        self.reset_slots_to_setup(skeleton);
    }

    /// Recomputes `skin_required` activity flags for bones and constraints from
    /// `skeleton`'s default skin plus the active `skin` and `runtime_skin`.
    pub fn refresh_skin_activity(
        &mut self,
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
    ) {
        let default_skin = skeleton.default_skin();
        for (i, bone) in skeleton.bones().iter().enumerate() {
            if i >= self.bone_active.len() {
                break;
            }
            let idx = i as u16;
            self.bone_active[i] = !bone.skin_required
                || default_skin.bones().binary_search(&idx).is_ok()
                || skin.is_some_and(|s| s.bones().binary_search(&idx).is_ok())
                || runtime_skin.is_some_and(|s| s.bones().binary_search(&idx).is_ok());
        }
        for (i, c) in skeleton.ik_constraints().iter().enumerate() {
            if i >= self.ik_active.len() {
                break;
            }
            let idx = i as u16;
            self.ik_active[i] = !c.skin_required
                || default_skin.ik_constraints().binary_search(&idx).is_ok()
                || skin.is_some_and(|s| s.ik_constraints().binary_search(&idx).is_ok())
                || runtime_skin.is_some_and(|s| s.ik_constraints().binary_search(&idx).is_ok());
        }
        for (i, c) in skeleton.transform_constraints().iter().enumerate() {
            if i >= self.transform_active.len() {
                break;
            }
            let idx = i as u16;
            self.transform_active[i] = !c.skin_required
                || default_skin.transform_constraints().binary_search(&idx).is_ok()
                || skin.is_some_and(|s| s.transform_constraints().binary_search(&idx).is_ok())
                || runtime_skin.is_some_and(|s| s.transform_constraints().binary_search(&idx).is_ok());
        }
        for (i, c) in skeleton.path_constraints().iter().enumerate() {
            if i >= self.path_active.len() {
                break;
            }
            let idx = i as u16;
            self.path_active[i] = !c.skin_required
                || default_skin.path_constraints().binary_search(&idx).is_ok()
                || skin.is_some_and(|s| s.path_constraints().binary_search(&idx).is_ok())
                || runtime_skin.is_some_and(|s| s.path_constraints().binary_search(&idx).is_ok());
        }
        for (i, c) in skeleton.physics_constraints().iter().enumerate() {
            if i >= self.physics_active.len() {
                break;
            }
            let idx = i as u16;
            self.physics_active[i] = !c.skin_required
                || default_skin.physics_constraints().binary_search(&idx).is_ok()
                || skin.is_some_and(|s| s.physics_constraints().binary_search(&idx).is_ok())
                || runtime_skin.is_some_and(|s| s.physics_constraints().binary_search(&idx).is_ok());
        }
    }

    pub fn evaluate_single_bone(&mut self, skeleton: &Skeleton2D, bone_index: u16) {
        let idx = usize::from(bone_index);
        if idx >= self.local_poses.len() || idx >= skeleton.bones().len() || !self.bone_active[idx] {
            return;
        }
        #[cfg(test)]
        {
            self.eval_counts[idx] += 1;
        }
        self.eval_seq = self.eval_seq.wrapping_add(1);
        if self.eval_seq == 0 {
            self.bone_eval_seq.fill(0);
            self.eval_pass_base = 0;
            self.eval_seq = 1;
        }
        self.bone_eval_seq[idx] = self.eval_seq;
        let parent_affine = skeleton.bones()[idx]
            .parent
            .and_then(|p| self.world_affines.get(usize::from(p)).copied());
        self.world_affines[idx] = compute_bone_world_affine(
            self.local_poses[idx],
            self.inherit_modes[idx],
            parent_affine,
            self.flip_x,
            self.flip_y,
        );
    }

    /// Evaluates `bone_index` and any active ancestor whose world transform has
    /// not yet been evaluated in the current [`Self::evaluate_world_transforms_with`]
    /// pass or is older than its parent's latest constraint update.
    pub(crate) fn ensure_bone_chain_evaluated(
        &mut self,
        skeleton: &Skeleton2D,
        bone_index: u16,
        chain_scratch: &mut Vec<u16>,
    ) {
        let bones = skeleton.bones();
        if usize::from(bone_index) >= bones.len() || usize::from(bone_index) >= self.bone_eval_seq.len() {
            return;
        }
        chain_scratch.clear();
        let mut cur = Some(bone_index);
        while let Some(b) = cur {
            chain_scratch.push(b);
            cur = bones.get(usize::from(b)).and_then(|d| d.parent);
        }
        let mut parent_seq = self.eval_pass_base;
        for &b in chain_scratch.iter().rev() {
            let idx = usize::from(b);
            if self.bone_active[idx]
                && (self.bone_eval_seq[idx] <= self.eval_pass_base || self.bone_eval_seq[idx] < parent_seq)
            {
                self.evaluate_single_bone(skeleton, b);
            }
            parent_seq = self.bone_eval_seq[idx].max(parent_seq);
        }
    }

    #[cfg(test)]
    pub(crate) fn reset_bone_eval_counts(&mut self) {
        self.eval_counts.fill(0);
    }

    #[cfg(test)]
    pub(crate) fn bone_eval_counts(&self) -> &[u32] {
        &self.eval_counts
    }

    pub fn evaluate_bone_range(&mut self, skeleton: &Skeleton2D, start: u16, end: u16) {
        for bone_index in start..end {
            self.evaluate_single_bone(skeleton, bone_index);
        }
    }

    /// Evaluates `skeleton`'s precompiled [`UpdateOp2D`] schedule without
    /// external constraint solvers (pure hierarchical rest/applied bone pose).
    pub fn evaluate_world_transforms(&mut self, skeleton: &Skeleton2D) {
        self.evaluate_world_transforms_with(skeleton, |_, _| {});
    }

    /// Evaluates `skeleton`'s precompiled [`UpdateOp2D`] schedule, invoking
    /// `solve_constraint` on each active constraint operation.
    pub fn evaluate_world_transforms_with(
        &mut self,
        skeleton: &Skeleton2D,
        mut solve_constraint: impl FnMut(&mut Self, UpdateOp2D),
    ) {
        if skeleton.bones().len() != self.local_poses.len() {
            return;
        }
        let headroom = (skeleton.bones().len() as u32).saturating_mul(16).max(64);
        if self.eval_seq > u32::MAX - headroom {
            self.bone_eval_seq.fill(0);
            self.eval_seq = 0;
        }
        self.eval_pass_base = self.eval_seq;
        for &op in skeleton.update_plan() {
            match op {
                UpdateOp2D::BoneRange { start, end } => self.evaluate_bone_range(skeleton, start, end),
                UpdateOp2D::Bone(bone) => self.evaluate_single_bone(skeleton, bone),
                UpdateOp2D::IK(idx) if self.is_ik_active(idx) => solve_constraint(self, op),
                UpdateOp2D::Transform(idx) if self.is_transform_active(idx) => solve_constraint(self, op),
                UpdateOp2D::Path(idx) if self.is_path_active(idx) => solve_constraint(self, op),
                UpdateOp2D::Physics(idx) if self.is_physics_active(idx) => solve_constraint(self, op),
                UpdateOp2D::IK(_) | UpdateOp2D::Transform(_) | UpdateOp2D::Path(_) | UpdateOp2D::Physics(_) => {}
            }
        }
    }

    /// Resolves the active attachment on `slot_index` in priority order:
    /// `runtime_skin` -> `skin` -> `skeleton.default_skin()`.
    pub fn resolve_slot_attachment<'a>(
        &self,
        skeleton: &'a Skeleton2D,
        slot_index: u16,
        skin: Option<&'a Skin2D>,
        runtime_skin: Option<&'a RuntimeSkinData2D>,
    ) -> Option<&'a ResolvedAttachment2D> {
        let name = self.slots.get(usize::from(slot_index))?.attachment.as_deref()?;
        if let Some(custom) = runtime_skin
            && let Some(att) = custom.attachment(slot_index, name)
        {
            return Some(att);
        }
        if let Some(active) = skin
            && let Some(att) = active.attachment(slot_index, name)
        {
            return Some(att);
        }
        skeleton.default_attachment(slot_index, name)
    }

    /// Computes the four skeleton-space corners `[bottom_left, bottom_right, top_right, top_left]`
    /// of a `Region` attachment attached to `slot_bone`.
    pub fn compute_region_quad(
        &self,
        slot_bone: u16,
        offset: Vec2,
        rotation: f32,
        scale: Vec2,
        size: Vec2,
    ) -> Option<[Vec2; 4]> {
        let bone_affine = self.bone_world_affine(slot_bone)?;
        let region_affine = bone_affine
            * NodePose2D::new(offset.to_script(), rotation, scale.to_script())
                .to_matrix()
                .to_glam();
        let half = size * 0.5;
        Some([
            region_affine.transform_point2(Vec2::new(-half.x, -half.y)),
            region_affine.transform_point2(Vec2::new(half.x, -half.y)),
            region_affine.transform_point2(Vec2::new(half.x, half.y)),
            region_affine.transform_point2(Vec2::new(-half.x, half.y)),
        ])
    }

    /// Evaluates a [`PointAttachment2D`] on `slot_bone` into `(skeleton_position, skeleton_rotation_rad)`.
    pub fn compute_point_pose(&self, slot_bone: u16, point: PointAttachment2D) -> Option<(Vec2, f32)> {
        let bone_affine = self.bone_world_affine(slot_bone)?;
        let position = bone_affine.transform_point2(point.position.to_glam());
        let dir = bone_affine.matrix2 * Vec2::from_angle(point.rotation);
        let rotation = if dir.length_squared() > AXIS_EPSILON_SQ {
            dir.to_angle()
        } else {
            0.0
        };
        Some((position, rotation))
    }

    /// Deforms `vertices` into skeleton-space positions in `out`, applying
    /// optional FFD `ffd_offsets` (either empty or matching `vertices.bind_entry_count()`).
    pub fn deform_vertices(
        &self,
        slot_bone: u16,
        vertices: &VertexVertices2D,
        ffd_offsets: Option<&[Vec2]>,
        out: &mut Vec<Vec2>,
    ) -> bool {
        if let Some(offsets) = ffd_offsets
            && !offsets.is_empty()
            && offsets.len() != vertices.bind_entry_count()
        {
            return false;
        }
        let offsets = ffd_offsets.filter(|o| !o.is_empty());

        match vertices {
            VertexVertices2D::Local(points) => {
                let Some(bone_affine) = self.bone_world_affine(slot_bone) else {
                    return false;
                };
                out.clear();
                out.reserve(points.len());
                for (i, &p) in points.iter().enumerate() {
                    let local = p.to_glam() + offsets.map_or(Vector2::ZERO, |o| o[i].to_script()).to_glam();
                    out.push(bone_affine.transform_point2(local));
                }
                true
            }
            VertexVertices2D::Weighted {
                influences,
                bind_positions,
            } => {
                let vcount = influences.vertex_count();
                out.clear();
                out.reserve(vcount);
                let mut cursor = 0usize;
                for v in 0..vcount {
                    let Some(slice) = influences.vertex(v) else {
                        out.clear();
                        return false;
                    };
                    let mut acc = Vec2::ZERO;
                    for inf in slice {
                        let Some(bone_affine) = self.bone_world_affine(inf.joint) else {
                            out.clear();
                            return false;
                        };
                        let Some(&bind) = bind_positions.get(cursor) else {
                            out.clear();
                            return false;
                        };
                        let local = bind.to_glam() + offsets.map_or(Vector2::ZERO, |o| o[cursor].to_script()).to_glam();
                        acc += bone_affine.transform_point2(local) * inf.weight;
                        cursor += 1;
                    }
                    out.push(acc);
                }
                true
            }
        }
    }

    /// Composes `bone_index`'s skeleton-space [`Affine2`] with an entity's
    /// [`WorldTransform2D`].
    #[cfg(feature = "render")]
    pub fn bone_world_affine_in_entity(&self, bone_index: u16, entity_world: &WorldTransform2D) -> Option<Affine2> {
        Some(entity_world.to_matrix().to_glam() * self.bone_world_affine(bone_index)?)
    }

    /// Composes `bone_index`'s skeleton-space [`Affine2`] with an entity's
    /// local [`Transform2D`].
    #[cfg(feature = "render")]
    pub fn bone_world_affine_from_local(&self, bone_index: u16, entity_local: &Transform2D) -> Option<Affine2> {
        Some(entity_local.to_matrix().to_glam() * self.bone_world_affine(bone_index)?)
    }

    /// Decomposes `bone_index`'s world transform under `entity_world` into a
    /// [`NodePose2D`] while preserving Y-axis flip parity via [`decompose_affine_2d`].
    #[cfg(feature = "render")]
    pub fn bone_node_pose_in_entity(&self, bone_index: u16, entity_world: &WorldTransform2D) -> Option<NodePose2D> {
        let combined = self.bone_world_affine_in_entity(bone_index, entity_world)?;
        let flip_y = (entity_world.scale().y < 0.0) != self.flip_y;
        let (scale, rotation, position) = decompose_affine_2d(combined, flip_y);
        Some(NodePose2D::new(position.to_script(), rotation, scale.to_script()))
    }
}
