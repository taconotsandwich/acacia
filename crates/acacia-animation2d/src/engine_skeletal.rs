//! Engine-internal skeletal 2D helpers, checked writes, and asset constructors
//! shared with `acacia-animation2d-ffi`, `acacia-behavior-animation`, and
//! integration tests without widening [`crate::script`].

use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};
use glam::Affine2;

use crate::skeleton::{
    BoneData2D, BonePose2D, ResolvedSkinEntry2D, Skeleton2D, SkeletonCounts2D, SkeletonValidationError, Skin2D,
    SlotData2D, StoredSkeleton2D, StoredSkin2D,
};
use crate::tracks::{AnimationClip2D, AnimationClip2DValidationError, StoredAnimationClip2D, TrackMixBlend};

#[cfg(feature = "render")]
use acacia_animation_core::{
    AnimationFade, AnimationUpdateMode, BoneIndex, LoopMode, RagdollState, RagdollTransitionError,
};
#[cfg(feature = "render")]
use acacia_app::{SortLayer, SortOrder};
#[cfg(feature = "render")]
use acacia_core::playback::{PlaybackHandle, PlaybackTable};
#[cfg(feature = "render")]
use acacia_core::{AssetRef, ClockId, Color, Entity, NodePose2D, TextureRef};
#[cfg(feature = "render")]
use acacia_ecs::{Transform2D, WorldTransform2D};
#[cfg(feature = "render")]
use glam::Vec2;

#[cfg(feature = "render")]
use crate::physics_sync::{RagdollBoneEntry2D, RagdollError2D, RagdollMapping2D, RagdollMode2D, SkeletonCollider};
#[cfg(feature = "render")]
use crate::renderer::{
    MAX_SEPARATOR_SLOTS_2D, SkeletonRenderer, SkeletonRendererError, SkeletonShadowCaster, SlotTintOverride2D,
};
#[cfg(feature = "render")]
use crate::skeletal_animator::{Animator2D, Animator2DError};
#[cfg(feature = "render")]
use std::sync::Arc;

#[cfg(feature = "render")]
use crate::skeleton::{
    IKConstraintIndex, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_SLOTS_2D, PathConstraintIndex, PhysicsConstraintIndex,
    RuntimeSkinData2D, RuntimeSkinHandle2D, RuntimeSkinPin2D, SkeletonPose2D, SlotIndex, TransformConstraintIndex,
};
#[cfg(feature = "render")]
use crate::sockets::SocketAttachment2D;
#[cfg(feature = "render")]
use crate::tracks::{MAX_TRACKS_2D, TrackMixerError2D, TrackPlayOptions, TrackPlayOptions2D};
#[cfg(feature = "render")]
use crate::transform_target::TransformAnimationTarget2D;

/// Whether this build of `acacia-animation2d` was compiled with `physics-2d`.
pub const HAS_PHYSICS_2D: bool = cfg!(feature = "physics-2d");

// ---------------------------------------------------------------------------
// Asset handle loaders & asset inspection helpers
// ---------------------------------------------------------------------------

pub fn skeleton_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<Skeleton2D> {
    if id == AssetId::NIL {
        return Handle::new(AssetId::NIL);
    }
    match server {
        Some(server) => server.load::<Skeleton2D>(id),
        None => Handle::new(id),
    }
}

pub fn skin_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<Skin2D> {
    if id == AssetId::NIL {
        return Handle::new(AssetId::NIL);
    }
    match server {
        Some(server) => server.load::<Skin2D>(id),
        None => Handle::new(id),
    }
}

pub fn clip_2d_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<AnimationClip2D> {
    if id == AssetId::NIL {
        return Handle::new(AssetId::NIL);
    }
    match server {
        Some(server) => server.load::<AnimationClip2D>(id),
        None => Handle::new(id),
    }
}

pub fn skeleton_from_stored(stored: StoredSkeleton2D) -> Result<Skeleton2D, SkeletonValidationError> {
    Skeleton2D::from_stored(stored)
}

pub fn skeleton_name(skeleton: &Skeleton2D) -> &str {
    skeleton.name()
}

