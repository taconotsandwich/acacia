//! Persistent per-instance slot, bone, and constraint overrides, track tuning,
//! follow-on chaining, and Spine 4.2 bounding-box hit-testing for [`Animator2D`].

use acacia_animation_core::{AnimationFade, BoneIndex};
use acacia_core::acacia_math::delta_angle;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::playback::{PlaybackHandle, PlaybackResult};
use acacia_core::{AssetId, AssetRef, NodePose2D, Vector2};
use acacia_ecs::{Transform2D, WorldTransform2D, decompose_affine_2d};
use glam::{Affine2, Vec2};

use crate::skeleton::{
    BonePose2D, IKConstraintIndex, IKConstraintOverride2D, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_SLOTS_2D,
    PathConstraintIndex, PathConstraintOverride2D, PhysicsConstraintIndex, PhysicsConstraintOverride2D,
    ResolvedAttachment2D, RuntimeSkinData2D, RuntimeSkinHandle2D, Skeleton2D, Skin2D, SlotIndex,
    TransformConstraintIndex, TransformConstraintOverride2D,
};
use crate::tracks::{AnimationClip2D, MAX_TRACKS_2D, TrackMixerError2D};

use super::component::{Animator2D, Animator2DError};

pub(crate) const MAX_OVERRIDE_ENTRIES_2D: usize = 512;

fn map_mixer_err(err: TrackMixerError2D) -> Animator2DError {
    match err {
        TrackMixerError2D::TrackOutOfBounds { .. } => Animator2DError::TrackOutOfBounds,
        TrackMixerError2D::QueueFull { .. } => Animator2DError::QueueFull,
        TrackMixerError2D::MixTableFull(_) => Animator2DError::MixTableFull,
        TrackMixerError2D::NilClipId => Animator2DError::EmptyAsset,
        TrackMixerError2D::InvalidParameter(_) => Animator2DError::InvalidParameter,
    }
}

fn check_unit_weight(value: f32) -> Result<f32, Animator2DError> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(Animator2DError::InvalidAlpha)
    }
}

fn check_finite_scalar(value: f32) -> Result<f32, Animator2DError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Animator2DError::InvalidParameter)
    }
}

fn check_finite_vec(value: Vec2) -> Result<Vec2, Animator2DError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Animator2DError::InvalidParameter)
    }
}

fn check_unit_vec(value: Vec2) -> Result<Vec2, Animator2DError> {
    if value.is_finite() && (0.0..=1.0).contains(&value.x) && (0.0..=1.0).contains(&value.y) {
        Ok(value)
    } else {
        Err(Animator2DError::InvalidAlpha)
    }
}

impl Animator2D {
    /// Registers a directed `(from, to)` crossfade duration and curve.
    pub fn set_mix(
        &mut self,
        from: AssetRef<AnimationClip2D>,
        to: AssetRef<AnimationClip2D>,
        fade: AnimationFade,
    ) -> Result<(), Animator2DError> {
        if from.is_nil() || to.is_nil() {
            return Err(Animator2DError::EmptyAsset);
        }
        crate::engine::check_animator_2d_fade(fade)?;
        self.mixer.set_mix(from.id(), to.id(), fade).map_err(map_mixer_err)
    }

    /// Chains an `<empty>` fade-out after `predecessor` on the same track.
    pub fn then_empty_track(
        &mut self,
        predecessor: PlaybackHandle,
        fade: AnimationFade,
        delay: f32,
    ) -> Result<PlaybackHandle, Animator2DError> {
        let handle = self.issue_playback();
        self.then_empty_track_as(handle, predecessor, fade, delay)?;
        Ok(handle)
    }

