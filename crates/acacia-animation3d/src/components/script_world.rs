//! The `Animator3D` calls of a Rust script that reach past the animator: to
//! the skeleton, root motion, checkpoints or ragdoll of its node, or to a graph
//! or montage asset.
//! Each runs the engine code the C ABI export behind its C# twin runs, and
//! reaches the world only through the script context and asset handles.
//!
//! A declared script declares `call_read(Animator3D)` to call the functions
//! that take `&ScriptCtx`, and `call_write(Animator3D)` to call those that
//! take `&mut ScriptCtx` too: [`CallAccess`] says what they reach. The reads
//! reach the [`Animator3D`], [`RootMotionDelta`] and [`SkeletonRef`] of a
//! node, and [`AnimationCheckpoints`] for a checkpoint; the writes reach the
//! [`Animator3D`]. With `physics`, the ragdoll calls read and write the
//! node's [`RagdollControl`](crate::ragdoll::RagdollControl) too. Assets are
//! reached through handles, which take no declaration.

use acacia_core::engine::ToScript;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
use acacia_core::{AssetRef, Entity, Quaternion, Vector3};
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::{AssetHandle, Assets, ScriptCtx};
use acacia_script_host::registry::records::{
    CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_RESOURCE_READ, LayoutClaim,
};

use super::{Animator3D, SkeletonRef};
use crate::engine;
use crate::graph::node::AnimationGraph3D;
use crate::montage::Montage3D;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::Skeleton3D;
use acacia_animation_core::{
    AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints, AnimationPlayError, BoneIndex,
    GraphInstanceError, MontageSectionError, SlotReplacement,
};
#[cfg(feature = "physics")]
use acacia_animation_core::{RagdollState, RagdollTransitionError};

impl CallAccess for Animator3D {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<Animator3D>("Animator3D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<RootMotionDelta>("RootMotionDelta", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<SkeletonRef>("SkeletonRef", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<AnimationCheckpoints>("AnimationCheckpoints", CLAIM_AXIS_RESOURCE_READ),
        #[cfg(feature = "physics")]
        layout_claim::<crate::ragdoll::RagdollMapping3D>("RagdollMapping3D", CLAIM_AXIS_COMPONENT_READ),
        #[cfg(feature = "physics")]
        layout_claim::<crate::ragdoll::RagdollControl>("RagdollControl", CLAIM_AXIS_COMPONENT_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<Animator3D>("Animator3D", CLAIM_AXIS_COMPONENT_WRITE),
        #[cfg(feature = "physics")]
        layout_claim::<crate::ragdoll::RagdollControl>("RagdollControl", CLAIM_AXIS_COMPONENT_WRITE),
    ];
}

impl Animator3D {
    /// The animator on `entity`, or `None` when the node is dead or has none.
    pub fn of<'a>(ctx: &'a mut ScriptCtx<'_>, entity: Entity) -> Option<&'a mut Self> {
        ctx.get_on_mut::<Self>(entity)
    }