pub fn skeleton_bones(skeleton: &Skeleton2D) -> &[BoneData2D] {
    skeleton.bones()
}

pub fn skeleton_slots(skeleton: &Skeleton2D) -> &[SlotData2D] {
    skeleton.slots()
}

pub fn skeleton_default_skin(skeleton: &Skeleton2D) -> &Skin2D {
    skeleton.default_skin()
}

pub fn bone_pose_2d_to_affine(pose: BonePose2D) -> Affine2 {
    pose.to_affine()
}

pub fn bone_pose_2d_is_finite(pose: BonePose2D) -> bool {
    pose.is_finite()
}

pub fn skeleton_bone_count(skeleton: &Skeleton2D) -> u16 {
    skeleton.bones().len() as u16
}

pub fn skeleton_slot_count(skeleton: &Skeleton2D) -> u16 {
    skeleton.slots().len() as u16
}

pub fn skeleton_bone_index(skeleton: &Skeleton2D, name: &str) -> Option<u16> {
    skeleton.bone_index(name)
}

pub fn skeleton_slot_index(skeleton: &Skeleton2D, name: &str) -> Option<u16> {
    skeleton.slot_index(name)
}

pub fn skeleton_ik_constraint_index(skeleton: &Skeleton2D, name: &str) -> Option<u16> {
    skeleton.ik_constraint_index(name)
}

pub fn skeleton_transform_constraint_index(skeleton: &Skeleton2D, name: &str) -> Option<u16> {
    skeleton.transform_constraint_index(name)
}

pub fn skeleton_path_constraint_index(skeleton: &Skeleton2D, name: &str) -> Option<u16> {
    skeleton.path_constraint_index(name)
}

pub fn skeleton_physics_constraint_index(skeleton: &Skeleton2D, name: &str) -> Option<u16> {
    skeleton.physics_constraint_index(name)
}

pub fn skeleton_named_skin(skeleton: &Skeleton2D, name: &str) -> Option<AssetId> {
    skeleton.named_skin(name)
}

pub fn skeleton_named_clip(skeleton: &Skeleton2D, name: &str) -> Option<AssetId> {
    skeleton.named_clip(name)
}

pub fn skeleton_sprite_dependencies(skeleton: &Skeleton2D) -> &[AssetId] {
    skeleton.sprite_dependencies()
}

pub fn skin_from_stored(
    stored: &StoredSkin2D,
    counts: Option<SkeletonCounts2D>,
) -> Result<Skin2D, SkeletonValidationError> {
    Skin2D::from_stored(stored, counts)
}

pub fn skin_name(skin: &Skin2D) -> &str {
    skin.name()
}

pub fn skin_skeleton_id(skin: &Skin2D) -> AssetId {
    skin.skeleton_id()
}

pub fn skin_entries(skin: &Skin2D) -> &[ResolvedSkinEntry2D] {
    skin.entries()
}

pub fn skin_sprite_dependencies(skin: &Skin2D) -> &[AssetId] {
    skin.sprite_dependencies()
}

pub fn clip_2d_from_stored(stored: StoredAnimationClip2D) -> Result<AnimationClip2D, AnimationClip2DValidationError> {
    AnimationClip2D::from_stored(stored)
}

pub fn clip_2d_name(clip: &AnimationClip2D) -> &str {
    clip.name()
}

pub fn clip_2d_skeleton_id(clip: &AnimationClip2D) -> AssetId {
    clip.skeleton_id()
}

pub fn clip_2d_duration(clip: &AnimationClip2D) -> f32 {
    clip.duration()
}

pub const fn track_mix_blend_from_raw(raw: u8) -> Option<TrackMixBlend> {
    TrackMixBlend::from_raw(raw)
}

#[cfg(feature = "render")]
pub const fn ragdoll_mode_2d_from_raw(raw: u8) -> Option<RagdollMode2D> {
    RagdollMode2D::from_raw(raw)
}

// ---------------------------------------------------------------------------
// Animator2D engine helpers & check_* / apply_*
// ---------------------------------------------------------------------------

