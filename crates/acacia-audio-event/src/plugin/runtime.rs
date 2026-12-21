use super::*;

pub(super) fn drain_audio_reclaims(audio: Option<acacia_ecs::ResMut<'_, Audio>>) {
    if let Some(mut audio) = audio {
        let state = AudioState::of_mut(&mut audio);
        state.drain_reclaims();
        state.reconcile_voices();
    }
}

pub(super) fn drain_no_output_audio_commands(audio: Option<acacia_ecs::Res<'_, Audio>>) {
    if let Some(audio) = audio
        && let Ok(output) = AudioState::of(&audio).output_access()
    {
        output.drain_manual();
    }
}

#[cfg(test)]
#[path = "../tests/plugin/offline.rs"]
pub(crate) mod tests;
