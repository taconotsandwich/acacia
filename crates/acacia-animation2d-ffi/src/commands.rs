use acacia_animation2d::SpritePlayOptions;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner};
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
}