    pub(crate) fn then_empty_track_as(
        &mut self,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        fade: AnimationFade,
        delay: f32,
    ) -> Result<(), Animator2DError> {
        crate::engine::check_animator_2d_fade(fade)?;
        if !delay.is_finite() || delay < 0.0 {
            return Err(Animator2DError::InvalidParameter);
        }
        let Some(track) = self.mixer.track_for_playback(predecessor) else {
            let owner = self.playbacks.owner(predecessor);
            if self.playbacks.begin(handle, owner) {
                self.playbacks.finish(handle, PlaybackResult::Rejected);
            }
            return Err(Animator2DError::PredecessorNotFound);
        };
        let owner = self.playbacks.owner(predecessor);
        if !self.playbacks.begin(handle, owner) {
            return Err(Animator2DError::PredecessorNotFound);
        }
        let delay_opt = if delay > 0.0 { Some(delay) } else { None };
        if let Err(err) = self
            .mixer
            .queue_empty_animation_owned(track, fade, delay_opt, owner, handle)
        {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return Err(map_mixer_err(err));
        }
        self.pose_dirty = true;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        Ok(())
    }

    pub(crate) fn then_track_owned_as(
        &mut self,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        clip: acacia_loader::Handle<AnimationClip2D>,
        options: crate::tracks::TrackPlayOptions2D,
        delay: f32,
    ) -> Result<(), Animator2DError> {
        if !delay.is_finite() || delay < 0.0 {
            return Err(Animator2DError::InvalidParameter);
        }
        let Some(track) = self.mixer.track_for_playback(predecessor) else {
            if self.playbacks.begin(handle, options.owner) {
                self.playbacks.finish(handle, PlaybackResult::Rejected);
            }
            return Err(Animator2DError::PredecessorNotFound);
        };
        let delay_opt = if delay > 0.0 { Some(delay) } else { None };
        self.queue_track_owned_as(handle, track, clip, delay_opt, options);
        Ok(())
    }

    /// Returns the active [`PlaybackHandle`] on `track`, or `PlaybackHandle::INVALID`.
    pub fn get_track_playback(&self, track: usize) -> PlaybackHandle {
        self.mixer
            .track(track)
            .map_or(PlaybackHandle::INVALID, |entry| entry.playback())
    }

    /// Returns the blend alpha of the active entry on `track`.
    pub fn get_track_alpha(&self, track: usize) -> Option<f32> {
        self.mixer.track(track).map(|entry| entry.alpha())
    }

    /// Sets the blend alpha in `0.0..=1.0` of the active entry on `track`.
    pub fn set_track_alpha(&mut self, track: usize, alpha: f32) -> Result<(), Animator2DError> {
        if track >= MAX_TRACKS_2D {
            return Err(Animator2DError::TrackOutOfBounds);
        }
        let alpha = check_unit_weight(alpha)?;
        let entry = self.mixer.track_mut(track).ok_or(Animator2DError::TrackNotActive)?;
        entry.set_alpha(alpha).map_err(map_mixer_err)?;
        self.pose_dirty = true;
        Ok(())
    }

    /// Returns the playback speed multiplier of the active entry on `track`.
    pub fn get_track_speed(&self, track: usize) -> Option<f32> {
        self.mixer.track(track).map(|entry| entry.time_scale())
    }

    /// Sets the finite non-negative speed multiplier of the active entry on `track`.
    pub fn set_track_speed(&mut self, track: usize, speed: f32) -> Result<(), Animator2DError> {
        if track >= MAX_TRACKS_2D {
            return Err(Animator2DError::TrackOutOfBounds);
        }
        let speed = crate::engine::check_animator_2d_speed_err(speed)?;
        let entry = self.mixer.track_mut(track).ok_or(Animator2DError::TrackNotActive)?;
        entry.set_time_scale(speed).map_err(map_mixer_err)?;
        self.pose_dirty = true;
        Ok(())
    }

    /// Returns the raw playback cursor (seconds) of the active entry on `track`.
    pub fn get_track_time(&self, track: usize) -> Option<f32> {
        self.mixer.track(track).map(|entry| entry.raw_cursor())
    }

    /// Seeks the active entry on `track` to `seconds`.
    pub fn seek_track(&mut self, track: usize, seconds: f32) -> Result<(), Animator2DError> {
        if track >= MAX_TRACKS_2D {
            return Err(Animator2DError::TrackOutOfBounds);
        }
        let seconds = check_finite_scalar(seconds)?;
        let entry = self.mixer.track_mut(track).ok_or(Animator2DError::TrackNotActive)?;
        entry.seek_raw_cursor(seconds).map_err(map_mixer_err)?;
        self.pose_dirty = true;
        Ok(())
    }

