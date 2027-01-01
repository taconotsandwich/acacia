//! Script-context accessors and world-reaching calls for 2D skeletal animation
//! components (`Animator2D`, `SkeletonRenderer`, `SkeletonShadowCaster`,
//! `SocketAttachment2D`, `TransformAnimationTarget2D`, `SkeletonCollider`,
//! `RagdollMapping2D`).
//!
//! Every asset reference is resolved through the host's asset table
//! (`Assets::load` + `acacia_script_host::engine::store_loader_handle`)
//! so plugin dylibs never read or drop host-allocated loader payloads directly.

use acacia_animation_core::{
    AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints, AnimationFade, AnimationPlayError, BoneIndex,
    GraphInstanceError, MontageSectionError, SlotReplacement,
};
#[cfg(feature = "physics-2d")]
use acacia_animation_core::{RagdollState, RagdollTransitionError};
use acacia_core::engine::ToGlam;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
use acacia_core::{AssetId, AssetRef, Entity, NodePose2D, Vector2};
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_loader::Handle;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::{AssetHandle, Assets, ScriptCtx};
use acacia_script_host::registry::records::{
    CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_RESOURCE_READ, LayoutClaim,
};

use crate::engine;
use crate::graph::AnimationGraph2D;
use crate::montage::Montage2D;
use crate::physics_sync::{RagdollMapping2D, SkeletonCollider};
use crate::renderer::{SkeletonRenderer, SkeletonShadowCaster};
use crate::skeletal_animator::{Animator2D, Animator2DError, CHECKPOINT_DOMAIN_2D};
use crate::skeleton::{BonePose2D, RuntimeSkin2D, RuntimeSkinTable2D, Skeleton2D, Skin2D, SlotIndex};
use crate::sockets::SocketAttachment2D;
use crate::tracks::{AnimationClip2D, TrackMixBlend, TrackPlayOptions};
use crate::transform_target::TransformAnimationTarget2D;

