//! A capture started while taps are sounding replays what they still hold.

use acacia_audio_core::AudioMemory;
use acacia_audio_device::command_capture::AudioCommandCapture;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::state::reflect::AudioStateBoundary2Internal as _;
use acacia_audio_spatial::schema::AudioReflectSettings;
use std::collections::HashMap;

use super::*;
use acacia_audio_mixer::mixer::state::render::reflections::checkpoint::RecordedReflections;
use acacia_audio_spatial::spatial::rooms::emitters::VoiceEmitter;
use acacia_audio_spatial::{schema::MultiPositionEmitter, schema::MultiPositionMode};

fn capture(scene: &Scene) -> AudioCommandCapture {
    scene
        .run
        .audio
        .capture_commands(Default::default())
        .unwrap()
}

fn recorded(log: AudioCommandCaptureLog) -> RecordedReflections {
    log.checkpoint
        .expect("the capture began with a checkpoint")
        .reflections
        .expect("taps were sounding when the capture began")
}

fn gliding_scene() -> Scene {
    let mut scene = Scene::new(settings(2), 0.0);
    let voice = scene.play(&clip(), SOURCE, true);
    scene.update();
    scene.run.render(1_009);
    scene
        .run
        .audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: voice,
            position: Vec3::new(-2.0, 1.0, 1.5),
            source_rotation: None,
        })
        .unwrap();
    scene.update();
    scene.run.render(31);
    scene
}

#[test]
fn a_capture_mid_tail_replays_the_arrivals_still_on_their_way() {
    let expected = arrivals(2, 0.0);
    let frames = expected.last().unwrap().frame + 64;
    let middle = expected[expected.len() / 2].frame;
    let mut scene = Scene::new(settings(2), 0.0);
    scene.play(&impulse(), SOURCE, false);
    scene.update();
    scene.run.render(middle);
    let unit = direct_unit(&scene.run.samples);
    let capture = capture(&scene);
    scene.run.samples.clear();
    scene.run.render(frames - middle);
    let later: Vec<_> = expected
        .iter()
        .filter(|arrival| arrival.frame >= middle)
        .collect();
    assert!(later.len() >= 12, "{}", later.len());
    for arrival in later {
        let sample = at(&scene.run.samples, arrival.frame - middle);
        let wanted = arrival.gain * unit;
        assert!(
            (magnitude(sample) - wanted).abs() < wanted * 1e-3,
            "frame {}: {} != {wanted}",
            arrival.frame,
            magnitude(sample)
        );
    }
    let reflections = recorded(checkpoint::finish(scene.run, capture));
    assert!(reflections.lines.iter().any(|line| line.written));
}

#[test]
fn a_capture_mid_glide_replays_each_tap_from_where_it_had_got_to() {
    let mut scene = gliding_scene();
    let capture = capture(&scene);
    scene.run.samples.clear();
    scene.run.render(1_009);
    let reflections = recorded(checkpoint::finish(scene.run, capture));
    assert!(
        reflections
            .lines
            .iter()
            .flat_map(|line| &line.taps)
            .any(|tap| tap.delay != tap.target_delay)
    );
}

#[test]
fn a_capture_mid_fade_replays_the_taps_on_their_way_out() {
    let mut scene = Scene::new(settings(2), 0.0);
    scene.play(&clip(), SOURCE, true);
    scene.update();
    scene.run.render(1_009);
    let mut off = settings(2);
    off.enabled = false;
    scene.run.audio.set_reflection_settings(off).unwrap();
    scene.update();
    scene.run.render(100);
    let capture = capture(&scene);
    scene.run.samples.clear();
    scene.run.render(1_009);
    let reflections = recorded(checkpoint::finish(scene.run, capture));
    let fading = reflections
        .lines
        .iter()
        .flat_map(|line| &line.taps)
        .filter(|tap| tap.target_level == 0.0 && tap.level > 0.0 && tap.level < 1.0);
    assert_eq!(fading.count(), 24);
}

#[test]
fn a_capture_mid_sum_replays_every_position() {
    let positions = [
        Vec3::new(1.3, 0.7, -0.4),
        Vec3::new(-3.5, 1.1, 2.0),
        Vec3::new(3.0, -1.0, 1.5),
    ];
    let mut scene = Scene::new(AudioReflectSettings::default(), 0.0);
    let voice = scene.play(&steady(), Vec3::ZERO, true);
    let emitter = MultiPositionEmitter {
        positions: positions.to_vec(),
        mode: MultiPositionMode::MultiSource,
    };
    let placed = VoiceEmitter::placed(&emitter, Vec3::ZERO, Quat::IDENTITY).unwrap();
    scene
        .run
        .audio
        .set_voice_emitters(HashMap::from([(voice, placed)]));
    scene.run.audio.update_room_paths(&scene.graph);
    scene.update();
    scene.run.render(1_009);
    let capture = capture(&scene);
    scene.run.samples.clear();
    scene.run.render(1_009);
    let reflections = recorded(checkpoint::finish(scene.run, capture));
    let taps: usize = reflections.lines.iter().map(|line| line.taps.len()).sum();
    assert_eq!(taps, positions.len() - 1);
}

#[test]
fn a_record_that_cannot_render_is_refused() {
    let mut scene = gliding_scene();
    let capture = capture(&scene);
    scene.run.render(64);
    capture.stop();
    let good = recorded(capture.snapshot());
    let memory = AudioMemory::default();
    let slots = good.lines.len();
    good.clone().prepare(slots, 64, &memory).unwrap();
    assert!(good.clone().prepare(slots + 1, 64, &memory).is_err());
    assert!(good.clone().prepare(slots, 1 << 20, &memory).is_err());

    let index = good.lines.iter().position(|line| line.written).unwrap();
    let refused = |change: &dyn Fn(&mut RecordedReflections)| {
        let mut record = good.clone();
        change(&mut record);
        record.prepare(slots, 64, &memory).is_err()
    };
    assert!(refused(&|record| record.limits.slots = 0));
    assert!(refused(&|record| {
        record.lines.pop();
    }));
    assert!(refused(&|record| {
        let entry = record.entries[0].clone();
        record.entries = vec![entry; record.limits.entries as usize + 1];
    }));
    assert!(refused(&|record| record.entries[0].taps[0].listener = 255));
    assert!(refused(&|record| record.lines[index].write = usize::MAX));
    assert!(refused(&|record| {
        record.lines[index].samples.pop();
    }));
    assert!(refused(&|record| record.lines[index].samples[0] = f32::NAN));
    assert!(refused(&|record| record.lines[index].taps[0].delay = -1.0));
    assert!(refused(&|record| {
        record.lines[index].taps[0].target_delay = record.limits.delay_frames as f32 + 1.0;
    }));
    assert!(refused(&|record| record.lines[index].taps[0].level = 1.5));
    assert!(refused(
        &|record| record.lines[index].taps[0].target_level = 0.5
    ));
    assert!(refused(&|record| record.lines[index].taps[0].listener = 255));
    assert!(refused(
        &|record| record.lines[index].taps[0].filter.gain = 2.0
    ));
    assert!(refused(&|record| {
        let more = record.lines[index].taps[0].clone();
        record.lines[index].taps = vec![more; record.limits.taps as usize + 1];
    }));
}