#[cfg(feature = "render")]
pub fn animator_2d_new(skeleton: Handle<Skeleton2D>) -> Animator2D {
    Animator2D::new(skeleton)
}

#[cfg(feature = "render")]
pub fn animator_2d_skeleton(animator: &Animator2D) -> &Handle<Skeleton2D> {
    animator.skeleton()
}

#[cfg(feature = "render")]
pub fn animator_2d_set_skeleton(animator: &mut Animator2D, skeleton: Handle<Skeleton2D>) {
    animator.set_skeleton_handle(skeleton);
}

#[cfg(feature = "render")]
pub fn animator_2d_skin(animator: &Animator2D) -> &Handle<Skin2D> {
    animator.skin()
}

#[cfg(feature = "render")]
pub fn animator_2d_set_skin(animator: &mut Animator2D, skin: Handle<Skin2D>) {
    animator.set_skin_handle(skin);
}

#[cfg(feature = "render")]
pub fn animator_2d_runtime_skin(animator: &Animator2D) -> RuntimeSkinHandle2D {
    animator.runtime_skin()
}

#[cfg(feature = "render")]
pub fn animator_2d_set_runtime_skin(animator: &mut Animator2D, runtime_skin: RuntimeSkinHandle2D) {
    animator.set_runtime_skin_handle(runtime_skin);
}

#[cfg(feature = "render")]
pub fn animator_2d_bind_runtime_skin(
    animator: &mut Animator2D,
    binding: Option<(RuntimeSkinHandle2D, Arc<RuntimeSkinPin2D>)>,
) {
    match binding {
        Some((handle, pin)) => animator.set_runtime_skin_binding(handle, Some(pin)),
        None => animator.set_runtime_skin_binding(RuntimeSkinHandle2D::INVALID, None),
    }
}

#[cfg(feature = "render")]
pub fn animator_2d_loop_mode(animator: &Animator2D) -> LoopMode {
    animator.loop_mode()
}

#[cfg(feature = "render")]
pub fn animator_2d_set_loop_mode(animator: &mut Animator2D, mode: LoopMode) {
    animator.set_loop_mode(mode);
}

#[cfg(feature = "render")]
pub fn animator_2d_is_tag_active_named(animator: &Animator2D, name: &str) -> bool {
    animator.is_tag_active_named(name)
}

#[cfg(feature = "render")]
pub fn animator_2d_clip(animator: &Animator2D) -> &Handle<AnimationClip2D> {
    animator.clip()
}

#[cfg(feature = "render")]
pub fn animator_2d_set_clip(animator: &mut Animator2D, clip: Handle<AnimationClip2D>) {
    animator.set_clip_handle(clip);
}

#[cfg(feature = "render")]
pub fn animator_2d_pose(animator: &Animator2D) -> &SkeletonPose2D {
    animator.pose()
}

#[cfg(feature = "render")]
pub fn animator_2d_pose_mut(animator: &mut Animator2D) -> &mut SkeletonPose2D {
    animator.pose_mut()
}

#[cfg(feature = "render")]
pub fn animator_2d_clock_id(animator: &Animator2D) -> ClockId {
    animator.clock_id()
}

#[cfg(feature = "render")]
pub fn animator_2d_issue_playback(animator: &Animator2D) -> PlaybackHandle {
    animator.issue_playback()
}

#[cfg(feature = "render")]
pub fn animator_2d_play_track_owned_as(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    track: usize,
    clip: Handle<AnimationClip2D>,
    options: TrackPlayOptions2D,
) {
    animator.play_track_owned_as(handle, track, clip, options);
}

#[cfg(feature = "render")]
pub fn animator_2d_set_empty_track(
    animator: &mut Animator2D,
    track: usize,
    fade: AnimationFade,
) -> Result<(), TrackMixerError2D> {
    animator.set_empty_track_inner(track, fade).map(|_| ())
}

#[cfg(feature = "render")]
pub fn animator_2d_playbacks(animator: &Animator2D) -> &PlaybackTable {
    animator.playbacks()
}

