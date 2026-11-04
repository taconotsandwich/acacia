use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::{Phase, Res, ResMut};
use acacia_loader::server::AssetServer;

use crate::{AudioError, AudioEvents, AudioMixer, AudioState};

pub(super) fn install_sync(app: &mut App) {
    app.add_system(Phase::EarlyUpdate, audio_game_sync_update);
}

fn audio_game_sync_update(
    mut events: ResMut<'_, AudioEvents>,
    audio: Res<'_, AudioState>,
    mut mixer: ResMut<'_, AudioMixer>,
    assets: Res<'_, AssetServer>,
) {
    events.update_game_syncs(&audio, &mut mixer, |path| {
        if let Ok(id) = path.parse::<AssetId>() {
            return Ok(assets.load(id));
        }
        assets
            .load_key(path)
            .map_err(|error| AudioError::InvalidEvent(error.to_string()))
    });
}
