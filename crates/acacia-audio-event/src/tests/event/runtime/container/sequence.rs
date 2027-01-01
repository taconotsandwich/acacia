use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::Validate;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::schema::SequenceMode;
use acacia_audio_event_model::schema::SequenceSettings;

#[path = "sequence_events.rs"]
mod events;

const A: f32 = 0.5;
const B: f32 = 0.25;
const C: f32 = 0.125;
const OVERLAP: usize = 2_400;

fn overlap() -> AudioFade {
    AudioFade::linear(OVERLAP as f32 / 48_000.0)
}

fn names(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| path.to_string()).collect()
}

fn sequence(
    mode: SequenceMode,
    clips: &[&str],
    events: &[&str],
    loop_count: u32,
    item_crossfade: AudioFade,
) -> AudioEventDefinition {
    let mut event = definition(Instrument::Multi {
        clips: names(clips),
        selection: SelectionMode::Sequential,
        events: names(events),
        sequence: Some(SequenceSettings {
            mode,
            loop_count,
            item_crossfade,
        }),
    });
    event.name = "sequence".into();
    event
}

fn continuous(clips: &[&str], loop_count: u32, crossfade: AudioFade) -> AudioEventDefinition {
    sequence(SequenceMode::Continuous, clips, &[], loop_count, crossfade)
}

/// An event asset named `path` playing a tone of `frames` frames.
fn short_leaf(h: &mut Harness, path: &str, frames: usize, amplitude: f32) {
    tone(h, path, frames, amplitude);
    let mut event = definition(Instrument::Single { clip: path.into() });
    event.name = path.into();
    asset(h, path, event);
}

/// Render `frames` frames with a tick after each block.
fn play(h: &mut Harness, block: usize, frames: usize) -> Vec<f32> {
    let mut output = Vec::new();
    while output.len() < 2 * frames {
        output.extend(h.render(block));
        h.tick();
    }
    output.truncate(2 * frames);
    output
}

/// Each `(from, to, amplitude)` of frames holds that amplitude.
fn spans(output: &[f32], spans: &[(usize, usize, f32)]) {
    for &(from, to, amplitude) in spans {
        let expected = gain(amplitude);
        for frame in from..to {
            assert!(
                (output[2 * frame] - expected).abs() < 1e-5,
                "frame {frame}: {} != {expected}",
                output[2 * frame],
            );
        }
    }
}

/// The frame holds a linear crossfade from `from` to `to`, `elapsed` frames in.
fn crossfading(output: &[f32], frame: usize, from: f32, to: f32, elapsed: usize) {
    let progress = elapsed as f32 / OVERLAP as f32;
    let expected = gain(from) * (1.0 - progress) + gain(to) * progress;
    assert!(
        (output[2 * frame] - expected).abs() < 2.0 * gain(from.max(to)) / OVERLAP as f32,
        "frame {frame}: {} != {expected}",
        output[2 * frame],
    );
}

/// The levels `output` passes through in order, ignoring silence and any frame
/// differing from the level before it only by a fade.
fn order(output: &[f32]) -> Vec<f32> {
    let mut levels: Vec<f32> = Vec::new();
    for pair in output.chunks(2).collect::<Vec<_>>().windows(2) {
        let (now, next) = (pair[0][0], pair[1][0]);
        if now != 0.0 && now == next && levels.last() != Some(&now) {
            levels.push(now);
        }
    }
    levels
}

#[test]
fn step_mode_plays_the_next_entry_on_each_start_and_wraps_at_the_end() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 480_000, A);
    tone(&mut h, "b", 480_000, B);
    let event = Arc::new(sequence(SequenceMode::Step, &["a", "b"], &[], 1, AudioFade::IMMEDIATE));
    for expected in [A, B, A, B, A] {
        let id = h.events.create(event.clone()).unwrap();
        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        level(&h.render(64), expected);
        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        h.tick();
        h.render(240);
        h.tick();
        assert_eq!(h.events.state(id), EventState::Stopped);
    }
}

