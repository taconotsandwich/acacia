use acacia_animation_core::AnimationFade;
use acacia_animation2d::SpritePlayOptions;
use acacia_animation2d::tracks::TrackPlayOptions2D;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
use acacia_core::{AssetId, Entity};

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
}
