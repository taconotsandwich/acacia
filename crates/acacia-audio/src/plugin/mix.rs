use acacia_app::App;

pub(super) fn install_mix(app: &mut App) {
    app.add_system(acacia_ecs::Phase::LateUpdate, audio_virtual_rewinds);
}

fn audio_virtual_rewinds(state: Option<acacia_ecs::ResMut<'_, crate::state::AudioState>>) {
    if let Some(mut state) = state {
        state.service_virtual_rewinds();
    }
}

#[cfg(test)]
#[path = "../tests/plugin/mix.rs"]
mod tests;