    // --- Skins & persistent slot attachment overrides -----------------------

    /// Clears both the authored [`Skin2D`] asset and any bound
    /// [`RuntimeSkin2D`](crate::skeleton::RuntimeSkin2D).
    pub fn clear_skin(&mut self) {
        self.set_skin_handle(acacia_loader::Handle::new(AssetId::NIL));
        self.set_runtime_skin_handle(RuntimeSkinHandle2D::INVALID);
    }

    /// Sets a persistent attachment override on `slot` (`None` hides the slot).
    pub fn set_slot_attachment(
        &mut self,
        slot: SlotIndex,
        attachment_name: Option<&str>,
    ) -> Result<(), Animator2DError> {
        if usize::from(slot.value) >= MAX_SLOTS_2D {
            return Err(Animator2DError::IndexOutOfRange);
        }
        if !self.slot_attachment_overrides.contains_key(&slot.value)
            && self.slot_attachment_overrides.len() >= MAX_OVERRIDE_ENTRIES_2D
        {
            return Err(Animator2DError::InvalidParameter);
        }
        let value = attachment_name.filter(|s| !s.is_empty()).map(str::to_owned);
        if let Some(slot_state) = self.pose.slot_mut(slot.value) {
            slot_state.attachment.clone_from(&value);
        }
        self.slot_attachment_overrides.insert(slot.value, value);
        self.pose_dirty = true;
        Ok(())
    }

    pub fn clear_slot_attachment_override(&mut self, slot: SlotIndex) {
        if self.slot_attachment_overrides.remove(&slot.value).is_some() {
            self.pose_dirty = true;
        }
    }

    pub fn clear_slot_attachment_overrides(&mut self) {
        if !self.slot_attachment_overrides.is_empty() {
            self.slot_attachment_overrides.clear();
            self.pose_dirty = true;
        }
    }

    // --- Bone local overrides -----------------------------------------------

    /// Blends `pose` over `bone`'s animated local pose by `alpha` in `0.0..=1.0`
    /// before constraints run.
    pub fn set_bone_local_override(
        &mut self,
        bone: BoneIndex,
        pose: BonePose2D,
        alpha: f32,
    ) -> Result<(), Animator2DError> {
        if usize::from(bone.value) >= MAX_BONES_2D {
            return Err(Animator2DError::IndexOutOfRange);
        }
        if !pose.is_finite() {
            return Err(Animator2DError::InvalidParameter);
        }
        let alpha = check_unit_weight(alpha)?;
        if !self.bone_local_overrides.contains_key(&bone.value)
            && self.bone_local_overrides.len() >= MAX_OVERRIDE_ENTRIES_2D
        {
            return Err(Animator2DError::InvalidParameter);
        }
        self.bone_local_overrides.insert(bone.value, (pose, alpha));
        self.pose_dirty = true;
        Ok(())
    }

    pub fn clear_bone_override(&mut self, bone: BoneIndex) {
        if self.bone_local_overrides.remove(&bone.value).is_some() {
            self.pose_dirty = true;
        }
    }

    pub fn clear_bone_overrides(&mut self) {
        if !self.bone_local_overrides.is_empty() {
            self.bone_local_overrides.clear();
            self.pose_dirty = true;
        }
    }

    // --- Spine 4.2 constraint overrides & physics impulses ------------------

    pub fn set_ik_mix(
        &mut self,
        constraint: IKConstraintIndex,
        mix: f32,
        softness: f32,
        bend_direction: i8,
    ) -> Result<(), Animator2DError> {
        if usize::from(constraint.value) >= MAX_CONSTRAINTS_2D {
            return Err(Animator2DError::IndexOutOfRange);
        }
        let mix = check_unit_weight(mix)?;
        let softness = check_finite_scalar(softness)?;
        if softness < 0.0 || (bend_direction != -1 && bend_direction != 1) {
            return Err(Animator2DError::InvalidParameter);
        }
        self.ik_overrides_persistent
            .insert(constraint.value, (mix, softness, bend_direction));
        self.pose_dirty = true;
        Ok(())
    }