#[cfg(feature = "render")]
pub fn animator_2d_bone_count(animator: &Animator2D) -> Option<u16> {
    let skeleton = animator.skeleton().get()?;
    Some(skeleton_bone_count(&skeleton))
}

#[cfg(feature = "render")]
pub fn animator_2d_bone_index(animator: &Animator2D, name: &str) -> Option<u16> {
    let skeleton = animator.skeleton().get()?;
    skeleton_bone_index(&skeleton, name)
}

#[cfg(feature = "render")]
pub fn animator_2d_slot_count(animator: &Animator2D) -> Option<u16> {
    let skeleton = animator.skeleton().get()?;
    Some(skeleton_slot_count(&skeleton))
}

#[cfg(feature = "render")]
pub fn animator_2d_slot_index(animator: &Animator2D, name: &str) -> Option<u16> {
    let skeleton = animator.skeleton().get()?;
    skeleton_slot_index(&skeleton, name)
}

#[cfg(feature = "render")]
pub fn animator_2d_bone_local_pose(animator: &Animator2D, bone: BoneIndex) -> Option<BonePose2D> {
    animator.pose().bone_local_pose(bone.value)
}

#[cfg(feature = "render")]
pub fn animator_2d_bone_world_pose(
    animator: &Animator2D,
    bone: BoneIndex,
    entity_world: Option<&WorldTransform2D>,
    entity_local: Option<&Transform2D>,
) -> Option<NodePose2D> {
    animator.compute_bone_world_pose(bone, entity_world, entity_local)
}

#[cfg(feature = "render")]
pub fn animator_2d_sample_point_attachment(
    animator: &Animator2D,
    runtime_skin: Option<&RuntimeSkinData2D>,
    slot: SlotIndex,
    entity_world: Option<&WorldTransform2D>,
    entity_local: Option<&Transform2D>,
) -> Option<NodePose2D> {
    let skeleton = animator.skeleton().get()?;
    let skin = animator.skin().get();
    animator.compute_point_attachment_world_pose(
        &skeleton,
        skin.as_deref(),
        runtime_skin,
        slot,
        entity_world,
        entity_local,
    )
}

#[cfg(feature = "render")]
pub fn animator_2d_hit_test_bounding_box(
    animator: &Animator2D,
    runtime_skin: Option<&RuntimeSkinData2D>,
    world_point: Vec2,
    entity_world: Option<&WorldTransform2D>,
    entity_local: Option<&Transform2D>,
) -> Option<SlotIndex> {
    let skeleton = animator.skeleton().get()?;
    let skin = animator.skin().get();
    animator.hit_test_bounding_box_world(
        &skeleton,
        skin.as_deref(),
        runtime_skin,
        world_point,
        entity_world,
        entity_local,
    )
}

#[cfg(feature = "render")]
pub fn animator_2d_then_track_owned_as(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    predecessor: PlaybackHandle,
    clip: Handle<AnimationClip2D>,
    options: TrackPlayOptions2D,
    delay: f32,
) -> Result<(), Animator2DError> {
    animator.then_track_owned_as(handle, predecessor, clip, options, delay)
}

#[cfg(feature = "render")]
pub fn animator_2d_then_empty_track_as(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    predecessor: PlaybackHandle,
    fade: AnimationFade,
    delay: f32,
) -> Result<(), Animator2DError> {
    animator.then_empty_track_as(handle, predecessor, fade, delay)
}

#[cfg(feature = "render")]
pub fn check_track_play_options(options: TrackPlayOptions) -> Result<TrackPlayOptions2D, Animator2DError> {
    if let Some(fade) = options.fade {
        check_animator_2d_fade(fade)?;
    }
    check_animator_2d_speed_err(options.speed)?;
    check_animator_2d_unit_weight(options.alpha)?;
    check_animator_2d_unit_weight(options.event_threshold)?;
    check_animator_2d_unit_weight(options.attachment_threshold)?;
    check_animator_2d_unit_weight(options.draw_order_threshold)?;
    Ok(options.to_internal())
}

