//! 2D skeletal animation checkpoint capture and restore hook registered in
//! [`acacia_animation_core::CheckpointDomains`] under [`CHECKPOINT_DOMAIN_2D`].

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use acacia_animation_core::{
    ActiveTagTracker, AnimationParameters, AnimationUpdateMode, CapturedCheckpoint, LoopMode, OverriddenParameter,
    ParameterLayout,
};
use acacia_core::playback::PlaybackTable;
use acacia_core::{AssetId, ClockId, ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle};
use glam::Vec2;

use crate::graph::AnimationGraph2D;
use crate::graph::eval::{GraphInstance2D, GraphRuntimeState2D};
use crate::montage::{Montage2D, MontageInstance2D, OutgoingMontage2D};
use crate::physics_sync::RagdollMapping2D;
use crate::skeleton::{
    BonePose2D, CustomSkinHandle2D, CustomSkinPin2D, PhysicsConstraintState2D, Skeleton2D, SkeletonConstraintState2D,
    SkeletonPose2D, Skin2D,
};
use crate::tracks::{AnimationClip2D, DeformState2D, MAX_TRACKS_2D, TrackMixerSnapshot2D, TrackTagNotification2D};

use super::component::Animator2D;
use super::systems::is_clip_loaded_for_skeleton;

/// Domain identifier for 2D skeletal animation checkpoints in
/// [`acacia_animation_core::CheckpointDomains`].
pub const CHECKPOINT_DOMAIN_2D: u64 = u64::from_be_bytes(*b"ANIM2DCK");

/// Deterministic captured state of one [`Animator2D`] entity.
#[derive(Debug, Clone)]
pub struct AnimatorSnapshot2D {
    pub entity: Entity,
    pub animator_enabled: bool,
    pub skeleton_id: AssetId,
    pub skin_id: AssetId,
    pub bound_skin_ptr: usize,
    pub clip_id: AssetId,
    pub loop_mode: LoopMode,
    pub auto_play: bool,
    pub speed: f32,
    pub update_mode: AnimationUpdateMode,
    pub clock: ClockId,
    pub flip_x: bool,
    pub flip_y: bool,
    pub custom_skin: CustomSkinHandle2D,
    pub custom_skin_binding: Option<Arc<CustomSkinPin2D>>,
    pub bound_custom_skin: CustomSkinHandle2D,
    pub bound_custom_skin_rev: u64,
    pub initial_clip_started: bool,
    pub mixer: TrackMixerSnapshot2D,
    pub pose: SkeletonPose2D,
    pub deform_state: DeformState2D,
    pub physics: Vec<PhysicsConstraintState2D>,
    pub ragdoll: Option<(bool, RagdollMapping2D)>,
    pub playbacks: PlaybackTable,
    pub pending_tags: Vec<TrackTagNotification2D>,
    pub slot_attachment_overrides: BTreeMap<u16, Option<String>>,
    pub bone_local_overrides: BTreeMap<u16, (BonePose2D, f32)>,
    pub ik_overrides_persistent: BTreeMap<u16, (f32, f32, i8)>,
    pub transform_overrides_persistent: BTreeMap<u16, (f32, Vec2, Vec2, f32)>,
    pub path_position_overrides_persistent: BTreeMap<u16, (f32, f32)>,
    pub path_mix_overrides_persistent: BTreeMap<u16, (f32, Vec2)>,
    pub physics_overrides_persistent: BTreeMap<u16, f32>,
    pub graph_id: AssetId,
    pub graph_state: Vec<u8>,
    pub graph_runtime: GraphRuntimeState2D,
    pub parameters: AnimationParameters,
    pub parameter_layout: ParameterLayout,
    pub parameter_overrides: Vec<OverriddenParameter>,
    pub montage_instances: HashMap<String, MontageInstance2D>,
    pub outgoing_montages: Vec<OutgoingMontage2D>,
    pub graph_tag_tracker: ActiveTagTracker,
    pub playback_revision: u64,
}

