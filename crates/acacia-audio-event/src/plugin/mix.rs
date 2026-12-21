use acacia_app::App;
use acacia_audio_device::state::internal::AudioStateInternal as _;

pub(super) fn install_mix(app: &mut App) {
    app.add_system(acacia_ecs::Phase::LateUpdate, audio_virtual_rewinds);
}

fn audio_virtual_rewinds(audio: Option<acacia_ecs::ResMut<'_, acacia_audio_device::Audio>>) {
    if let Some(mut audio) = audio {
        acacia_audio_device::AudioState::of_mut(&mut audio).service_virtual_rewinds();
    }
}

#[cfg(test)]
#[path = "../tests/plugin/mix.rs"]
pub(crate) mod tests;