#[test]
fn a_continuous_sequence_starts_each_entry_on_its_exact_sample_for_each_pass() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 6_000, A);
    tone(&mut h, "b", 9_000, B);
    let id = begin(&mut h, continuous(&["a", "b"], 2, AudioFade::IMMEDIATE));
    h.tick();
    let output = play(&mut h, 64, 31_000);
    spans(
        &output,
        &[
            (0, 6_000, A),
            (6_000, 15_000, B),
            (15_000, 21_000, A),
            (21_000, 30_000, B),
            (30_000, 31_000, 0.0),
        ],
    );
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn entries_inside_the_start_lookahead_start_in_one_tick() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 1_000, A);
    tone(&mut h, "b", 1_000, B);
    tone(&mut h, "c", 4_000, C);
    let id = begin(&mut h, continuous(&["a", "b", "c"], 1, AudioFade::IMMEDIATE));
    h.tick();
    assert_eq!(h.events.instances[&id].spawned, 3);
    let output = play(&mut h, 1024, 6_100);
    spans(
        &output,
        &[(0, 1_000, A), (1_000, 2_000, B), (2_000, 6_000, C), (6_000, 6_100, 0.0)],
    );
}

#[test]
fn the_order_and_the_samples_do_not_depend_on_the_block_size() {
    fn rendered(block: usize) -> Vec<f32> {
        let mut h = Harness::new(4096);
        tone(&mut h, "a", 6_000, A);
        tone(&mut h, "b", 1_000, B);
        tone(&mut h, "c", 5_000, C);
        begin(&mut h, continuous(&["a", "b", "c"], 2, overlap()));
        h.tick();
        play(&mut h, block, 26_000)
    }
    let expected = rendered(1024);
    for block in [32, 64, 128, 480] {
        assert_eq!(rendered(block), expected, "block {block}");
    }
}

#[test]
fn an_item_crossfade_overlaps_on_exact_samples() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 9_600, A);
    tone(&mut h, "b", 9_600, B);
    let id = begin(&mut h, continuous(&["a", "b"], 1, overlap()));
    h.tick();
    let output = play(&mut h, 64, 17_000);
    spans(&output, &[(0, 7_200, A), (9_600, 16_800, B), (16_800, 17_000, 0.0)]);
    for elapsed in [0, OVERLAP / 4, OVERLAP / 2, OVERLAP - 1] {
        crossfading(&output, 7_200 + elapsed, A, B, elapsed);
    }
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_linear_item_crossfade_keeps_the_level_of_equal_clips() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 9_600, A);
    begin(&mut h, continuous(&["a"], 3, overlap()));
    h.tick();
    let output = play(&mut h, 64, 24_000);
    for frame in 0..24_000 {
        assert!(
            (output[2 * frame] - gain(A)).abs() < 1e-3,
            "frame {frame}: {}",
            output[2 * frame],
        );
    }
}

#[test]
fn an_item_crossfade_lasts_at_most_half_of_the_outgoing_clip() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    tone(&mut h, "b", 4_800, B);
    begin(&mut h, continuous(&["a", "b"], 1, AudioFade::linear(1.0)));
    h.tick();
    let output = play(&mut h, 64, 7_400);
    spans(&output, &[(0, 2_400, A), (4_800, 7_200, B), (7_200, 7_400, 0.0)]);
    crossfading(&output, 2_400 + OVERLAP / 2, A, B, OVERLAP / 2);
}

#[test]
fn only_the_first_entry_fades_in() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    tone(&mut h, "b", 4_800, B);
    let mut event = continuous(&["a", "b"], 1, AudioFade::IMMEDIATE);
    event.fade_in = AudioFade::linear(0.01);
    begin(&mut h, event);
    h.tick();
    let output = play(&mut h, 64, 9_600);
    assert!(output[0].abs() < gain(A) / 100.0);
    assert!((output[2 * 240] - gain(A) / 2.0).abs() < gain(A) / 100.0);
    spans(&output, &[(480, 4_800, A), (4_800, 9_600, B)]);
}

#[test]
fn the_first_entry_keeps_the_fade_its_parent_asked_for() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    let id = begin(&mut h, continuous(&["a"], 1, AudioFade::IMMEDIATE));
    h.events.instances.get_mut(&id).unwrap().nested.entry_fade = Some(AudioFade::linear(0.01));
    h.tick();
    let output = play(&mut h, 64, 4_800);
    assert!((output[2 * 240] - gain(A) / 2.0).abs() < gain(A) / 100.0);
    spans(&output, &[(480, 4_800, A)]);
}