impl AnimatorSnapshot2D {
    #[expect(
        clippy::disallowed_methods,
        reason = "a rollback snapshot saves the enable bit it restores"
    )]
    pub fn capture(world: &World, entity: Entity) -> Result<Self, String> {
        let animator = world
            .get_component::<Animator2D>(entity)
            .ok_or_else(|| "the node has no Animator2D".to_string())?;
        if !world.component_is_enableable(ComponentTypeId::of::<Animator2D>()) {
            return Err("Animator2D must be registered as enableable".into());
        }
        let skeleton_id = animator.skeleton.id();
        if skeleton_id == AssetId::NIL {
            return Err("Animator2D has no bound Skeleton2D".into());
        }
        let Some(skeleton) = animator.skeleton.get() else {
            return Err("Animator2D Skeleton2D is not loaded".into());
        };
        if animator.pose.bone_count() != skeleton.bones().len() {
            return Err("Animator2D pose has not been evaluated for its Skeleton2D".into());
        }
        let ragdoll = world
            .get_component::<RagdollMapping2D>(entity)
            .map(|mapping| (world.is_component_enabled::<RagdollMapping2D>(entity), mapping.clone()));
        Ok(Self {
            entity,
            animator_enabled: world.is_component_enabled::<Animator2D>(entity),
            skeleton_id,
            skin_id: animator.skin.id(),
            bound_skin_ptr: animator.bound_skin_ptr,
            clip_id: animator.clip.id(),
            loop_mode: animator.loop_mode,
            auto_play: animator.auto_play,
            speed: animator.speed,
            update_mode: animator.update_mode,
            clock: animator.clock,
            flip_x: animator.flip_x,
            flip_y: animator.flip_y,
            custom_skin: animator.custom_skin,
            custom_skin_binding: animator.custom_skin_binding.clone(),
            bound_custom_skin: animator.bound_custom_skin,
            bound_custom_skin_rev: animator.bound_custom_skin_rev,
            initial_clip_started: animator.initial_clip_started,
            mixer: animator.mixer.capture_snapshot(),
            pose: animator.pose.clone(),
            deform_state: animator.deform_state.clone(),
            physics: animator.constraint_state.capture_physics_snapshot(),
            ragdoll,
            playbacks: animator.playbacks.clone(),
            pending_tags: animator.pending_tags.clone(),
            slot_attachment_overrides: animator.slot_attachment_overrides.clone(),
            bone_local_overrides: animator.bone_local_overrides.clone(),
            ik_overrides_persistent: animator.ik_overrides_persistent.clone(),
            transform_overrides_persistent: animator.transform_overrides_persistent.clone(),
            path_position_overrides_persistent: animator.path_position_overrides_persistent.clone(),
            path_mix_overrides_persistent: animator.path_mix_overrides_persistent.clone(),
            physics_overrides_persistent: animator.physics_overrides_persistent.clone(),
            graph_id: animator.graph_instance.graph_id(),
            graph_state: animator.graph_instance.state.clone(),
            graph_runtime: animator.graph_instance.runtime.clone(),
            parameters: animator.parameters.clone(),
            parameter_layout: animator.parameter_layout.clone(),
            parameter_overrides: animator.parameter_overrides.clone(),
            montage_instances: animator.montage_instances.clone(),
            outgoing_montages: animator.outgoing_montages.clone(),
            graph_tag_tracker: animator.graph_tag_tracker.clone(),
            playback_revision: animator.playback_revision,
        })
    }
}

struct Captured2D {
    snapshot: AnimatorSnapshot2D,
    skeleton: Handle<Skeleton2D>,
    skin: Handle<Skin2D>,
    clip: Handle<AnimationClip2D>,
    graph: Handle<AnimationGraph2D>,
    last_synced_graph: Option<Arc<AnimationGraph2D>>,
    track_clips: Vec<Handle<AnimationClip2D>>,
    montage_handles: BTreeMap<uuid::Uuid, Handle<Montage2D>>,
}