#[cfg(feature = "render")]
pub fn check_animator_2d_unit_weight(value: f32) -> Result<f32, Animator2DError> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(Animator2DError::InvalidAlpha)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_unit_vec2(value: Vec2) -> Result<Vec2, Animator2DError> {
    if value.is_finite() && (0.0..=1.0).contains(&value.x) && (0.0..=1.0).contains(&value.y) {
        Ok(value)
    } else {
        Err(Animator2DError::InvalidAlpha)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_bone_index(bone: BoneIndex) -> Result<BoneIndex, Animator2DError> {
    if usize::from(bone.value) < MAX_BONES_2D {
        Ok(bone)
    } else {
        Err(Animator2DError::IndexOutOfRange)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_slot_index(slot: SlotIndex) -> Result<SlotIndex, Animator2DError> {
    if usize::from(slot.value) < MAX_SLOTS_2D {
        Ok(slot)
    } else {
        Err(Animator2DError::IndexOutOfRange)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_constraint_index(index: u16) -> Result<u16, Animator2DError> {
    if usize::from(index) < MAX_CONSTRAINTS_2D {
        Ok(index)
    } else {
        Err(Animator2DError::IndexOutOfRange)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_bone_pose(pose: BonePose2D) -> Result<BonePose2D, Animator2DError> {
    if pose.is_finite() {
        Ok(pose)
    } else {
        Err(Animator2DError::InvalidParameter)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_ik_params(
    mix: f32,
    softness: f32,
    bend_direction: i8,
) -> Result<(f32, f32, i8), Animator2DError> {
    let mix = check_animator_2d_unit_weight(mix)?;
    if !softness.is_finite() || softness < 0.0 || (bend_direction != -1 && bend_direction != 1) {
        return Err(Animator2DError::InvalidParameter);
    }
    Ok((mix, softness, bend_direction))
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_mix(
    animator: &mut Animator2D,
    from: AssetRef<AnimationClip2D>,
    to: AssetRef<AnimationClip2D>,
    fade: AnimationFade,
) {
    let _ = animator.set_mix(from, to, fade);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_track_alpha(animator: &mut Animator2D, track: usize, alpha: f32) {
    let _ = animator.set_track_alpha(track, alpha);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_track_speed(animator: &mut Animator2D, track: usize, speed: f32) {
    let _ = animator.set_track_speed(track, speed);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_seek_track(animator: &mut Animator2D, track: usize, seconds: f32) {
    let _ = animator.seek_track(track, seconds);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_slot_attachment(animator: &mut Animator2D, slot: SlotIndex, name: Option<&str>) {
    let _ = animator.set_slot_attachment(slot, name);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_bone_local_override(animator: &mut Animator2D, bone: BoneIndex, pose: BonePose2D, alpha: f32) {
    let _ = animator.set_bone_local_override(bone, pose, alpha);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_ik_mix(
    animator: &mut Animator2D,
    constraint: IKConstraintIndex,
    mix: f32,
    softness: f32,
    bend_direction: i8,
) {
    let _ = animator.set_ik_mix(constraint, mix, softness, bend_direction);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_transform_constraint_mix(
    animator: &mut Animator2D,
    constraint: TransformConstraintIndex,
    rotate_mix: f32,
    translate_mix: Vec2,
    scale_mix: Vec2,
    shear_y_mix: f32,
) {
    let _ = animator.set_transform_constraint_mix(constraint, rotate_mix, translate_mix, scale_mix, shear_y_mix);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_path_constraint_position(
    animator: &mut Animator2D,
    constraint: PathConstraintIndex,
    position: f32,
    spacing: f32,
) {
    let _ = animator.set_path_constraint_position(constraint, position, spacing);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_path_constraint_mix(
    animator: &mut Animator2D,
    constraint: PathConstraintIndex,
    rotate_mix: f32,
    translate_mix: Vec2,
) {
    let _ = animator.set_path_constraint_mix(constraint, rotate_mix, translate_mix);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_physics_constraint_mix(
    animator: &mut Animator2D,
    constraint: PhysicsConstraintIndex,
    mix: f32,
) {
    let _ = animator.set_physics_constraint_mix(constraint, mix);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_physics_translate(animator: &mut Animator2D, delta: Vec2) {
    let _ = animator.physics_translate(delta);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_physics_rotate(animator: &mut Animator2D, origin: Vec2, radians: f32) {
    let _ = animator.physics_rotate(origin, radians);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_reset_physics(animator: &mut Animator2D) {
    animator.reset_physics();
}

#[cfg(feature = "render")]
pub fn check_animator_2d_track(track: usize) -> Result<usize, Animator2DError> {
    if track < MAX_TRACKS_2D {
        Ok(track)
    } else {
        Err(Animator2DError::TrackOutOfBounds)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_speed_err(speed: f32) -> Result<f32, Animator2DError> {
    if speed.is_finite() && speed >= 0.0 {
        Ok(speed)
    } else {
        Err(Animator2DError::InvalidSpeed)
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_speed(speed: f32) -> Result<f32, &'static str> {
    if speed.is_finite() && speed >= 0.0 {
        Ok(speed)
    } else {
        Err("2D animation speed must be finite and not negative")
    }
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_speed(animator: &mut Animator2D, speed: f32) {
    animator.set_speed(speed);
}

#[cfg(feature = "render")]
pub fn check_animator_2d_fade(fade: AnimationFade) -> Result<AnimationFade, Animator2DError> {
    if !fade.seconds.is_finite() || fade.seconds < 0.0 {
        return Err(Animator2DError::InvalidFade);
    }
    Ok(fade)
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_auto_play(animator: &mut Animator2D, auto_play: bool) {
    animator.set_auto_play(auto_play);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_update_mode(animator: &mut Animator2D, mode: AnimationUpdateMode) {
    animator.set_update_mode(mode);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_clock(animator: &mut Animator2D, clock: ClockId) {
    animator.set_clock_id(clock);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_flip_x(animator: &mut Animator2D, flip_x: bool) {
    animator.set_flip_x(flip_x);
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_flip_y(animator: &mut Animator2D, flip_y: bool) {
    animator.set_flip_y(flip_y);
}

// ---------------------------------------------------------------------------
// Ragdoll2D check_* / apply_* / state
// ---------------------------------------------------------------------------

#[cfg(feature = "render")]
pub fn check_ragdoll_2d_animator(
    animator: Option<&Animator2D>,
    require_fixed: bool,
) -> Result<(), RagdollTransitionError> {
    let animator = animator.ok_or(RagdollTransitionError::MissingAnimator)?;
    if require_fixed && animator.update_mode() != AnimationUpdateMode::Fixed {
        return Err(RagdollTransitionError::UpdateMode);
    }
    Ok(())
}

#[cfg(feature = "render")]
pub fn check_ragdoll_2d_transition(
    animator: Option<&Animator2D>,
    mapping: Option<&RagdollMapping2D>,
    seconds: f32,
) -> Result<f32, RagdollTransitionError> {
    check_ragdoll_2d_animator(animator, true)?;
    if mapping.is_none() {
        return Err(RagdollTransitionError::MissingMapping);
    }
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(RagdollTransitionError::Duration);
    }
    Ok(seconds)
}

#[cfg(feature = "render")]
pub fn apply_ragdoll_2d_transition(mapping: &mut RagdollMapping2D, simulate: bool, seconds: f32) {
    if simulate {
        let _ = mapping.enter_ragdoll(seconds);
    } else {
        let _ = mapping.recover_to_animated(seconds);
    }
}

#[cfg(feature = "render")]
pub fn ragdoll_2d_state(mapping: Option<&RagdollMapping2D>) -> Option<RagdollState> {
    mapping.map(RagdollMapping2D::state)
}

#[cfg(feature = "render")]
pub fn ragdoll_mapping_2d_validate(mapping: &RagdollMapping2D, skeleton: &Skeleton2D) -> Result<(), RagdollError2D> {
    mapping.validate(skeleton)
}

// ---------------------------------------------------------------------------
// SkeletonRenderer check_* / apply_*
// ---------------------------------------------------------------------------

#[cfg(feature = "render")]
pub fn check_unit_color(color: Color) -> Result<Color, SkeletonRendererError> {
    let channels = [color.r, color.g, color.b, color.a];
    if channels.into_iter().any(|c| !c.is_finite()) {
        return Err(SkeletonRendererError::NonFiniteColor);
    }
    if channels.into_iter().any(|c| !(0.0..=1.0).contains(&c)) {
        return Err(SkeletonRendererError::ColorOutOfRange);
    }
    Ok(color)
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_color(renderer: &mut SkeletonRenderer, color: Color) {
    let _ = renderer.set_color(color);
}

#[cfg(feature = "render")]
pub fn check_optional_unit_color(color: Option<Color>) -> Result<Option<Color>, SkeletonRendererError> {
    if let Some(c) = color {
        check_unit_color(c)?;
    }
    Ok(color)
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_dark_color(renderer: &mut SkeletonRenderer, dark_color: Option<Color>) {
    let _ = renderer.set_dark_color(dark_color);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_fill(renderer: &mut SkeletonRenderer, fill: Color) {
    let _ = renderer.set_fill(fill);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_sort_layer(renderer: &mut SkeletonRenderer, layer: SortLayer) {
    renderer.set_sort_layer(layer);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_sort_order(renderer: &mut SkeletonRenderer, order: SortOrder) {
    renderer.set_sort_order(order);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_visible(renderer: &mut SkeletonRenderer, visible: bool) {
    renderer.set_visible(visible);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_premultiplied_alpha(renderer: &mut SkeletonRenderer, premultiplied: bool) {
    renderer.set_premultiplied_alpha(premultiplied);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_texture_override(renderer: &mut SkeletonRenderer, texture: TextureRef) {
    renderer.set_texture_override(texture);
}

#[cfg(feature = "render")]
pub fn check_skeleton_renderer_slot_tint(
    slot: u16,
    override_tint: SlotTintOverride2D,
) -> Result<(u16, SlotTintOverride2D), SkeletonRendererError> {
    if usize::from(slot) >= MAX_SLOTS_2D {
        return Err(SkeletonRendererError::SlotIndexOutOfRange(slot));
    }
    check_unit_color(override_tint.color)?;
    if let Some(dark) = override_tint.dark_color {
        check_unit_color(dark)?;
    }
    Ok((slot, override_tint))
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_slot_tint(
    renderer: &mut SkeletonRenderer,
    (slot, override_tint): (u16, SlotTintOverride2D),
) {
    let _ = renderer.set_slot_tint_override(slot, override_tint);
}

#[cfg(feature = "render")]
pub fn check_skeleton_renderer_separator_slots(mut slots: Vec<u16>) -> Result<Vec<u16>, SkeletonRendererError> {
    if let Some(&bad) = slots.iter().find(|&&s| usize::from(s) >= MAX_SLOTS_2D) {
        return Err(SkeletonRendererError::SlotIndexOutOfRange(bad));
    }
    slots.sort_unstable();
    slots.dedup();
    if slots.len() > MAX_SEPARATOR_SLOTS_2D {
        return Err(SkeletonRendererError::TooManySeparatorSlots(slots.len()));
    }
    Ok(slots)
}

#[cfg(feature = "render")]
pub fn apply_skeleton_renderer_separator_slots(renderer: &mut SkeletonRenderer, slots: Vec<u16>) {
    let _ = renderer.set_separator_slots(slots);
}

// ---------------------------------------------------------------------------
// SkeletonShadowCaster / SocketAttachment2D / TransformAnimationTarget2D /
// SkeletonCollider / RagdollMapping2D check_* & apply_*
// ---------------------------------------------------------------------------

#[cfg(feature = "render")]
pub fn apply_skeleton_shadow_caster_source_slot(caster: &mut SkeletonShadowCaster, slot: Option<&str>) {
    caster.set_source_slot(slot);
}

#[cfg(feature = "render")]
pub fn check_finite_vec2(value: Vec2) -> Result<Vec2, &'static str> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err("2D vector components must be finite")
    }
}

#[cfg(feature = "render")]
pub fn check_finite_f32(value: f32) -> Result<f32, &'static str> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err("scalar value must be finite")
    }
}

#[cfg(feature = "render")]
pub fn check_non_negative_finite_f32(value: f32) -> Result<f32, &'static str> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err("duration must be finite and not negative")
    }
}

#[cfg(feature = "render")]
pub fn check_node_pose_2d(pose: NodePose2D) -> Result<NodePose2D, &'static str> {
    if pose.position.is_finite() && pose.rotation.is_finite() && pose.scale.is_finite() {
        Ok(pose)
    } else {
        Err("2D offset pose components must be finite")
    }
}

#[cfg(feature = "render")]
pub fn apply_socket_attachment_2d_source(socket: &mut SocketAttachment2D, source: Option<Entity>) {
    socket.set_source(source);
}

#[cfg(feature = "render")]
pub fn apply_socket_attachment_2d_bone_name(socket: &mut SocketAttachment2D, name: String) {
    socket.set_bone_name(name);
}

#[cfg(feature = "render")]
pub fn apply_socket_attachment_2d_slot_name(socket: &mut SocketAttachment2D, name: String) {
    socket.set_slot_name(name);
}

#[cfg(feature = "render")]
pub fn apply_socket_attachment_2d_offset_position(socket: &mut SocketAttachment2D, position: Vec2) {
    socket.set_offset_position(position);
}

#[cfg(feature = "render")]
pub fn apply_socket_attachment_2d_offset_rotation(socket: &mut SocketAttachment2D, rotation: f32) {
    socket.set_offset_rotation(rotation);
}

#[cfg(feature = "render")]
pub fn apply_socket_attachment_2d_offset_scale(socket: &mut SocketAttachment2D, scale: Vec2) {
    socket.set_offset_scale(scale);
}

#[cfg(feature = "render")]
pub fn apply_socket_attachment_2d_local_offset(socket: &mut SocketAttachment2D, offset: NodePose2D) {
    socket.set_local_offset(offset);
}

#[cfg(feature = "render")]
pub fn apply_transform_animation_target_2d_bone_index(target: &mut TransformAnimationTarget2D, bone_index: u16) {
    target.set_bone_index(bone_index);
}

#[cfg(feature = "render")]
pub fn apply_transform_animation_target_2d_import_scale(target: &mut TransformAnimationTarget2D, import_scale: f32) {
    target.set_import_scale(import_scale);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_collider_source(collider: &mut SkeletonCollider, source: Option<Entity>) {
    collider.set_source(source);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_collider_slot_name(collider: &mut SkeletonCollider, name: String) {
    collider.set_slot_name(name);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_collider_attachment_override(collider: &mut SkeletonCollider, name: String) {
    collider.set_attachment_override(name);
}

#[cfg(feature = "render")]
pub fn apply_skeleton_collider_is_trigger(collider: &mut SkeletonCollider, is_trigger: bool) {
    collider.set_is_trigger(is_trigger);
}

#[cfg(feature = "render")]
pub fn apply_ragdoll_mapping_2d_mode(mapping: &mut RagdollMapping2D, mode: RagdollMode2D) {
    mapping.set_mode(mode);
}

#[cfg(feature = "render")]
pub fn apply_ragdoll_mapping_2d_blend_duration(mapping: &mut RagdollMapping2D, seconds: f32) {
    mapping.set_blend_duration(seconds);
}

#[cfg(feature = "render")]
pub fn apply_ragdoll_mapping_2d_recovery_root_bone(mapping: &mut RagdollMapping2D, name: String) {
    mapping.set_recovery_root_bone(name);
}

#[cfg(feature = "render")]
pub fn apply_ragdoll_mapping_2d_bones(mapping: &mut RagdollMapping2D, bones: Vec<RagdollBoneEntry2D>) {
    mapping.set_bones(bones);
}

#[cfg(feature = "render")]
pub fn check_ragdoll_bone_weight(weight: f32) -> Result<f32, &'static str> {
    if weight.is_finite() && (0.0..=1.0).contains(&weight) {
        Ok(weight)
    } else {
        Err("ragdoll physics weight must be finite in 0.0..=1.0")
    }
}