#[test]
fn a_zero_loop_count_wraps_until_stopped() {
    let mut h = Harness::new(4096);
    tone(&mut h, "a", 3_000, A);
    tone(&mut h, "b", 3_000, B);
    let id = begin(&mut h, continuous(&["a", "b"], 0, AudioFade::IMMEDIATE));
    h.tick();
    let frames = 30_000;
    let output = play(&mut h, 64, frames);
    for (entry, frame) in (0..frames).step_by(3_000).enumerate() {
        let amplitude = if entry % 2 == 0 { A } else { B };
        spans(&output, &[(frame, frame + 3_000, amplitude)]);
    }
    assert_eq!(h.events.state(id), EventState::Playing);
    h.events.stop(id, AudioFade::linear(0.01)).unwrap();
    h.tick();
    h.render(544);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    level(&h.render(64), 0.0);
}

#[test]
fn a_stop_overrides_the_scheduled_entry_and_the_scheduled_fade_out() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 9_600, A);
    tone(&mut h, "b", 9_600, B);
    let id = begin(&mut h, continuous(&["a", "b"], 1, overlap()));
    h.tick();
    // The second entry is due 2,400 frames before it starts at 7,200.
    let output = play(&mut h, 64, 5_120);
    spans(&output, &[(0, 5_120, A)]);
    assert_eq!(h.events.instances[&id].spawned, 2);
    h.events.stop(id, AudioFade::linear(0.01)).unwrap();
    h.tick();
    let output = play(&mut h, 64, 4_800);
    assert!(output[0] > 0.9 * gain(A));
    spans(&output, &[(480, 4_800, 0.0)]);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn the_length_of_an_entry_follows_its_rate() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 9_600, A);
    tone(&mut h, "b", 9_600, B);
    let id = begin(&mut h, continuous(&["a", "b"], 1, AudioFade::IMMEDIATE));
    h.events.set_playback_rate(id, 2.0).unwrap();
    h.tick();
    let output = play(&mut h, 64, 9_700);
    spans(&output, &[(0, 4_790, A), (4_810, 9_590, B), (9_610, 9_700, 0.0)]);

    let mut h = Harness::new(256);
    tone(&mut h, "a", 9_600, A);
    tone(&mut h, "b", 9_600, B);
    let id = begin(&mut h, continuous(&["a", "b"], 1, AudioFade::IMMEDIATE));
    h.events.set_tempo(id, 2.0).unwrap();
    h.tick();
    assert_eq!(h.events.instances[&id].next_spawn, 0.1);
}

#[test]
fn a_key_off_ends_the_sequence_after_the_current_entry() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 24_000, A);
    tone(&mut h, "b", 24_000, B);
    let id = begin(&mut h, continuous(&["a", "b"], 1, AudioFade::IMMEDIATE));
    h.tick();
    let start = play(&mut h, 64, 4_800);
    h.events.key_off(id).unwrap();
    h.tick();
    let end = play(&mut h, 64, 20_000);
    spans(&start, &[(0, 4_800, A)]);
    spans(&end, &[(0, 19_200, A), (19_200, 20_000, 0.0)]);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_pause_holds_the_next_entry_back() {
    let mut h = Harness::new(4096);
    tone(&mut h, "a", 24_000, A);
    tone(&mut h, "b", 4_800, B);
    let id = begin(&mut h, continuous(&["a", "b"], 1, AudioFade::IMMEDIATE));
    h.tick();
    let before = play(&mut h, 64, 4_800);
    h.events.pause(id).unwrap();
    h.tick();
    let paused = play(&mut h, 64, 9_600);
    h.events.resume(id).unwrap();
    h.tick();
    let after = play(&mut h, 64, 24_500);
    spans(&before, &[(0, 4_800, A)]);
    spans(&paused, &[(0, 9_600, 0.0)]);
    spans(&after, &[(0, 19_200, A), (19_200, 24_000, B), (24_000, 24_500, 0.0)]);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_restart_begins_from_the_first_entry() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    tone(&mut h, "b", 4_800, B);
    let id = begin(&mut h, continuous(&["a", "b"], 1, overlap()));
    h.tick();
    play(&mut h, 64, 9_000);
    assert_eq!(h.events.state(id), EventState::Stopped);
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let output = play(&mut h, 64, 7_200);
    spans(&output, &[(0, 2_400, A), (4_800, 7_200, B)]);
}

#[test]
fn a_missing_entry_stops_the_sequence_with_its_error() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 9_600, A);
    let id = begin(&mut h, continuous(&["a", "nothing"], 1, AudioFade::IMMEDIATE));
    h.tick();
    play(&mut h, 64, 9_600);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(
        h.events.instances[&id]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("nothing"))
    );
    level(&h.render(64), 0.0);
}