    /// Bind `graph` to the animator of `entity` and reset its runtime graph
    /// state, so the graph starts from its defaults. The graph is resolved
    /// through the host's asset table and need not be loaded first.
    pub fn set_graph_instance(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        graph: AssetRef<AnimationGraph3D>,
    ) -> Result<(), GraphInstanceError> {
        if graph.is_nil() {
            return Err(GraphInstanceError::EmptyGraph);
        }
        let graph = Assets::load(ctx, graph).map_err(|_| GraphInstanceError::UnresolvedGraph)?;
        let animator = ctx
            .get_on_mut::<Self>(entity)
            .ok_or(GraphInstanceError::MissingAnimator)?;
        // The reset drops the graph payload the animator last synced to while
        // the bound loader handle still holds it, so the payload is never
        // freed in a plugin image.
        animator.reset_graph_state();
        acacia_script_host::engine::store_loader_handle(&graph, &mut animator.graph_instance.graph)
            .map_err(|_| GraphInstanceError::UnresolvedGraph)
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
            engine::checkpoints::CHECKPOINT_DOMAIN_3D,
        ))
    }

    /// How far root motion moved `entity` this frame: zero when the node has
    /// no [`RootMotionDelta`], `None` when it is dead.
    pub fn delta_position(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<Vector3> {
        root_motion(ctx, entity).map(|delta| delta.translation).to_script()
    }

    /// How far root motion turned `entity` this frame: no turn when the node
    /// has no [`RootMotionDelta`], `None` when it is dead.
    pub fn delta_rotation(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<Quaternion> {
        root_motion(ctx, entity).map(|delta| delta.rotation).to_script()
    }

    /// How many bones the skeleton of `entity` has, or `None` when the node
    /// has no [`SkeletonRef`] or its skeleton is not loaded.
    pub fn bone_count(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<u16> {
        skeleton(ctx, entity)?.asset(engine::skeleton_bone_count).ok()
    }

    /// The bone named `name` in the skeleton of `entity`, or `None` when the
    /// skeleton has no such bone, is not loaded, or the node has no
    /// [`SkeletonRef`].
    pub fn get_bone_index(ctx: &ScriptCtx<'_>, entity: Entity, name: &str) -> Option<BoneIndex> {
        let value = skeleton(ctx, entity)?
            .asset(|skeleton| engine::skeleton_bone_index(skeleton, name))
            .ok()??;
        Some(BoneIndex { value })
    }

    /// Play `montage` on its declared slot; `replacement` says what happens
    /// to a montage already holding the slot, and `on_owner_exit` how this one
    /// leaves when `owner` is released. The returned handle reads a refused
    /// play as `Rejected`. Nothing plays when it fails: `speed` is not finite
    /// or the montage is not loaded.
    pub fn play_montage(
        &mut self,
        montage: &AssetHandle<Montage3D>,
        replacement: SlotReplacement,
        speed: f32,
        owner: PlaybackOwner,
        on_owner_exit: PlaybackStop,
    ) -> Result<PlaybackHandle, AnimationPlayError> {
        let options = engine::check_play_montage(speed, owner, replacement, on_owner_exit)?;
        let id = montage.asset_ref().id();
        montage
            .asset(|loaded| engine::animator_play_montage(self, loaded, id, options))
            .map_err(|_| AnimationPlayError::MontageNotLoaded)
    }

    /// [`Self::play_montage`] under the interruption policy authored on
    /// `montage`.
    pub fn play_montage_authored(
        &mut self,
        montage: &AssetHandle<Montage3D>,
        speed: f32,
        owner: PlaybackOwner,
    ) -> Result<PlaybackHandle, AnimationPlayError> {
        let id = montage.asset_ref().id();
        montage
            .asset(|loaded| {
                let options = engine::check_play_montage_authored(loaded, speed, owner)?;
                Ok(engine::animator_play_montage(self, loaded, id, options))
            })
            .unwrap_or(Err(AnimationPlayError::MontageNotLoaded))
    }

    /// Jump the montage `handle` plays on `entity` to `section`. It stays
    /// active and completes when the sections it now follows end. A dead
    /// node, a node without an animator and a montage asset that is no longer
    /// loaded hold no active montage.
    pub fn jump_to_montage_section(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        handle: PlaybackHandle,
        section: &str,
    ) -> Result<(), MontageSectionError> {
        let montage_id = ctx
            .get_on::<Self>(entity)
            .and_then(|animator| engine::animator_active_montage_id(&animator, handle))
            .ok_or(MontageSectionError::NotActive)?;
        let montage =
            Assets::load(ctx, AssetRef::<Montage3D>::new(montage_id)).map_err(|_| MontageSectionError::NotActive)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(MontageSectionError::NotActive)?;
        montage
            .asset(|loaded| engine::animator_jump_to_montage_section(animator, handle, loaded, section))
            .unwrap_or(Err(MontageSectionError::NotActive))
    }
}

#[cfg(feature = "physics")]
impl Animator3D {
    /// Where the ragdoll of `entity` is between animation and simulation, or
    /// `None` when the node has no `RagdollMapping3D`.
    pub fn get_ragdoll_state(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<RagdollState> {
        engine::ragdoll::state(
            ctx.get_on::<crate::ragdoll::RagdollMapping3D>(entity).as_deref(),
            ctx.get_on::<crate::ragdoll::RagdollControl>(entity).as_deref(),
        )
    }

    /// Hand the ragdoll bodies of `entity` the animated pose and velocity,
    /// then blend to them over `blend_seconds` of fixed ticks.
    pub fn enter_ragdoll(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        blend_seconds: f32,
    ) -> Result<(), RagdollTransitionError> {
        transition_ragdoll(ctx, entity, true, blend_seconds)
    }

    /// Blend `entity` back to its running graph over `blend_seconds`, keeping
    /// where the ragdoll left it rather than its old root position.
    pub fn recover_from_ragdoll(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        blend_seconds: f32,
    ) -> Result<(), RagdollTransitionError> {
        transition_ragdoll(ctx, entity, false, blend_seconds)
    }
}

fn root_motion(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<RootMotionDelta> {
    ctx.is_alive(entity)
        .then(|| engine::root_motion_delta(ctx.get_on::<RootMotionDelta>(entity).as_deref()))
}

/// The skeleton asset of `entity`, through the host's asset table: a script
/// reads the loader handle's id, never its payload.
fn skeleton(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<AssetHandle<Skeleton3D>> {
    let id = ctx.get_on::<SkeletonRef>(entity)?.skeleton.id();
    Assets::load(ctx, AssetRef::new(id)).ok()
}

#[cfg(feature = "physics")]
fn transition_ragdoll(
    ctx: &mut ScriptCtx<'_>,
    entity: Entity,
    simulate: bool,
    seconds: f32,
) -> Result<(), acacia_animation_core::RagdollTransitionError> {
    use crate::ragdoll::{RagdollControl, RagdollMapping3D};
    let seconds = engine::ragdoll::check_transition(
        ctx.get_on::<Animator3D>(entity).as_deref(),
        ctx.get_on::<RagdollMapping3D>(entity).as_deref(),
        seconds,
    )?;
    if let Some(control) = ctx.get_on_mut::<RagdollControl>(entity) {
        engine::ragdoll::apply_transition(control, simulate, seconds);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/components/script_world/mod.rs"]
mod tests;