impl CapturedCheckpoint for Captured2D {
    fn restore(&mut self, world: &mut World) -> Result<(), String> {
        if !world.component_is_enableable(ComponentTypeId::of::<Animator2D>()) {
            return Err("Animator2D must be registered as enableable".into());
        }
        if world.get_component::<RagdollMapping2D>(self.snapshot.entity).is_some() != self.snapshot.ragdoll.is_some() {
            return Err("checkpoint RagdollMapping2D presence changed since capture".into());
        }
        let skeleton_arc = {
            let animator = world
                .get_component::<Animator2D>(self.snapshot.entity)
                .ok_or_else(|| "the node has no Animator2D".to_string())?;
            if animator.skeleton.id() != self.snapshot.skeleton_id {
                return Err("Animator2D skeleton changed since checkpoint capture".into());
            }
            animator
                .skeleton
                .get()
                .or_else(|| self.skeleton.get())
                .ok_or_else(|| "Animator2D Skeleton2D is no longer loaded".to_string())?
        };

        if !self.snapshot.speed.is_finite() || self.snapshot.speed < 0.0 {
            return Err("checkpoint speed is invalid".into());
        }
        if self.snapshot.mixer.tracks.len() > MAX_TRACKS_2D {
            return Err("checkpoint track count exceeds MAX_TRACKS_2D".into());
        }
        if self.snapshot.pose.bone_count() != skeleton_arc.bones().len()
            || self.snapshot.pose.slot_count() != skeleton_arc.slots().len()
        {
            return Err("checkpoint pose layout does not match Skeleton2D".into());
        }
        if self.snapshot.physics.len() != skeleton_arc.physics_constraints().len() {
            return Err("checkpoint physics state count does not match Skeleton2D".into());
        }
        if !self.snapshot.playbacks.is_valid() {
            return Err("checkpoint PlaybackTable is malformed".into());
        }
        if !self
            .snapshot
            .graph_runtime
            .playback_channels
            .values()
            .all(|ch| ch.is_valid())
        {
            return Err("checkpoint graph playback channel is malformed".into());
        }

        let mut restored_mixer = crate::tracks::TrackMixer2D::new();
        restored_mixer
            .restore_snapshot(self.snapshot.mixer.clone())
            .map_err(|err| err.to_string())?;

        if !world.set_component_enabled::<Animator2D>(self.snapshot.entity, self.snapshot.animator_enabled) {
            return Err("Animator2D must be registered as enableable".into());
        }

        if let Some((ragdoll_enabled, ref saved_ragdoll)) = self.snapshot.ragdoll {
            if !world.set_component_enabled::<RagdollMapping2D>(self.snapshot.entity, ragdoll_enabled) {
                return Err("RagdollMapping2D must be registered as enableable".into());
            }
            if let Some(mut mapping) = world.get_component_mut::<RagdollMapping2D>(self.snapshot.entity)
                && *mapping != *saved_ragdoll
            {
                *mapping = saved_ragdoll.clone();
            }
        }
        #[cfg(feature = "physics-2d")]
        if let Some(mut cache) = world.get_resource_mut::<crate::physics_sync::AnimationPhysicsCache2D>() {
            cache.clear_entity(self.snapshot.entity);
        }

        let skel_ptr = Arc::as_ptr(&skeleton_arc) as usize;
        let mut animator = world
            .get_component_mut::<Animator2D>(self.snapshot.entity)
            .ok_or_else(|| "the node has no Animator2D".to_string())?;
        let anim = &mut *animator;

        if anim.skeleton.get().is_none() && self.skeleton.id() == self.snapshot.skeleton_id {
            anim.skeleton = self.skeleton.clone();
        }
        if anim.bound_skeleton_ptr != skel_ptr {
            anim.constraint_state = SkeletonConstraintState2D::new(&skeleton_arc);
            anim.bound_skeleton_ptr = skel_ptr;
        }
        if !anim.constraint_state.restore_physics_snapshot(&self.snapshot.physics) {
            return Err("checkpoint physics state restore failed".into());
        }

        anim.mixer = restored_mixer;
        anim.skin = if self.snapshot.skin_id == AssetId::NIL {
            Handle::new(AssetId::NIL)
        } else {
            self.skin.clone()
        };
        anim.bound_skin_ptr = self.snapshot.bound_skin_ptr;
        anim.clip = if self.snapshot.clip_id == AssetId::NIL {
            Handle::new(AssetId::NIL)
        } else {
            self.clip.clone()
        };
        anim.loop_mode = self.snapshot.loop_mode;
        anim.auto_play = self.snapshot.auto_play;
        anim.speed = self.snapshot.speed;
        let _ = anim.mixer.set_speed(self.snapshot.speed);
        anim.update_mode = self.snapshot.update_mode;
        anim.clock = self.snapshot.clock;
        anim.flip_x = self.snapshot.flip_x;
        anim.flip_y = self.snapshot.flip_y;
        anim.custom_skin = self.snapshot.custom_skin;
        anim.custom_skin_binding = self.snapshot.custom_skin_binding.clone();
        anim.bound_custom_skin = self.snapshot.bound_custom_skin;
        anim.bound_custom_skin_rev = self.snapshot.bound_custom_skin_rev;
        anim.initial_clip_started = self.snapshot.initial_clip_started;
        anim.pose = self.snapshot.pose.clone();
        anim.deform_state = self.snapshot.deform_state.clone();
        anim.playbacks = self.snapshot.playbacks.clone();
        anim.pending_tags = self.snapshot.pending_tags.clone();
        anim.slot_attachment_overrides = self.snapshot.slot_attachment_overrides.clone();
        anim.bone_local_overrides = self.snapshot.bone_local_overrides.clone();
        anim.ik_overrides_persistent = self.snapshot.ik_overrides_persistent.clone();
        anim.transform_overrides_persistent = self.snapshot.transform_overrides_persistent.clone();
        anim.path_position_overrides_persistent = self.snapshot.path_position_overrides_persistent.clone();
        anim.path_mix_overrides_persistent = self.snapshot.path_mix_overrides_persistent.clone();
        anim.physics_overrides_persistent = self.snapshot.physics_overrides_persistent.clone();
        anim.graph_instance = GraphInstance2D {
            graph: if self.snapshot.graph_id == AssetId::NIL {
                Handle::new(AssetId::NIL)
            } else {
                self.graph.clone()
            },
            state: self.snapshot.graph_state.clone(),
            runtime: self.snapshot.graph_runtime.clone(),
        };
        anim.parameters = self.snapshot.parameters.clone();
        anim.parameter_layout = self.snapshot.parameter_layout.clone();
        anim.parameter_overrides = self.snapshot.parameter_overrides.clone();
        anim.montage_instances = self.snapshot.montage_instances.clone();
        anim.outgoing_montages = self.snapshot.outgoing_montages.clone();
        anim.montage_handles = self.montage_handles.clone();
        anim.graph_tag_tracker = self.snapshot.graph_tag_tracker.clone();
        anim.last_synced_graph = self.last_synced_graph.clone();
        anim.playback_revision = self.snapshot.playback_revision;
        for handle in &self.track_clips {
            if handle.id() != AssetId::NIL {
                anim.clip_handles.insert(handle.id().value(), handle.clone());
            }
        }
        anim.prune_unused_clip_handles();
        let skeleton_id = self.snapshot.skeleton_id;
        let mut resolved_refs = 0usize;
        anim.mixer.for_each_clip_ref(|id| {
            if is_clip_loaded_for_skeleton(&anim.clip_handles, id, skeleton_id) {
                resolved_refs += 1;
            }
        });
        anim.resolved_clip_refs = resolved_refs;
        anim.pose_dirty = false;
        anim.restore_revision = anim.restore_revision.wrapping_add(1);
        Ok(())
    }
}