#[test]
fn a_continuous_sequence_refuses_a_seek_and_a_loop_region() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    let id = begin(&mut h, continuous(&["a"], 1, AudioFade::IMMEDIATE));
    assert!(h.events.set_timeline_position(id, 0.01).is_err());

    let region = Some(acacia_audio_event_model::Region {
        name: "loop".into(),
        start: 0.0,
        end: 0.05,
    });
    let mut event = continuous(&["a"], 1, AudioFade::IMMEDIATE);
    event.timeline.loop_region = region.clone();
    let refusal = event.validate().unwrap_err().to_string();
    assert!(refusal.contains("loop region"), "{refusal}");
    let error = h.events.create(Arc::new(event)).unwrap_err().to_string();
    assert_eq!(error, refusal);

    let mut event = sequence(SequenceMode::Step, &["a"], &[], 1, AudioFade::IMMEDIATE);
    event.timeline.loop_region = region;
    assert!(h.events.create(Arc::new(event)).is_ok());
}

#[test]
fn a_playing_sequence_ticks_as_cheaply_as_a_nested_parent() {
    let mut nested = Harness::new(256);
    leaf(&mut nested, "x", B);
    begin(
        &mut nested,
        definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "x".into(),
            parameters: Default::default(),
        }),
    );
    nested.tick();
    nested.render(64);
    nested.tick();
    nested.render(64);
    let idle = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| nested.tick());

    let mut clips = Harness::new(256);
    tone(&mut clips, "a", 480_000, A);
    begin(&mut clips, continuous(&["a"], 1, overlap()));
    clips.tick();
    clips.render(64);
    clips.tick();
    clips.render(64);
    let stable = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| clips.tick());
    assert_eq!(stable.allocations, idle.allocations);
    level(&clips.render(64), A);

    let mut children = Harness::new(256);
    leaf(&mut children, "x", B);
    begin(
        &mut children,
        sequence(SequenceMode::Continuous, &[], &["x"], 1, AudioFade::IMMEDIATE),
    );
    children.tick();
    children.render(64);
    children.tick();
    children.render(64);
    let stable = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| children.tick());
    assert_eq!(stable.allocations, idle.allocations);
    level(&children.render(64), B);
}

#[test]
fn a_quantized_start_moves_every_entry() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 1_000, A);
    tone(&mut h, "b", 1_000, B);
    h.render(64);
    let event = Arc::new(continuous(&["a", "b"], 1, AudioFade::IMMEDIATE));
    let id = h.events.create(event).unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    assert_eq!(h.events.instances[&id].spawned, 2);
    let output = play(&mut h, 64, 26_000);
    // 120 bpm puts the next beat on sample 24,000, and 64 frames have played.
    spans(
        &output,
        &[
            (0, 23_936, 0.0),
            (23_936, 24_936, A),
            (24_936, 25_936, B),
            (25_936, 26_000, 0.0),
        ],
    );
}

#[test]
fn an_entry_still_loading_starts_late_and_moves_the_entries_after_it() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    tone(&mut h, "c", 4_800, C);
    let late = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&late);
    h.clips.insert("b".into(), late.clone());
    let id = begin(&mut h, continuous(&["a", "b", "c"], 1, AudioFade::IMMEDIATE));
    h.tick();
    let before = play(&mut h, 64, 9_600);
    spans(&before, &[(0, 4_800, A), (4_800, 9_600, 0.0)]);
    acacia_loader::engine::handle_set_loaded(&late, AudioClip::buffered(vec![B; 4_800].into(), 48_000, 1, 4_800, 0.1));
    h.tick();
    let after = play(&mut h, 64, 9_700);
    spans(&after, &[(0, 4_800, B), (4_800, 9_600, C), (9_600, 9_700, 0.0)]);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_marker_fires_on_the_sequence_timeline() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    tone(&mut h, "b", 4_800, B);
    let mut event = continuous(&["a", "b"], 1, AudioFade::IMMEDIATE);
    event.timeline.markers = vec![acacia_audio_event_model::Marker {
        name: "second".into(),
        position_seconds: 0.15,
    }];
    let id = begin(&mut h, event);
    h.tick();
    play(&mut h, 64, 9_600);
    let markers: Vec<_> = h
        .events
        .drain_notices()
        .filter(|notice| matches!(notice, PendingNotice::Marker(_)))
        .collect();
    assert_eq!(
        markers,
        [PendingNotice::Marker(AudioMarkerNotice {
            event: id,
            index: 0,
            dsp_sample: 7_200,
        })]
    );
}
