use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::AudioEventDefinition;

#[path = "music/jump.rs"]
mod jump;
#[path = "music/playlist.rs"]
mod playlist;
#[path = "music/switch.rs"]
mod switch;
#[path = "music/tempo.rs"]
mod tempo;
#[path = "music/trigger.rs"]
mod trigger;

/// A clip whose every sample names its own frame, so the output shows the exact
/// frame a jump lands on.
fn ramp(h: &mut Harness, path: &str, frames: usize) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(
            (0..frames)
                .map(|frame| frame as f32 / frames as f32)
                .collect::<Vec<_>>()
                .into(),
            48_000,
            1,
            frames as u64,
            frames as f64 / 48_000.0,
        ),
    );
    h.clips.insert(path.into(), handle);
}

/// Render `frames` in blocks, updating events after each one.
fn advance(h: &mut Harness, frames: usize, block: usize) {
    let mut rendered = 0;
    while rendered < frames {
        let next = block.min(frames - rendered);
        h.render(next);
        h.tick();
        rendered += next;
    }
}

fn define(h: &mut Harness, path: &str, data: AudioEventDefinition) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(data));
    h.definitions.insert(path.into(), handle);
}

fn begin(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

fn child_name(h: &Harness, id: AudioEventId) -> Option<String> {
    let child = h.events.child(id).unwrap()?;
    Some(h.events.instance(child)?.definition.name.clone())
}

fn render_for(h: &mut Harness, frames: usize, block: usize) -> Vec<f32> {
    let mut output = Vec::new();
    let mut rendered = 0;
    while rendered < frames {
        let next = block.min(frames - rendered);
        output.extend(h.render(next));
        h.tick();
        rendered += next;
    }
    output
}

/// What a tick costs with no event at all: the shared beat clock allocates when
/// it moves and again when it crosses a beat.
fn idle_ticks(block: usize, samples: u64) -> u64 {
    let mut h = Harness::new(256);
    let mut worst = 0;
    while h.beat.clock_sample() < samples {
        h.render(block);
        let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
        worst = worst.max(measured.allocations);
    }
    worst
}