/// Host checkpoint capture hook registered under [`CHECKPOINT_DOMAIN_2D`].
pub fn capture_2d(world: &World, entity: Entity) -> Result<Box<dyn CapturedCheckpoint>, String> {
    let snapshot = AnimatorSnapshot2D::capture(world, entity)?;
    let animator = world
        .get_component::<Animator2D>(entity)
        .ok_or_else(|| "the node has no Animator2D".to_string())?;
    let server = world.get_resource::<AssetServer>();
    let mut referenced_ids = Vec::new();
    animator.mixer.collect_referenced_clip_ids_into(&mut referenced_ids);
    let mut track_clips = Vec::with_capacity(referenced_ids.len());
    for clip_id in referenced_ids {
        if let Some(handle) = animator.clip_handles.get(&clip_id.value()).cloned().or_else(|| {
            server
                .as_deref()
                .and_then(|srv| srv.get_handle::<AnimationClip2D>(clip_id))
        }) {
            track_clips.push(handle);
        }
    }
    Ok(Box::new(Captured2D {
        snapshot,
        skeleton: animator.skeleton.clone(),
        skin: animator.skin.clone(),
        clip: animator.clip.clone(),
        graph: animator.graph_instance.graph.clone(),
        last_synced_graph: animator.last_synced_graph.clone(),
        track_clips,
        montage_handles: animator.montage_handles.clone(),
    }))
}
