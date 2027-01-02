use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;

#[path = "container/blend.rs"]
mod blend;
#[path = "container/dialogue.rs"]
mod dialogue;
#[path = "container/nesting.rs"]
mod nesting;
#[path = "container/nesting_rule.rs"]
mod nesting_rule;
#[path = "container/sequence.rs"]
mod sequence;
#[path = "container/switch.rs"]
mod switch;

const FADE_FRAMES: usize = 4_800;

fn fade() -> AudioFade {
    AudioFade::linear(FADE_FRAMES as f32 / 48_000.0)
}

/// A constant clip whose level tells it apart in rendered PCM.
fn tone(h: &mut Harness, path: &str, frames: usize, amplitude: f32) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(
            vec![amplitude; frames].into(),
            48_000,
            1,
            frames as u64,
            frames as f64 / 48_000.0,
        ),
    );
    h.clips.insert(path.into(), handle);
}

fn asset(h: &mut Harness, path: &str, definition: AudioEventDefinition) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(definition));
    h.definitions.insert(path.into(), handle);
}

/// An event asset named `path` playing a tone of the same name.
fn leaf(h: &mut Harness, path: &str, amplitude: f32) {
    tone(h, path, 480_000, amplitude);
    let mut event = definition(Instrument::Single { clip: path.into() });
    event.name = path.into();
    asset(h, path, event);
}

fn begin(h: &mut Harness, definition: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
}

/// One channel of the stereo pan a centred voice of this amplitude renders.
fn gain(amplitude: f32) -> f32 {
    amplitude * std::f32::consts::FRAC_1_SQRT_2
}

fn level(output: &[f32], amplitude: f32) {
    let expected = gain(amplitude);
    assert!(
        output.iter().all(|value| (value - expected).abs() < 1e-5),
        "{:?} != {expected}",
        &output[..output.len().min(8)]
    );
}
