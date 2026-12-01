use std::sync::Arc;

use acacia_animation3d::components::ParameterValue;
use acacia_animation3d::graph::eval::{FollowOnOptions, PlayStateOptions, SeekEvents, StateTarget};
use acacia_animation3d::montage::{Montage, MontagePlayOptions};
use acacia_animation3d::root_motion::RootMotionMode;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
use acacia_core::{AssetId, Entity};

#[path = "commands/apply.rs"]
mod apply;

pub(super) fn register() {
    acacia_scripting_ffi::domain_commands::register_domain_command::<AnimationCommand>(apply::apply);
}

#[derive(Debug)]
pub enum AnimationCommand {
    StreamingBudget(acacia_animation3d::ClipStreamingBudget),
    EvaluationCadence(Vec<u8>),
    Diagnostics {
        entity: Entity,
        candidates: Option<usize>,
    },
    ConfigureRagdoll {
        entity: Entity,
        root: u16,
        mapping: acacia_animation3d::ragdoll::RagdollMapping,
    },
    TransitionRagdoll {
        entity: Entity,
        simulate: bool,
        seconds: f32,
    },
    SetAnimator3DFloat {
        entity: Entity,
        name: String,
        value: f32,
    },
    SetAnimator3DBool {
        entity: Entity,
        name: String,
        value: bool,
    },
    SetAnimator3DInt {
        entity: Entity,
        name: String,
        value: i32,
    },
    SetAnimator3DTrigger {
        entity: Entity,
        name: String,
    },
    SetAnimator3DVec3 {
        entity: Entity,
        name: String,
        value: [f32; 3],
    },
    SetAnimator3DSpeed {
        entity: Entity,
        speed: f32,
    },
    SetAnimator3DUpdateMode {
        entity: Entity,
        mode: acacia_animation3d::AnimationUpdateMode,
    },
    SetAnimator3DClock {
        entity: Entity,
        clock: acacia_core::ClockId,
    },
    SetAnimator3DLodMode {
        entity: Entity,
        mode: acacia_animation3d::AnimationLodMode,
    },
    /// Sets the level and switches the animator to manual LOD mode.
    SetAnimator3DLodLevel {
        entity: Entity,
        level: u8,
    },
    SetAnimator3DRootMotionMode {
        entity: Entity,
        mode: RootMotionMode,
    },
    SetAnimator3DGraph {
        entity: Entity,
        graph_id: AssetId,
    },
    PlayMontage {
        entity: Entity,
        handle: PlaybackHandle,
        montage: Arc<Montage>,
        montage_id: AssetId,
        options: MontagePlayOptions,
    },
    StopPlayback {
        entity: Entity,
        handle: PlaybackHandle,
        stop: PlaybackStop,
    },
    ReleasePlayback {
        entity: Entity,
        handle: PlaybackHandle,
    },
    ReleasePlaybackOwner {
        entity: Entity,
        owner: PlaybackOwner,
    },
    SetOwnedParameter {
        entity: Entity,
        owner: PlaybackOwner,
        name: String,
        value: ParameterValue,
    },
    MontageJumpToSection {
        entity: Entity,
        handle: PlaybackHandle,
        section: String,
    },
    PlayState {
        entity: Entity,
        handle: PlaybackHandle,
        target: StateTarget,
        options: PlayStateOptions,
    },
    ThenState {
        entity: Entity,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        target: StateTarget,
        options: FollowOnOptions,
    },
    SeekState {
        entity: Entity,
        target: StateTarget,
        normalized: f32,
        events: SeekEvents,
    },
}