    pub fn clear_ik_override(&mut self, constraint: IKConstraintIndex) {
        if self.ik_overrides_persistent.remove(&constraint.value).is_some() {
            self.pose_dirty = true;
        }
    }

    pub fn set_transform_constraint_mix(
        &mut self,
        constraint: TransformConstraintIndex,
        rotate_mix: f32,
        translate_mix: Vector2,
        scale_mix: Vector2,
        shear_y_mix: f32,
    ) -> Result<(), Animator2DError> {
        if usize::from(constraint.value) >= MAX_CONSTRAINTS_2D {
            return Err(Animator2DError::IndexOutOfRange);
        }
        let rotate_mix = check_unit_weight(rotate_mix)?;
        let translate_mix = check_unit_vec(translate_mix.to_glam())?;
        let scale_mix = check_unit_vec(scale_mix.to_glam())?;
        let shear_y_mix = check_unit_weight(shear_y_mix)?;
        self.transform_overrides_persistent
            .insert(constraint.value, (rotate_mix, translate_mix, scale_mix, shear_y_mix));
        self.pose_dirty = true;
        Ok(())
    }

    pub fn clear_transform_constraint_override(&mut self, constraint: TransformConstraintIndex) {
        if self.transform_overrides_persistent.remove(&constraint.value).is_some() {
            self.pose_dirty = true;
        }
    }

    pub fn set_path_constraint_position(
        &mut self,
        constraint: PathConstraintIndex,
        position: f32,
        spacing: f32,
    ) -> Result<(), Animator2DError> {
        if usize::from(constraint.value) >= MAX_CONSTRAINTS_2D {
            return Err(Animator2DError::IndexOutOfRange);
        }
        let position = check_finite_scalar(position)?;
        let spacing = check_finite_scalar(spacing)?;
        self.path_position_overrides_persistent
            .insert(constraint.value, (position, spacing));
        self.pose_dirty = true;
        Ok(())
    }

    pub fn set_path_constraint_mix(
        &mut self,
        constraint: PathConstraintIndex,
        rotate_mix: f32,
        translate_mix: Vector2,
    ) -> Result<(), Animator2DError> {
        if usize::from(constraint.value) >= MAX_CONSTRAINTS_2D {
            return Err(Animator2DError::IndexOutOfRange);
        }
        let rotate_mix = check_unit_weight(rotate_mix)?;
        let translate_mix = check_unit_vec(translate_mix.to_glam())?;
        self.path_mix_overrides_persistent
            .insert(constraint.value, (rotate_mix, translate_mix));
        self.pose_dirty = true;
        Ok(())
    }

    pub fn clear_path_constraint_override(&mut self, constraint: PathConstraintIndex) {
        let removed_pos = self
            .path_position_overrides_persistent
            .remove(&constraint.value)
            .is_some();
        let removed_mix = self.path_mix_overrides_persistent.remove(&constraint.value).is_some();
        if removed_pos || removed_mix {
            self.pose_dirty = true;
        }
    }

    pub fn set_physics_constraint_mix(
        &mut self,
        constraint: PhysicsConstraintIndex,
        mix: f32,
    ) -> Result<(), Animator2DError> {
        if usize::from(constraint.value) >= MAX_CONSTRAINTS_2D {
            return Err(Animator2DError::IndexOutOfRange);
        }
        let mix = check_unit_weight(mix)?;
        self.physics_overrides_persistent.insert(constraint.value, mix);
        self.pose_dirty = true;
        Ok(())
    }

    pub fn clear_physics_constraint_override(&mut self, constraint: PhysicsConstraintIndex) {
        if self.physics_overrides_persistent.remove(&constraint.value).is_some() {
            self.pose_dirty = true;
        }
    }

    pub fn physics_translate(&mut self, delta: Vector2) -> Result<(), Animator2DError> {
        let delta = check_finite_vec(delta.to_glam())?;
        self.constraint_state.translate_physics(delta);
        self.pose_dirty = true;
        Ok(())
    }

