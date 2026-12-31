//! The tween preview's binding of the one audio voice a node plays.

use acacia_audio::engine::{AudioState, voice_handle};
use acacia_audio::{Audio, AudioPlaybackState};
use acacia_ecs::{Entity, World};
use acacia_tween::{TweenBindings, TweenError, TweenTarget};
use acacia_tweening_editor::tween_preview::TweenPreviewTarget;
use acacia_tweening_editor::tween_preview::bindings::TweenPreviewAdapter;

const AUDIO: TweenPreviewAdapter = TweenPreviewAdapter {
    package: "acacia-audio",
    bind,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(AUDIO);
}

fn bind(
    world: &World,
    bindings: &mut TweenBindings,
    name: &str,
    target: &TweenPreviewTarget,
    entity: Entity,
) -> Option<Result<(), TweenError>> {
    let volume = match target {
        TweenPreviewTarget::AudioVolume => true,
        TweenPreviewTarget::AudioPitch => false,
        _ => return None,
    };
    Some(bind_voice(world, bindings, name, volume, entity))
}

fn bind_voice(
    world: &World,
    bindings: &mut TweenBindings,
    name: &str,
    volume: bool,
    entity: Entity,
) -> Result<(), TweenError> {
    let audio = world.get_resource::<Audio>().ok_or(TweenError::MissingBinding)?;
    let state = AudioState::of(&audio);
    let mut voices = state
        .tracked_audio_sources
        .iter()
        .filter(|(key, _)| key.entity == entity)
        .flat_map(|(_, voices)| voices)
        .filter(|voice| state.voice_state(**voice) != AudioPlaybackState::Invalid);
    let voice = *voices.next().ok_or(TweenError::MissingBinding)?;
    if voices.next().is_some() {
        return Err(TweenError::InvalidComposition);
    }
    let target = if volume {
        TweenTarget::audio_volume(voice_handle(voice))
    } else {
        TweenTarget::audio_pitch(voice_handle(voice))
    };
    bindings.bind_target(name, target)?;
    Ok(())
}
