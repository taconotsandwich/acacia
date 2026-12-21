use acacia_app::App;
use acacia_ecs::{Phase, Res, ResMut};
use acacia_loader::server::AssetServer;

use crate::AudioEvents;
use crate::event::systems::resolve_asset;
use acacia_audio_device::{Audio, AudioMixer, AudioState};

pub(super) fn install_sync(app: &mut App) {
    app.add_system(Phase::EarlyUpdate, audio_game_sync_update);
}

fn audio_game_sync_update(
    mut events: ResMut<'_, AudioEvents>,
    audio: Res<'_, Audio>,
    mut mixer: ResMut<'_, AudioMixer>,
    assets: Res<'_, AssetServer>,
) {
    events.update_game_syncs(AudioState::of(&audio), &mut mixer, |path| resolve_asset(&assets, path));
}
