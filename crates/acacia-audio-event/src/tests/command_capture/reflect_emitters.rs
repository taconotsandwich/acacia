//! One voice heard from several places, checked by what reaches the output.

use acacia_audio_device::state::reflect::AudioStateBoundary2Internal as _;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_spatial::schema::AudioReflectSettings;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::spatial::listeners::AudioListener;
use std::collections::{HashMap, HashSet};

use super::*;
use acacia_audio_spatial::spatial::rooms::emitters::VoiceEmitter;
use acacia_audio_spatial::{schema::MultiPositionEmitter, schema::MultiPositionMode};

const PLACES: [Vec3; 4] = [
    Vec3::new(1.3, 0.7, -0.4),
    Vec3::new(-3.5, 1.1, 2.0),
    Vec3::new(3.0, -1.0, 1.5),
    Vec3::new(-0.5, 2.0, -3.0),
];
/// Ahead of and behind the listener's walk, so its panning never moves.
const ALONG: [Vec3; 2] = [Vec3::new(0.0, 0.0, -3.0), Vec3::new(0.0, 0.0, 3.0)];
/// Either side of the listener's walk, so its panning flips at the midpoint.
const ACROSS: [Vec3; 2] = [Vec3::new(-3.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
const STEPS: usize = 100;
const STEP_FRAMES: usize = 64;

fn off() -> AudioReflectSettings {
    AudioReflectSettings::default()
}

fn refresh(scene: &mut Scene) {
    scene.run.audio.update_room_paths(&scene.graph);
    scene.update();
}

fn emit(scene: &mut Scene, voice: VoiceId, positions: &[Vec3], mode: MultiPositionMode) {
    let emitter = MultiPositionEmitter {
        positions: positions.to_vec(),
        mode,
    };
    let placed = VoiceEmitter::placed(&emitter, Vec3::ZERO, Quat::IDENTITY).unwrap();
    scene
        .run
        .audio
        .set_voice_emitters(HashMap::from([(voice, placed)]));
    refresh(scene);
}

fn place_listener(scene: &Scene, position: Vec3) {
    scene
        .run
        .audio
        .set_listener(
            0,
            Some(AudioListener {
                state: ListenerState {
                    position,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
}

/// A listener walking between `positions`, one metre either side of the midpoint.
fn walkway(positions: [Vec3; 2], step: usize) -> Vec3 {
    let along = (positions[1] - positions[0]).normalize();
    along * (step as f32 / STEPS as f32 * 2.0 - 1.0)
}

/// What a steady 0.5 sounds like from all of `positions`, from the geometry alone.
fn heard(listener: Vec3, positions: &[Vec3]) -> (f32, f32) {
    positions
        .iter()
        .fold((0.0, 0.0), |(left, right), position| {
            let arrival = arrival_at(listener, *position, 0, 0.0);
            (
                left + 0.5 * arrival.gain * arrival.pan.0,
                right + 0.5 * arrival.gain * arrival.pan.1,
            )
        })
}

fn assert_heard(sample: (f32, f32), wanted: (f32, f32), context: &str) {
    assert!(
        (sample.0 - wanted.0).abs() < 1e-4 && (sample.1 - wanted.1).abs() < 1e-4,
        "{context}: {sample:?} != {wanted:?}"
    );
}

fn plain(listener: Vec3, positions: &[Vec3], frames: usize) -> Vec<f32> {
    let mut scene = Scene::new(off(), 0.0);
    place_listener(&scene, listener);
    for position in positions {
        scene.play(&steady(), *position, true);
    }
    scene.run.render(frames);
    std::mem::take(&mut scene.run.samples)
}

fn assert_samples_match(actual: &[f32], expected: &[f32], tolerance: f32, context: &str) {
    assert_eq!(actual.len(), expected.len(), "{context}");
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{context}: sample {index}: {actual} != {expected}"
        );
    }
}

/// The biggest change between neighbouring samples of one channel, and the frame
/// it lands on.
fn largest_step(samples: &[f32]) -> (f32, usize) {
    let mut largest = (0.0, 0);
    for frame in 1..samples.len() / 2 {
        let (before, now) = (at(samples, frame - 1), at(samples, frame));
        let step = (now.0 - before.0).abs().max((now.1 - before.1).abs());
        if step > largest.0 {
            largest = (step, frame);
        }
    }
    largest
}

fn step_within(samples: &[f32], frames: std::ops::Range<usize>) -> f32 {
    largest_step(&samples[frames.start * 2..frames.end * 2]).0
}

#[test]
fn every_position_sums_as_the_geometry_predicts() {
    for count in 1..=PLACES.len() {
        let positions = &PLACES[..count];
        let mut scene = Scene::new(off(), 0.0);
        let voice = scene.play(&steady(), Vec3::ZERO, true);
        emit(&mut scene, voice, positions, MultiPositionMode::MultiSource);
        assert_eq!(scene.run.audio.voice_reflections(voice).len(), count - 1);
        scene.run.render(256);

        let wanted = heard(LISTENER, positions);
        assert!(wanted.0.abs() + wanted.1.abs() > 0.05);
        for frame in [0, 1, 63, 64, 255] {
            assert_heard(
                at(&scene.run.samples, frame),
                wanted,
                &format!("{count} positions, frame {frame}"),
            );
        }
        assert_samples_match(
            &scene.run.samples,
            &plain(LISTENER, positions, 256),
            1e-5,
            &format!("{count} plain voices"),
        );
    }
}

#[test]
fn one_position_at_the_voice_is_the_plain_voice_to_the_bit() {
    let reference = bits(&plain_render(|_, _| {}));
    for mode in [
        MultiPositionMode::SingleSource,
        MultiPositionMode::MultiSource,
    ] {
        let emitted = plain_render(|scene, voice| {
            emit(scene, voice, &[SOURCE], mode);
            assert_eq!(scene.run.audio.voice_paths(voice), Default::default());
            assert!(scene.run.audio.voice_reflections(voice).is_empty());
        });
        assert_eq!(bits(&emitted), reference);
    }
}

#[test]
fn a_single_source_sounds_from_the_position_nearest_the_listener() {
    let mut scene = Scene::new(off(), 0.0);
    let voice = scene.play(&steady(), Vec3::ZERO, true);
    emit(&mut scene, voice, &ALONG, MultiPositionMode::SingleSource);
    assert!(scene.run.audio.voice_reflections(voice).is_empty());
    let near_first = Vec3::new(1.0, 0.0, -2.0);
    place_listener(&scene, near_first);
    refresh(&mut scene);
    scene.run.render(128);
    assert_samples_match(
        &scene.run.samples,
        &plain(near_first, &ALONG[..1], 128),
        1e-5,
        "nearest the first",
    );

    scene.run.samples.clear();
    let near_second = Vec3::new(1.0, 0.0, 2.0);
    place_listener(&scene, near_second);
    refresh(&mut scene);
    scene.run.render(128);
    assert_samples_match(
        &scene.run.samples,
        &plain(near_second, &ALONG[1..], 128),
        1e-5,
        "nearest the second",
    );
    assert!(scene.run.audio.voice_reflections(voice).is_empty());
}

/// A single-source voice as a listener walks `positions`' midpoint.
fn walked_single_source(positions: [Vec3; 2]) -> (Vec<f32>, Vec<Vec3>) {
    let mut scene = Scene::new(off(), 0.0);
    let voice = scene.play(&steady(), Vec3::ZERO, true);
    place_listener(&scene, walkway(positions, 0));
    emit(
        &mut scene,
        voice,
        &positions,
        MultiPositionMode::SingleSource,
    );
    let mut offsets = Vec::new();
    for step in 0..=STEPS {
        place_listener(&scene, walkway(positions, step));
        refresh(&mut scene);
        offsets.push(scene.run.audio.voice_paths(voice).0[0].unwrap().offset);
        scene.run.render(STEP_FRAMES);
    }
    (std::mem::take(&mut scene.run.samples), offsets)
}

#[test]
fn a_single_source_crossing_along_its_positions_stays_on_the_walking_slope() {
    let (samples, offsets) = walked_single_source(ALONG);
    assert_eq!(offsets[STEPS / 2 - 1], ALONG[0]);
    assert_eq!(offsets[STEPS / 2 + 1], ALONG[1]);
    let crossing = STEPS / 2 * STEP_FRAMES;
    let at_midpoint = step_within(&samples, crossing - 2..crossing + STEP_FRAMES + 2);
    let walking = step_within(&samples, 0..2 * STEP_FRAMES + 2);
    assert!(at_midpoint > 0.0 && walking > 0.0);
    assert!(at_midpoint <= walking, "{at_midpoint} > {walking}");
}

#[test]
fn a_single_source_flipping_sides_matches_a_voice_moved_there() {
    let (samples, offsets) = walked_single_source(ACROSS);
    assert_eq!(offsets[STEPS / 2 - 1], ACROSS[0]);
    assert_eq!(offsets[STEPS / 2 + 1], ACROSS[1]);

    let mut moved = Scene::new(off(), 0.0);
    let voice = moved.play(&steady(), ACROSS[0], true);
    for (step, offset) in offsets.iter().enumerate() {
        place_listener(&moved, walkway(ACROSS, step));
        moved
            .run
            .audio
            .try_send(AudioCommand::SetVoicePosition {
                voice_id: voice,
                position: *offset,
                source_rotation: None,
            })
            .unwrap();
        moved.run.render(STEP_FRAMES);
    }
    assert_samples_match(&samples, &moved.run.samples, 1e-5, "a moved plain voice");
}

/// A multi-source voice as a listener walks `positions`' midpoint. Every frame
/// must hold both positions' sum for where the listener stands then, and the
/// tap must stay one tap, however the two trade roles.
fn walk_multi_source(positions: [Vec3; 2]) -> Vec<f32> {
    let mut scene = Scene::new(off(), 0.0);
    let voice = scene.play(&steady(), Vec3::ZERO, true);
    place_listener(&scene, walkway(positions, 0));
    emit(
        &mut scene,
        voice,
        &positions,
        MultiPositionMode::MultiSource,
    );
    let mut names = HashSet::new();
    for step in 0..=STEPS {
        let listener = walkway(positions, step);
        place_listener(&scene, listener);
        refresh(&mut scene);
        let taps = scene.run.audio.voice_reflections(voice);
        assert_eq!(taps.len(), 1, "step {step}");
        names.insert(taps[0].id);
        scene.run.render(STEP_FRAMES);
        let wanted = heard(listener, &positions);
        for frame in [0, STEP_FRAMES - 1] {
            let frame = step * STEP_FRAMES + frame;
            assert_heard(
                at(&scene.run.samples, frame),
                wanted,
                &format!("step {step}, frame {frame}"),
            );
        }
    }
    assert_eq!(names.len(), 1, "the tap keeps its name across the midpoint");
    std::mem::take(&mut scene.run.samples)
}

#[test]
fn positions_trading_roles_leave_the_sum_unbroken() {
    for positions in [ALONG, ACROSS] {
        let samples = walk_multi_source(positions);
        let crossing = STEPS / 2 * STEP_FRAMES;
        let at_midpoint = step_within(&samples, crossing - 2..crossing + STEP_FRAMES + 2);
        let walking = step_within(&samples, 0..2 * STEP_FRAMES + 2);
        assert!(at_midpoint <= walking, "{at_midpoint} > {walking}");
    }
}

#[test]
fn replay_renders_an_emitter_at_any_block_size() {
    for mode in [
        MultiPositionMode::SingleSource,
        MultiPositionMode::MultiSource,
    ] {
        let mut scene = Scene::new(off(), 0.0);
        let capture = scene
            .run
            .audio
            .capture_commands(Default::default())
            .unwrap();
        let voice = scene.play(&steady(), Vec3::ZERO, true);
        place_listener(&scene, walkway(ACROSS, 0));
        emit(&mut scene, voice, &ACROSS, mode);
        for step in (0..=STEPS).step_by(10) {
            place_listener(&scene, walkway(ACROSS, step));
            refresh(&mut scene);
            scene.run.render(STEP_FRAMES);
        }
        assert!(scene.run.samples.iter().any(|sample| *sample != 0.0));
        let log = checkpoint::finish(scene.run, capture);
        let names: Vec<_> = log
            .commands
            .iter()
            .map(|command| format!("{:?}", command.command))
            .filter(|command| command.contains("Unavailable"))
            .collect();
        assert_eq!(names, Vec::<String>::new(), "every command must replay");
    }
}

#[test]
fn reflections_mirror_the_position_the_listener_is_nearest() {
    let far_side = Vec3::new(4.0, -2.0, -3.5);
    let mut scene = Scene::new(settings(1), 0.0);
    let voice = scene.play(&impulse(), Vec3::ZERO, false);
    let positions = [far_side, SOURCE];
    emit(
        &mut scene,
        voice,
        &positions,
        MultiPositionMode::SingleSource,
    );
    assert_eq!(scene.run.audio.voice_reflections(voice).len(), 6);
    let expected = arrivals(1, 0.0);
    scene.run.render(expected.last().unwrap().frame + 64);
    let unit = direct_unit(&scene.run.samples);
    for arrival in &expected {
        let wanted = arrival.gain * unit;
        let sample = magnitude(at(&scene.run.samples, arrival.frame));
        assert!(
            (sample - wanted).abs() < wanted * 1e-3,
            "frame {}: {sample} != {wanted}",
            arrival.frame
        );
    }
}

#[test]
fn the_other_positions_join_the_reflections_under_names_of_their_own() {
    let mut scene = Scene::new(settings(1), 0.0);
    let voice = scene.play(&steady(), Vec3::ZERO, true);
    let positions = [Vec3::new(4.0, -2.0, -3.5), SOURCE];
    emit(
        &mut scene,
        voice,
        &positions,
        MultiPositionMode::MultiSource,
    );
    let taps = scene.run.audio.voice_reflections(voice);
    assert_eq!(taps.len(), 7);
    let names: HashSet<_> = taps.iter().map(|tap| tap.id).collect();
    assert_eq!(names.len(), 7);
    assert_eq!(taps.iter().filter(|tap| tap.delay_frames == 0).count(), 1);
}

fn reserved(scene: &Scene) -> u64 {
    scene.run.audio.memory().usage(None).reserved_bytes
}

fn slots_in_use(scene: &Scene) -> usize {
    let voices = scene.run.mixer.active_voices.iter();
    voices.filter(|voice| voice.physical_slot.is_some()).count()
}

#[test]
fn every_position_costs_one_voice() {
    let one_slot = AudioConfig {
        physical_voices: 1,
        virtual_voices: 4,
        ..config()
    };

    let mut plain = Scene::with_config(one_slot.clone(), off(), 0.0);
    let before = reserved(&plain);
    for position in PLACES {
        plain.play(&steady(), position, true);
    }
    plain.run.render(256);
    let plain_bytes = reserved(&plain) - before;
    assert_eq!(plain.run.mixer.active_voices.len(), PLACES.len());
    assert_eq!(slots_in_use(&plain), 1);
    // One slot holds one of the four, so that one is all there is to hear.
    assert_heard(
        at(&plain.run.samples, 255),
        heard(LISTENER, &PLACES[..1]),
        "the voice in the slot",
    );

    let mut emitted = Scene::with_config(one_slot, off(), 0.0);
    let before = reserved(&emitted);
    let voice = emitted.play(&steady(), Vec3::ZERO, true);
    emit(&mut emitted, voice, &PLACES, MultiPositionMode::MultiSource);
    emitted.run.render(256);
    let emitted_bytes = reserved(&emitted) - before;
    assert_eq!(emitted.run.mixer.active_voices.len(), 1);
    assert_eq!(slots_in_use(&emitted), 1);
    // The same slot, and all four positions in it.
    assert_heard(
        at(&emitted.run.samples, 255),
        heard(LISTENER, &PLACES),
        "every position in the slot",
    );

    // One voice's share of the budget, and the first tap's storage on top. A
    // further voice would cost as much again, a further position nothing here.
    let one_voice = plain_bytes / PLACES.len() as u64;
    assert_eq!(plain_bytes % PLACES.len() as u64, 0);
    assert!(emitted_bytes >= one_voice, "{emitted_bytes} < {one_voice}");
    assert!(
        emitted_bytes < one_voice * 2,
        "{emitted_bytes} against {one_voice} a voice"
    );
}