    pub fn physics_rotate(&mut self, origin: Vector2, radians: f32) -> Result<(), Animator2DError> {
        let origin = check_finite_vec(origin.to_glam())?;
        let radians = check_finite_scalar(radians)?;
        self.constraint_state.rotate_physics(origin, radians);
        self.pose_dirty = true;
        Ok(())
    }

    pub fn reset_physics(&mut self) {
        self.constraint_state.reset_physics();
        self.pose_dirty = true;
    }

    // --- Evaluation integration & pose/attachment queries -------------------

    pub(crate) fn apply_persistent_overrides(&mut self, skeleton: &Skeleton2D) {
        for (&slot_idx, attachment_opt) in &self.slot_attachment_overrides {
            if let Some(slot) = self.pose.slot_mut(slot_idx) {
                slot.attachment = attachment_opt.clone();
            }
        }
        for (&bone_idx, &(target_pose, alpha)) in &self.bone_local_overrides {
            if let Some(current) = self.pose.bone_local_pose(bone_idx) {
                let blended = if alpha >= 1.0 {
                    target_pose
                } else if alpha <= 0.0 {
                    current
                } else {
                    let dr = delta_angle(current.trs.rotation, target_pose.trs.rotation);
                    BonePose2D::new(
                        NodePose2D::new(
                            current.trs.position.lerp(target_pose.trs.position, alpha),
                            current.trs.rotation + dr * alpha,
                            current.trs.scale.lerp(target_pose.trs.scale, alpha),
                        ),
                        current.shear.lerp(target_pose.shear, alpha),
                    )
                };
                self.pose.set_bone_local_pose(bone_idx, blended);
            }
        }
        for (&idx, &(mix, softness, bend_direction)) in &self.ik_overrides_persistent {
            let i = usize::from(idx);
            if let (Some(data), Some(slot)) = (
                skeleton.ik_constraints().get(i),
                self.constraint_state.ik_overrides.get_mut(i),
            ) {
                let mut ov = slot.unwrap_or_else(|| IKConstraintOverride2D::from_data(data));
                ov.mix = mix;
                ov.softness = softness;
                ov.bend_direction = bend_direction;
                *slot = Some(ov);
            }
        }
        for (&idx, &(rot, tr, sc, shy)) in &self.transform_overrides_persistent {
            let i = usize::from(idx);
            if let (Some(data), Some(slot)) = (
                skeleton.transform_constraints().get(i),
                self.constraint_state.transform_overrides.get_mut(i),
            ) {
                let mut ov = slot.unwrap_or_else(|| TransformConstraintOverride2D::from_data(data));
                ov.mix_rotate = rot;
                ov.mix_x = tr.x;
                ov.mix_y = tr.y;
                ov.mix_scale_x = sc.x;
                ov.mix_scale_y = sc.y;
                ov.mix_shear_y = shy;
                *slot = Some(ov);
            }
        }
        for (&idx, &(position, spacing)) in &self.path_position_overrides_persistent {
            let i = usize::from(idx);
            if let (Some(data), Some(slot)) = (
                skeleton.path_constraints().get(i),
                self.constraint_state.path_overrides.get_mut(i),
            ) {
                let mut ov = slot.unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
                ov.position = position;
                ov.spacing = spacing;
                *slot = Some(ov);
            }
        }
        for (&idx, &(rot, tr)) in &self.path_mix_overrides_persistent {
            let i = usize::from(idx);
            if let (Some(data), Some(slot)) = (
                skeleton.path_constraints().get(i),
                self.constraint_state.path_overrides.get_mut(i),
            ) {
                let mut ov = slot.unwrap_or_else(|| PathConstraintOverride2D::from_data(data));
                ov.mix_rotate = rot;
                ov.mix_x = tr.x;
                ov.mix_y = tr.y;
                *slot = Some(ov);
            }
        }
        for (&idx, &mix) in &self.physics_overrides_persistent {
            let i = usize::from(idx);
            if let (Some(data), Some(slot)) = (
                skeleton.physics_constraints().get(i),
                self.constraint_state.physics_overrides.get_mut(i),
            ) {
                let mut ov = slot.unwrap_or_else(|| PhysicsConstraintOverride2D::from_data(data));
                ov.mix = mix;
                *slot = Some(ov);
            }
        }
    }