impl CallAccess for Animator2D {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<Animator2D>("Animator2D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<Transform2D>("Transform2D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<WorldTransform2D>("WorldTransform2D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<AnimationCheckpoints>("AnimationCheckpoints", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<RuntimeSkinTable2D>("RuntimeSkinTable2D", CLAIM_AXIS_RESOURCE_READ),
        #[cfg(feature = "physics-2d")]
        layout_claim::<RagdollMapping2D>("RagdollMapping2D", CLAIM_AXIS_COMPONENT_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<Animator2D>("Animator2D", CLAIM_AXIS_COMPONENT_WRITE),
        #[cfg(feature = "physics-2d")]
        layout_claim::<RagdollMapping2D>("RagdollMapping2D", CLAIM_AXIS_COMPONENT_WRITE),
    ];
}

impl Animator2D {
    /// The animator on `entity`, or `None` when the node is dead or has none.
    pub fn of<'a>(ctx: &'a mut ScriptCtx<'_>, entity: Entity) -> Option<&'a mut Self> {
        ctx.get_on_mut::<Self>(entity)
    }

    /// Bind `skeleton` to the animator of `entity`, resetting runtime pose and
    /// track buffers when the skeleton asset id changes.
    pub fn set_skeleton(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        skeleton: AssetRef<Skeleton2D>,
    ) -> Result<(), Animator2DError> {
        if skeleton.is_nil() {
            return Err(Animator2DError::EmptyAsset);
        }
        let handle = Assets::load(ctx, skeleton).map_err(|_| Animator2DError::UnresolvedAsset)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(Animator2DError::MissingAnimator)?;
        if animator.skeleton.id() != skeleton.id() {
            animator.reset_for_skeleton_change();
        }
        acacia_script_host::engine::store_loader_handle(&handle, &mut animator.skeleton)
            .map_err(|_| Animator2DError::UnresolvedAsset)
    }

    /// Bind `skin` to the animator of `entity`, or clear the active skin when
    /// `None` or nil.
    pub fn set_skin(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        skin: Option<AssetRef<Skin2D>>,
    ) -> Result<(), Animator2DError> {
        let resolved = match skin {
            Some(skin) if !skin.is_nil() => Some((
                skin.id(),
                Assets::load(ctx, skin).map_err(|_| Animator2DError::UnresolvedAsset)?,
            )),
            _ => None,
        };
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(Animator2DError::MissingAnimator)?;
        match resolved {
            Some((id, handle)) => {
                if animator.skin.id() != id {
                    animator.bound_skin_ptr = 0;
                    animator.pose_dirty = true;
                }
                acacia_script_host::engine::store_loader_handle(&handle, &mut animator.skin)
                    .map_err(|_| Animator2DError::UnresolvedAsset)
            }
            None => {
                animator.set_skin_handle(Handle::new(AssetId::NIL));
                Ok(())
            }
        }
    }

    /// Bind the runtime composite `skin` to the animator of `entity`, or clear
    /// only the runtime skin when `None`.
    ///
    /// A skin made in another world fails with
    /// [`Animator2DError::InvalidRuntimeSkin`] and the animator keeps the skin
    /// it had.
    pub fn set_runtime_skin(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        skin: Option<&RuntimeSkin2D>,
    ) -> Result<(), Animator2DError> {
        let binding = match skin {
            Some(skin) => Some(
                ctx.resource::<RuntimeSkinTable2D>()
                    .and_then(|table| skin.pin_binding(&table))
                    .ok_or(Animator2DError::InvalidRuntimeSkin)?,
            ),
            None => None,
        };
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(Animator2DError::MissingAnimator)?;
        engine::animator_2d_bind_runtime_skin(animator, binding);
        Ok(())
    }

    /// Bind the default auto-play `clip` on the animator of `entity`, or clear
    /// it when `None` or nil.
    pub fn set_clip(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        clip: Option<AssetRef<AnimationClip2D>>,
    ) -> Result<(), Animator2DError> {
        let resolved = match clip {
            Some(clip) if !clip.is_nil() => Some((
                clip.id(),
                Assets::load(ctx, clip).map_err(|_| Animator2DError::UnresolvedAsset)?,
            )),
            _ => None,
        };
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(Animator2DError::MissingAnimator)?;
        match resolved {
            Some((id, handle)) => {
                if animator.clip.id() != id {
                    animator.initial_clip_started = false;
                    animator.pose_dirty = true;
                }
                acacia_script_host::engine::store_loader_handle(&handle, &mut animator.clip)
                    .map_err(|_| Animator2DError::UnresolvedAsset)
            }
            None => {
                animator.set_clip_handle(Handle::new(AssetId::NIL));
                Ok(())
            }
        }
    }

    /// Play `clip` on `track` of `entity`'s animator and return its owned
    /// [`PlaybackHandle`]. `fade` is that of [`TrackPlayOptions::fade`].
    #[allow(clippy::too_many_arguments)]
    pub fn play_track(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        track: usize,
        clip: AssetRef<AnimationClip2D>,
        looped: bool,
        mix_blend: TrackMixBlend,
        speed: f32,
        fade: Option<AnimationFade>,
        owner: PlaybackOwner,
    ) -> Result<PlaybackHandle, Animator2DError> {
        let options = TrackPlayOptions {
            looped,
            fade,
            mix_blend,
            speed,
            owner,
            ..TrackPlayOptions::default()
        };
        Self::play_track_with_options(ctx, entity, track, clip, options)
    }

    /// Play `clip` on `track` of `entity`'s animator using full
    /// [`TrackPlayOptions`].
    pub fn play_track_with_options(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        track: usize,
        clip: AssetRef<AnimationClip2D>,
        options: TrackPlayOptions,
    ) -> Result<PlaybackHandle, Animator2DError> {
        if clip.is_nil() {
            return Err(Animator2DError::EmptyAsset);
        }
        engine::check_animator_2d_track(track)?;
        let internal = engine::check_track_play_options(options)?;
        let clip_asset = Assets::load(ctx, clip).map_err(|_| Animator2DError::UnresolvedAsset)?;
        let mut loader_handle = Handle::new(AssetId::NIL);
        acacia_script_host::engine::store_loader_handle(&clip_asset, &mut loader_handle)
            .map_err(|_| Animator2DError::UnresolvedAsset)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(Animator2DError::MissingAnimator)?;
        Ok(animator.play_track_owned(track, loader_handle, internal))
    }

    /// Chain `clip` onto the track holding `predecessor` with full
    /// [`TrackPlayOptions`] and optional `delay` in seconds.
    pub fn then_track(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        predecessor: PlaybackHandle,
        clip: AssetRef<AnimationClip2D>,
        options: TrackPlayOptions,
        delay: f32,
    ) -> Result<PlaybackHandle, Animator2DError> {
        if clip.is_nil() {
            return Err(Animator2DError::EmptyAsset);
        }
        if !delay.is_finite() || delay < 0.0 {
            return Err(Animator2DError::InvalidParameter);
        }
        let internal = engine::check_track_play_options(options)?;
        let clip_asset = Assets::load(ctx, clip).map_err(|_| Animator2DError::UnresolvedAsset)?;
        let mut loader_handle = Handle::new(AssetId::NIL);
        acacia_script_host::engine::store_loader_handle(&clip_asset, &mut loader_handle)
            .map_err(|_| Animator2DError::UnresolvedAsset)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(Animator2DError::MissingAnimator)?;
        let handle = animator.issue_playback();
        animator.then_track_owned_as(handle, predecessor, loader_handle, internal, delay)?;
        Ok(handle)
    }

    /// Crossfade `track` on `entity`'s animator out to the setup pose over `fade`.
    pub fn set_empty_track(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        track: usize,
        fade: AnimationFade,
    ) -> Result<(), Animator2DError> {
        engine::check_animator_2d_track(track)?;
        let fade = engine::check_animator_2d_fade(fade)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(Animator2DError::MissingAnimator)?;
        animator
            .set_empty_track_inner(track, fade)
            .map(|_| ())
            .map_err(|_| Animator2DError::InvalidFade)
    }

    /// Bind `graph` to the animator of `entity` and reset its runtime graph state.
    pub fn set_graph_instance(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        graph: AssetRef<AnimationGraph2D>,
    ) -> Result<(), GraphInstanceError> {
        if graph.is_nil() {
            return Err(GraphInstanceError::EmptyGraph);
        }
        let graph = Assets::load(ctx, graph).map_err(|_| GraphInstanceError::UnresolvedGraph)?;
        let animator = ctx
            .get_on_mut::<Self>(entity)
            .ok_or(GraphInstanceError::MissingAnimator)?;
        animator.reset_graph_state();
        acacia_script_host::engine::store_loader_handle(&graph, &mut animator.graph_instance.graph)
            .map_err(|_| GraphInstanceError::UnresolvedGraph)
    }

    /// Play `montage` on its declared slot using explicit replacement and exit
    /// policy. Nothing plays when it fails: `speed` is not finite or the montage
    /// is not loaded.
    pub fn play_montage(
        &mut self,
        montage: &AssetHandle<Montage2D>,
        replacement: SlotReplacement,
        speed: f32,
        owner: PlaybackOwner,
        on_owner_exit: PlaybackStop,
    ) -> Result<PlaybackHandle, AnimationPlayError> {
        let options = engine::check_play_montage_2d(speed, owner, replacement, on_owner_exit)?;
        let id = montage.asset_ref().id();
        montage
            .asset(|loaded| engine::animator_2d_play_montage(self, loaded, id, options))
            .map_err(|_| AnimationPlayError::MontageNotLoaded)
    }

    /// Play `montage` on its declared slot under the interruption policy authored on it.
    pub fn play_montage_authored(
        &mut self,
        montage: &AssetHandle<Montage2D>,
        speed: f32,
        owner: PlaybackOwner,
    ) -> Result<PlaybackHandle, AnimationPlayError> {
        let id = montage.asset_ref().id();
        montage
            .asset(|loaded| {
                let options = engine::check_play_montage_2d_authored(loaded, speed, owner)?;
                Ok(engine::animator_2d_play_montage(self, loaded, id, options))
            })
            .unwrap_or(Err(AnimationPlayError::MontageNotLoaded))
    }

    /// Jump the active montage playback `handle` on `entity` to `section`.
    pub fn jump_to_montage_section(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        handle: PlaybackHandle,
        section: &str,
    ) -> Result<(), MontageSectionError> {
        let montage_id = ctx
            .get_on::<Self>(entity)
            .and_then(|animator| engine::animator_2d_active_montage_id(&animator, handle))
            .ok_or(MontageSectionError::NotActive)?;
        let montage =
            Assets::load(ctx, AssetRef::<Montage2D>::new(montage_id)).map_err(|_| MontageSectionError::NotActive)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(MontageSectionError::NotActive)?;
        montage
            .asset(|loaded| engine::animator_2d_jump_to_montage_section(animator, handle, loaded, section))
            .unwrap_or(Err(MontageSectionError::NotActive))
    }

    /// Queue a checkpoint of the animator of `entity`, captured at the end of
    /// this update; poll [`AnimationCheckpoint::is_ready`] for it.
    pub fn capture_checkpoint(
        ctx: &ScriptCtx<'_>,
        entity: Entity,
    ) -> Result<AnimationCheckpoint, AnimationCheckpointError> {
        if ctx.get_on::<Self>(entity).is_none() {
            return Err(AnimationCheckpointError::MissingAnimator);
        }
        let checkpoints = ctx
            .resource::<AnimationCheckpoints>()
            .ok_or(AnimationCheckpointError::NoCheckpointStore)?;
        Ok(acacia_animation_core::engine::checkpoints::request_domain(
            &checkpoints,
            entity,
            CHECKPOINT_DOMAIN_2D,
        ))
    }

    /// How many bones the skeleton of `entity` has, or `None` when the node has
    /// no [`Animator2D`] or its skeleton is not loaded.
    pub fn bone_count(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<u16> {
        bound_skeleton(ctx, entity)?.asset(Skeleton2D::bone_count).ok()
    }

    /// The bone named `name` in the skeleton of `entity`, or `None` when absent
    /// or not loaded.
    pub fn get_bone_index(ctx: &ScriptCtx<'_>, entity: Entity, name: &str) -> Option<BoneIndex> {
        bound_skeleton(ctx, entity)?
            .asset(|skeleton| skeleton.get_bone_index(name))
            .ok()?
    }

    /// How many slots the skeleton of `entity` has, or `None` when the node has
    /// no [`Animator2D`] or its skeleton is not loaded.
    pub fn slot_count(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<u16> {
        bound_skeleton(ctx, entity)?.asset(Skeleton2D::slot_count).ok()
    }

    /// The slot named `name` in the skeleton of `entity`, or `None` when absent
    /// or not loaded.
    pub fn get_slot_index(ctx: &ScriptCtx<'_>, entity: Entity, name: &str) -> Option<SlotIndex> {
        bound_skeleton(ctx, entity)?
            .asset(|skeleton| skeleton.get_slot_index(name))
            .ok()?
    }

    /// Current evaluated local pose of `bone` on `entity`'s animator.
    pub fn get_bone_local_pose(ctx: &ScriptCtx<'_>, entity: Entity, bone: BoneIndex) -> Option<BonePose2D> {
        ctx.get_on::<Self>(entity)?.pose().bone_local_pose(bone.value)
    }

    /// Current evaluated world-space pose of `bone` on `entity`'s animator.
    pub fn get_bone_world_pose(ctx: &ScriptCtx<'_>, entity: Entity, bone: BoneIndex) -> Option<NodePose2D> {
        let animator = ctx.get_on::<Self>(entity)?;
        let world = ctx.get_on::<WorldTransform2D>(entity);
        let local = ctx.get_on::<Transform2D>(entity);
        animator.compute_bone_world_pose(bone, world.as_deref(), local.as_deref())
    }

    /// Samples the active `Point` attachment on `slot` in world space.
    pub fn sample_point_attachment(ctx: &ScriptCtx<'_>, entity: Entity, slot: SlotIndex) -> Option<NodePose2D> {
        let skel_asset = bound_skeleton(ctx, entity)?;
        let skin_asset = bound_skin(ctx, entity);
        let animator = ctx.get_on::<Self>(entity)?;
        let runtime_skin = ctx
            .resource::<RuntimeSkinTable2D>()
            .and_then(|table| table.get(animator.runtime_skin()));
        let world = ctx.get_on::<WorldTransform2D>(entity);
        let local = ctx.get_on::<Transform2D>(entity);
        skel_asset
            .asset(|skeleton| match &skin_asset {
                Some(skin_h) => skin_h
                    .asset(|skin| {
                        animator.compute_point_attachment_world_pose(
                            skeleton,
                            Some(skin),
                            runtime_skin.as_deref(),
                            slot,
                            world.as_deref(),
                            local.as_deref(),
                        )
                    })
                    .ok()
                    .flatten(),
                None => animator.compute_point_attachment_world_pose(
                    skeleton,
                    None,
                    runtime_skin.as_deref(),
                    slot,
                    world.as_deref(),
                    local.as_deref(),
                ),
            })
            .ok()
            .flatten()
    }

    /// Tests `world_point` against active `BoundingBox` attachments in reverse
    /// draw order, returning the topmost hit [`SlotIndex`].
    pub fn hit_test_bounding_box(ctx: &ScriptCtx<'_>, entity: Entity, world_point: Vector2) -> Option<SlotIndex> {
        let skel_asset = bound_skeleton(ctx, entity)?;
        let skin_asset = bound_skin(ctx, entity);
        let animator = ctx.get_on::<Self>(entity)?;
        let runtime_skin = ctx
            .resource::<RuntimeSkinTable2D>()
            .and_then(|table| table.get(animator.runtime_skin()));
        let world = ctx.get_on::<WorldTransform2D>(entity);
        let local = ctx.get_on::<Transform2D>(entity);
        skel_asset
            .asset(|skeleton| match &skin_asset {
                Some(skin_h) => skin_h
                    .asset(|skin| {
                        animator.hit_test_bounding_box_world(
                            skeleton,
                            Some(skin),
                            runtime_skin.as_deref(),
                            world_point.to_glam(),
                            world.as_deref(),
                            local.as_deref(),
                        )
                    })
                    .ok()
                    .flatten(),
                None => animator.hit_test_bounding_box_world(
                    skeleton,
                    None,
                    runtime_skin.as_deref(),
                    world_point.to_glam(),
                    world.as_deref(),
                    local.as_deref(),
                ),
            })
            .ok()
            .flatten()
    }
}

#[cfg(feature = "physics-2d")]
impl Animator2D {
    /// Where the 2D ragdoll of `entity` is between animation and simulation, or
    /// `None` when the node has no [`RagdollMapping2D`].
    pub fn get_ragdoll_state(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<RagdollState> {
        engine::ragdoll_2d_state(ctx.get_on::<RagdollMapping2D>(entity).as_deref())
    }

    /// Hand the ragdoll bodies of `entity` the animated pose and blend to
    /// simulation over `blend_seconds` of fixed ticks.
    pub fn enter_ragdoll(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        blend_seconds: f32,
    ) -> Result<(), RagdollTransitionError> {
        transition_ragdoll_2d(ctx, entity, true, blend_seconds)
    }

    /// Blend `entity` back to its animated pose over `blend_seconds`.
    pub fn recover_from_ragdoll(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        blend_seconds: f32,
    ) -> Result<(), RagdollTransitionError> {
        transition_ragdoll_2d(ctx, entity, false, blend_seconds)
    }
}

fn bound_skeleton(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<AssetHandle<Skeleton2D>> {
    let id = ctx.get_on::<Animator2D>(entity)?.skeleton.id();
    if id == AssetId::NIL {
        return None;
    }
    Assets::load(ctx, AssetRef::new(id)).ok()
}

fn bound_skin(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<AssetHandle<Skin2D>> {
    let id = ctx.get_on::<Animator2D>(entity)?.skin.id();
    if id == AssetId::NIL {
        return None;
    }
    Assets::load(ctx, AssetRef::new(id)).ok()
}

#[cfg(feature = "physics-2d")]
fn transition_ragdoll_2d(
    ctx: &mut ScriptCtx<'_>,
    entity: Entity,
    simulate: bool,
    seconds: f32,
) -> Result<(), RagdollTransitionError> {
    let seconds = engine::check_ragdoll_2d_transition(
        ctx.get_on::<Animator2D>(entity).as_deref(),
        ctx.get_on::<RagdollMapping2D>(entity).as_deref(),
        seconds,
    )?;
    if let Some(mapping) = ctx.get_on_mut::<RagdollMapping2D>(entity) {
        engine::apply_ragdoll_2d_transition(mapping, simulate, seconds);
    }
    Ok(())
}

macro_rules! impl_component_call_access {
    ($ty:ty, $name:literal) => {
        impl CallAccess for $ty {
            const READ: &'static [LayoutClaim] = &[layout_claim::<$ty>($name, CLAIM_AXIS_COMPONENT_READ)];
            const WRITE: &'static [LayoutClaim] = &[layout_claim::<$ty>($name, CLAIM_AXIS_COMPONENT_WRITE)];
        }

        impl $ty {
            /// The component on `entity`, or `None` when the node is dead or has none.
            pub fn of<'a>(ctx: &'a mut ScriptCtx<'_>, entity: Entity) -> Option<&'a mut Self> {
                ctx.get_on_mut::<Self>(entity)
            }
        }
    };
}

impl_component_call_access!(SkeletonRenderer, "SkeletonRenderer");
impl_component_call_access!(SkeletonShadowCaster, "SkeletonShadowCaster");
impl_component_call_access!(SocketAttachment2D, "SocketAttachment2D");
impl_component_call_access!(TransformAnimationTarget2D, "TransformAnimationTarget2D");
impl_component_call_access!(SkeletonCollider, "SkeletonCollider");
impl_component_call_access!(RagdollMapping2D, "RagdollMapping2D");
