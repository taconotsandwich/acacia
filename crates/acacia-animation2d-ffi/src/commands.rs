use std::sync::Arc;

use acacia_animation_core::{AnimationFade, AnimationSeekEvents, FollowOnOptions, PlayStateOptions, StateTarget};
use acacia_animation2d::SpritePlayOptions;
use acacia_animation2d::montage::{Montage2D, MontagePlayOptions2D};
use acacia_animation2d::tracks::TrackPlayOptions2D;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
use acacia_core::{AssetId, Entity};
use acacia_value::Value;

#[path = "commands/apply.rs"]
mod apply;

pub(super) fn register() {
    acacia_scripting_ffi::domain_commands::register_domain_command::<Animation2dCommand>(apply::apply);
}

#[derive(Debug)]
pub enum Animation2dCommand {
    PlayOwned {
        entity: Entity,
        handle: PlaybackHandle,
        animation: AssetId,
        options: SpritePlayOptions,
    },
    StopPlayback {
        entity: Entity,
        handle: PlaybackHandle,
    },
    ReleasePlayback {
        entity: Entity,
        handle: PlaybackHandle,
    },
    ReleaseOwner {
        entity: Entity,
        owner: PlaybackOwner,
    },
    PlayTrack2D {
        entity: Entity,
        handle: PlaybackHandle,
        track: usize,
        clip: AssetId,
        options: TrackPlayOptions2D,
    },
    ThenTrack2D {
        entity: Entity,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        clip: AssetId,
        options: TrackPlayOptions2D,
        delay: f32,
    },
    ThenEmptyTrack2D {
        entity: Entity,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        fade: AnimationFade,
        delay: f32,
    },
    SetEmptyTrack2D {
        entity: Entity,
        track: usize,
        fade: AnimationFade,
    },
    ClearTrack2D {
        entity: Entity,
        track: usize,
    },
    ClearTracks2D {
        entity: Entity,
    },
    StopPlayback2D {
        entity: Entity,
        handle: PlaybackHandle,
        stop: PlaybackStop,
    },
    ReleasePlayback2D {
        entity: Entity,
        handle: PlaybackHandle,
    },
    ReleaseOwner2D {
        entity: Entity,
        owner: PlaybackOwner,
        stop: PlaybackStop,
    },
    TransitionRagdoll2D {
        entity: Entity,
        simulate: bool,
        seconds: f32,
    },
    SetGraph2D {
        entity: Entity,
        graph_id: AssetId,
    },
    SetOwnedParameter2D {
        entity: Entity,
        owner: PlaybackOwner,
        name: String,
        value: Value,
    },
    PlayState2D {
        entity: Entity,
        handle: PlaybackHandle,
        target: StateTarget,
        options: PlayStateOptions,
    },
    ThenState2D {
        entity: Entity,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        target: StateTarget,
        options: FollowOnOptions,
    },
    SeekState2D {
        entity: Entity,
        target: StateTarget,
        normalized: f32,
        events: AnimationSeekEvents,
    },
    PlayMontage2D {
        entity: Entity,
        handle: PlaybackHandle,
        montage: Arc<Montage2D>,
        montage_id: AssetId,
        options: MontagePlayOptions2D,
    },
    MontageJump2D {
        entity: Entity,
        handle: PlaybackHandle,
        section: String,
    },
}