    pub(crate) fn compute_bone_world_pose(
        &self,
        bone: BoneIndex,
        entity_world: Option<&WorldTransform2D>,
        entity_local: Option<&Transform2D>,
    ) -> Option<NodePose2D> {
        let world = resolve_entity_world(entity_world, entity_local);
        let affine = self.pose.bone_world_affine_in_entity(bone.value, &world)?;
        if !affine.is_finite() {
            return None;
        }
        let flip_y = (world.scale().y < 0.0) != self.pose.flip_y();
        let (scale, rotation, position) = decompose_affine_2d(affine, flip_y);
        Some(NodePose2D::new(position.to_script(), rotation, scale.to_script()))
    }

    pub(crate) fn compute_point_attachment_world_pose(
        &self,
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
        slot: SlotIndex,
        entity_world: Option<&WorldTransform2D>,
        entity_local: Option<&Transform2D>,
    ) -> Option<NodePose2D> {
        let slot_data = skeleton.slots().get(usize::from(slot.value))?;
        let attachment = self
            .pose
            .resolve_slot_attachment(skeleton, slot.value, skin, runtime_skin)?;
        let ResolvedAttachment2D::Point(point) = attachment else {
            return None;
        };
        let (pt_pos, pt_rot) = self.pose.compute_point_pose(slot_data.bone, *point)?;
        let world = resolve_entity_world(entity_world, entity_local);
        let combined = world.to_matrix().to_glam() * Affine2::from_angle_translation(pt_rot, pt_pos);
        if !combined.is_finite() {
            return None;
        }
        let flip_y = world.scale().y < 0.0;
        let (scale, rotation, position) = decompose_affine_2d(combined, flip_y);
        Some(NodePose2D::new(position.to_script(), rotation, scale.to_script()))
    }

    pub(crate) fn hit_test_bounding_box_world(
        &self,
        skeleton: &Skeleton2D,
        skin: Option<&Skin2D>,
        runtime_skin: Option<&RuntimeSkinData2D>,
        world_point: Vec2,
        entity_world: Option<&WorldTransform2D>,
        entity_local: Option<&Transform2D>,
    ) -> Option<SlotIndex> {
        if !world_point.is_finite() {
            return None;
        }
        let world = resolve_entity_world(entity_world, entity_local);
        let affine = world.to_matrix().to_glam();
        if !affine.is_finite() || affine.matrix2.determinant().abs() <= 1e-8 {
            return None;
        }
        let local_point = affine.inverse().transform_point2(world_point);
        if !local_point.is_finite() {
            return None;
        }
        let mut poly = Vec::new();
        for &slot_idx in self.pose.draw_order().iter().rev() {
            let Some(slot_data) = skeleton.slots().get(usize::from(slot_idx)) else {
                continue;
            };
            if !self.pose.is_bone_active(slot_data.bone) {
                continue;
            }
            let Some(att_name) = self.pose.slot(slot_idx).and_then(|s| s.attachment.as_deref()) else {
                continue;
            };
            let Some(ResolvedAttachment2D::BoundingBox(bbox)) =
                self.pose
                    .resolve_slot_attachment(skeleton, slot_idx, skin, runtime_skin)
            else {
                continue;
            };
            let ffd = self.deform_state.offsets(slot_idx, att_name);
            poly.clear();
            if self
                .pose
                .deform_vertices(slot_data.bone, &bbox.vertices, ffd, &mut poly)
                && point_in_polygon(local_point, &poly)
            {
                return Some(SlotIndex { value: slot_idx });
            }
        }
        None
    }
}

fn resolve_entity_world(
    entity_world: Option<&WorldTransform2D>,
    entity_local: Option<&Transform2D>,
) -> WorldTransform2D {
    entity_world
        .copied()
        .or_else(|| entity_local.map(Transform2D::to_world))
        .unwrap_or_else(WorldTransform2D::identity)
}

fn point_in_polygon(point: Vec2, poly: &[Vec2]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[j];
        let intersects =
            ((a.y > point.y) != (b.y > point.y)) && (point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}
