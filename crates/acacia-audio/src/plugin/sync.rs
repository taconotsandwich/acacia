use acacia_app::App;
use acacia_ecs::{Phase, ResMut};

use crate::AudioEvents;

pub(super) fn install_sync(app: &mut App) {
    app.add_system(Phase::EarlyUpdate, audio_game_sync_update);
}

fn audio_game_sync_update(mut events: ResMut<'_, AudioEvents>) {
    events.update_game_syncs();
}
