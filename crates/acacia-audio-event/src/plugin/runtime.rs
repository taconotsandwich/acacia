use super::*;

pub(super) fn drain_audio_reclaims(state: Option<acacia_ecs::ResMut<'_, AudioState>>) {
    if let Some(mut state) = state {
        state.drain_reclaims();
        state.reconcile_voices();
    }
}

pub(super) fn drain_no_output_audio_commands(state: Option<acacia_ecs::Res<'_, AudioState>>) {
    if let Some(state) = state
        && let Ok(output) = state.output_access()
    {
        output.drain_manual();
    }
}

#[cfg(test)]
#[path = "../tests/plugin/offline.rs"]
pub(crate) mod tests;
