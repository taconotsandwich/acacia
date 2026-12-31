use acacia_audio_analysis::AudioEnvelopeMode;
use acacia_audio_analysis::AudioEnvelopeOptions;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::bus_bindings::AudioBusBindings;
use acacia_audio_mixer::event::bus_meters::AudioBusMeter;
use acacia_audio_mixer::event::bus_meters::AudioBusMeterInspection;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use super::bus_bindings::{play_on, sent_by_tick, volume_of};
use super::*;
use crate::live_update::AudioLiveEdit;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

/// A centred voice reaches each channel through the constant-power pan.
const CENTRE: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// How far one sine period's ripple may move a settled reading.
const TOLERANCE_DB: f32 = 0.05;

const PEAK: AudioEnvelopeOptions = AudioEnvelopeOptions {
    attack_ms: 0.0,
    release_ms: 1000.0,
    hop_size: 256,
    mode: AudioEnvelopeMode::Peak,
};
const RMS: AudioEnvelopeOptions = AudioEnvelopeOptions {
    attack_ms: 50.0,
    release_ms: 50.0,
    hop_size: 256,
    mode: AudioEnvelopeMode::Rms,
};

fn loudness(flags: AudioEventParameterFlags) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: "loudness".into(),
        kind: ParameterKind::Continuous {
            min: -100.0,
            max: 12.0,
            default: -100.0,
        },
        flags,
    }
}

fn meter(bus: &str, envelope: AudioEnvelopeOptions) -> AudioBusMeter {
    AudioBusMeter {
        bus: bus.into(),
        parameter: "loudness".into(),
        envelope,
    }
}

fn metered(bus: &str, envelope: AudioEnvelopeOptions) -> AudioBusBindings {
    AudioBusBindings {
        parameters: vec![loudness(AudioEventParameterFlags::GLOBAL)],
        meters: vec![meter(bus, envelope)],
        ..Default::default()
    }
}

/// A looping 1 kHz sine with one period of exactly 48 samples.
fn sine(amplitude: f32) -> AudioClip {
    let frames = 48_000;
    let samples: Vec<f32> = (0..frames)
        .map(|index| amplitude * (std::f32::consts::TAU * (index % 48) as f32 / 48.0).sin())
        .collect();
    AudioClip::buffered(samples.into(), 48_000, 1, frames as u64, 1.0)
}

fn play(h: &mut Harness, clip: &AudioClip, bus: &str) {
    let bus = h.mixer.find_bus(bus).unwrap();
    h.audio
        .play(
            clip,
            &AudioPlayOptions {
                bus,
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
}

fn render_blocks(h: &mut Harness, frames: usize, block: usize) -> Vec<f32> {
    let mut output = Vec::with_capacity(frames * 2);
    for _ in 0..frames / block {
        output.extend(h.render(block));
    }
    output
}

fn reading(h: &Harness) -> f32 {
    h.events.global_parameter("loudness").unwrap()
}

fn near(left: f32, right: f32) {
    assert!((left - right).abs() < TOLERANCE_DB, "{left} dB against {right} dB");
}

#[test]
fn a_known_tone_drives_the_expected_value() {
    for (clip, envelope, amplitude, expected_db) in [
        (constant_audio(48_000), PEAK, 0.5 * CENTRE, -9.03),
        (sine(0.25), PEAK, 0.25 * CENTRE, -15.05),
        (sine(0.25), RMS, 0.25 * CENTRE, -18.06),
    ] {
        let mut h = Harness::new();
        play(&mut h, &clip, "SFX");
        h.events.set_audio_bus_bindings(metered("SFX", envelope)).unwrap();
        h.tick();
        let output = render_blocks(&mut h, 48_000, 256);
        h.tick();

        // The tone is what the bus really carried, so the value comes from a known signal.
        let peak = output[output.len() / 2..]
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!((peak - amplitude).abs() < 1e-3, "{peak} against {amplitude}");
        near(reading(&h), expected_db);
        let row = &h.events.audio_bus_meter_inspection()[0];
        assert_eq!(row.level_db, Some(reading(&h)));
        assert!(row.started_envelope);
        assert_eq!(row.error, None);
    }
}

#[test]
fn the_reading_does_not_depend_on_block_size() {
    let read = |block: usize| {
        let mut h = Harness::new();
        play(&mut h, &sine(0.25), "SFX");
        h.events
            .set_audio_bus_bindings(metered("SFX", AudioEnvelopeOptions::default()))
            .unwrap();
        h.tick();
        render_blocks(&mut h, 12_288, block);
        let bus = h.mixer.find_bus("SFX").unwrap();
        let sample = h.mixer.envelope(bus).unwrap().dsp_sample;
        h.tick();
        (reading(&h), sample)
    };
    let (small, small_sample) = read(64);
    let (large, large_sample) = read(1024);
    assert_eq!(small_sample, large_sample);
    assert!((small - large).abs() < 1e-3, "{small} dB against {large} dB");
    assert!(small > -40.0 && small < -10.0, "{small}");
}

#[test]
fn the_reading_falls_after_the_voice_stops() {
    let mut h = Harness::new();
    let bus = h.mixer.find_bus("SFX").unwrap();
    h.audio
        .play(
            &constant_audio(4_800),
            &AudioPlayOptions {
                bus,
                ..Default::default()
            },
        )
        .unwrap();
    h.events
        .set_audio_bus_bindings(metered("SFX", AudioEnvelopeOptions::default()))
        .unwrap();
    h.tick();
    render_blocks(&mut h, 4_608, 256);
    h.tick();
    near(reading(&h), -9.03);
    render_blocks(&mut h, 48_000, 256);
    h.tick();
    assert!(reading(&h) < -60.0, "{}", reading(&h));
}

#[test]
fn silence_reads_the_bottom_of_the_range() {
    let mut h = Harness::new();
    h.events
        .set_audio_bus_bindings(AudioBusBindings {
            parameters: vec![AudioEventParameterInfo {
                kind: ParameterKind::Continuous {
                    min: -60.0,
                    max: 0.0,
                    default: 0.0,
                },
                ..loudness(AudioEventParameterFlags::GLOBAL)
            }],
            meters: vec![meter("SFX", AudioEnvelopeOptions::default())],
            ..Default::default()
        })
        .unwrap();
    h.tick();
    render_blocks(&mut h, 1024, 256);
    h.tick();
    assert_eq!(reading(&h), -60.0);
    assert!(h.events.audio_bus_meter_inspection()[0].level_db.unwrap() < -60.0);
}

#[test]
fn a_meter_costs_one_command_to_start_and_none_to_read() {
    let mut h = Harness::new();
    play_on(&mut h, "SFX");
    h.events
        .set_audio_bus_bindings(metered("SFX", AudioEnvelopeOptions::default()))
        .unwrap();
    assert_eq!(sent_by_tick(&mut h), 1);
    h.render(1024);
    assert_eq!(sent_by_tick(&mut h), 0);
    assert!(reading(&h) > -100.0);
    for _ in 0..16 {
        h.render(256);
        assert_eq!(sent_by_tick(&mut h), 0);
    }
}

#[test]
fn a_running_envelope_is_read_and_left_running() {
    let mut h = Harness::new();
    play_on(&mut h, "SFX");
    let bus = h.mixer.find_bus("SFX").unwrap();
    let theirs = AudioEnvelopeOptions {
        attack_ms: 0.0,
        ..Default::default()
    };
    h.mixer.start_envelope(bus, &theirs).unwrap();
    h.events.set_audio_bus_bindings(metered("SFX", RMS)).unwrap();
    assert_eq!(sent_by_tick(&mut h), 0);
    h.render(1024);
    h.tick();
    near(reading(&h), -9.03);
    assert!(!h.events.audio_bus_meter_inspection()[0].started_envelope);

    h.events.set_audio_bus_bindings(AudioBusBindings::default()).unwrap();
    assert_eq!(sent_by_tick(&mut h), 0);
    assert!(h.mixer.envelope_running(bus));
}

#[test]
fn a_replaced_table_stops_the_envelope_it_started() {
    let mut h = Harness::new();
    let bus = h.mixer.find_bus("SFX").unwrap();
    h.events
        .set_audio_bus_bindings(metered("SFX", AudioEnvelopeOptions::default()))
        .unwrap();
    h.tick();
    assert!(h.mixer.envelope_running(bus));

    // Still metering this bus, with other ballistics, swaps the analyzer.
    h.events.set_audio_bus_bindings(metered("SFX", PEAK)).unwrap();
    assert_eq!(sent_by_tick(&mut h), 2);
    assert!(h.mixer.envelope_running(bus));

    h.events.set_audio_bus_bindings(AudioBusBindings::default()).unwrap();
    assert_eq!(sent_by_tick(&mut h), 1);
    assert!(!h.mixer.envelope_running(bus));
    assert_eq!(sent_by_tick(&mut h), 0);
    // The parameter stays registered and keeps its last value.
    assert!(h.events.global_parameter("loudness").is_some());
}

#[test]
fn a_stopped_envelope_restarts() {
    let mut h = Harness::new();
    let bus = h.mixer.find_bus("SFX").unwrap();
    h.events
        .set_audio_bus_bindings(metered("SFX", AudioEnvelopeOptions::default()))
        .unwrap();
    h.tick();
    h.mixer.stop_envelope(bus).unwrap();
    assert!(!h.mixer.envelope_running(bus));
    h.tick();
    assert!(h.mixer.envelope_running(bus));
}

#[test]
fn bad_meters_are_rejected_by_name() {
    let labeled = AudioEventParameterInfo {
        name: "labeled".into(),
        kind: ParameterKind::Labeled {
            labels: vec!["a".into()],
            default: 0,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    };
    let second = AudioEventParameterInfo {
        name: "second".into(),
        ..loudness(AudioEventParameterFlags::GLOBAL)
    };
    let parameters = vec![loudness(AudioEventParameterFlags::GLOBAL), labeled, second];
    let named = |bus: &str, parameter: &str| AudioBusMeter {
        parameter: parameter.into(),
        ..meter(bus, AudioEnvelopeOptions::default())
    };
    let bad_hop = AudioBusMeter {
        envelope: AudioEnvelopeOptions {
            hop_size: 0,
            ..Default::default()
        },
        ..meter("SFX", AudioEnvelopeOptions::default())
    };
    let mut h = Harness::new();
    for (meters, expected) in [
        (vec![named("", "loudness")], "meters[0].bus"),
        (vec![named("SFX", "nothing")], "unknown parameter 'nothing'"),
        (vec![named("SFX", "labeled")], "must be continuous"),
        (vec![bad_hop], "meters[0].envelope"),
        (
            vec![named("SFX", "loudness"), named("SFX", "second")],
            "another meter already reads it",
        ),
        (
            vec![named("SFX", "loudness"), named("UI", "loudness")],
            "another meter already writes this parameter",
        ),
    ] {
        let table = AudioBusBindings {
            parameters: parameters.clone(),
            meters,
            ..Default::default()
        };
        let error = h.events.set_audio_bus_bindings(table).unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }

    // The global-scope rule covers a meter's parameter too.
    let error = h
        .events
        .set_audio_bus_bindings(AudioBusBindings {
            parameters: vec![loudness(AudioEventParameterFlags::OWNER)],
            meters: vec![meter("SFX", AudioEnvelopeOptions::default())],
            ..Default::default()
        })
        .unwrap_err()
        .to_string();
    assert!(error.contains("must read a global parameter"), "{error}");
}

#[test]
fn an_unknown_bus_reports_on_its_row() {
    let mut h = Harness::new();
    h.events
        .set_audio_bus_bindings(metered("Nowhere", AudioEnvelopeOptions::default()))
        .unwrap();
    assert_eq!(sent_by_tick(&mut h), 0);
    let error = h.events.audio_bus_meter_error(0).unwrap().unwrap();
    assert!(error.contains("Nowhere"), "{error}");
    assert_eq!(h.events.audio_bus_meter_error(1), None);
    assert_eq!(reading(&h), -100.0);

    h.events
        .set_audio_bus_bindings(metered("SFX", AudioEnvelopeOptions::default()))
        .unwrap();
    h.tick();
    assert_eq!(h.events.audio_bus_meter_error(0), Some(None));
}

#[test]
fn a_binding_follows_the_meter_in_the_same_frame() {
    let mut h = Harness::new();
    play(&mut h, &constant_audio(48_000), "SFX");
    let duck = Automation::new("loudness", volume_of("Music"), vec![(-100.0, 1.0), (0.0, 0.0)]).unwrap();
    h.events
        .set_audio_bus_bindings(AudioBusBindings {
            bindings: vec![duck],
            ..metered("SFX", PEAK)
        })
        .unwrap();
    h.tick();
    render_blocks(&mut h, 4_096, 256);
    h.tick();
    let music = h.mixer.find_bus("Music").unwrap();
    let volume = h.mixer.bus_volume(music).unwrap();
    assert!(
        (volume - (-reading(&h) / 100.0)).abs() < 1e-5,
        "{volume} at {} dB",
        reading(&h)
    );
    assert!(volume < 0.2, "{volume}");
}

#[test]
fn a_read_only_parameter_takes_the_meter_and_still_refuses_the_game() {
    let mut h = Harness::new();
    play(&mut h, &constant_audio(48_000), "SFX");
    h.events
        .set_audio_bus_bindings(AudioBusBindings {
            parameters: vec![loudness(
                AudioEventParameterFlags::GLOBAL | AudioEventParameterFlags::READ_ONLY,
            )],
            ..metered("SFX", PEAK)
        })
        .unwrap();
    h.tick();
    render_blocks(&mut h, 1024, 256);
    h.tick();
    near(reading(&h), -9.03);
    assert!(h.events.set_global_parameter("loudness", 0.0).is_err());
}

#[test]
fn a_velocity_parameter_moves_at_its_velocity() {
    let mut h = Harness::new();
    play(&mut h, &constant_audio(48_000), "SFX");
    h.events
        .set_audio_bus_bindings(AudioBusBindings {
            parameters: vec![loudness(
                AudioEventParameterFlags::GLOBAL | AudioEventParameterFlags::VELOCITY,
            )],
            ..metered("SFX", PEAK)
        })
        .unwrap();
    h.events.set_global_parameter_velocity("loudness", 10.0).unwrap();
    h.tick();
    render_blocks(&mut h, 4_800, 256);
    h.tick();
    // A tenth of a second at ten units a second, well short of the reading.
    let moved = reading(&h) + 100.0;
    assert!(moved > 0.0 && moved <= 1.001, "{moved}");
}

#[test]
fn replay_matches_the_metered_render() {
    let mut h = Harness::new();
    play(&mut h, &sine(0.25), "SFX");
    let capture = h.audio.capture_commands(Default::default()).unwrap();
    let duck = Automation::new("loudness", volume_of("SFX"), vec![(-100.0, 1.0), (0.0, 0.25)]).unwrap();
    h.events
        .set_audio_bus_bindings(AudioBusBindings {
            bindings: vec![duck],
            ..metered("SFX", AudioEnvelopeOptions::default())
        })
        .unwrap();
    h.tick();
    let mut expected = h.render(256);
    for _ in 0..8 {
        h.tick();
        expected.extend(h.render(1024));
    }
    h.events.set_audio_bus_bindings(AudioBusBindings::default()).unwrap();
    h.tick();
    expected.extend(h.render(1024));
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
    drop(h);

    let mut replay = AudioCommandReplay::new(log, &AudioMemory::default()).unwrap();
    let mut samples = Vec::new();
    while !replay.is_finished() {
        let mut block = vec![0.0; 37 * usize::from(replay.channels())];
        let frames = replay.render(&mut block).unwrap();
        samples.extend_from_slice(&block[..frames * usize::from(replay.channels())]);
    }
    assert_eq!(samples, expected);
}

#[test]
fn a_metered_bus_costs_the_callback_no_allocation() {
    let mut h = Harness::new();
    play_on(&mut h, "SFX");
    h.tick();
    h.render(256);
    let mut output = [0.0; 512];
    let idle = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    h.events
        .set_audio_bus_bindings(metered("SFX", AudioEnvelopeOptions::default()))
        .unwrap();
    h.tick();
    h.drain();
    let reading = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    assert_eq!(reading.allocations, idle.allocations);
    assert_eq!(reading.deallocations, idle.deallocations);
    assert_eq!(reading.allocations, 0);
}

#[test]
fn a_table_without_meters_still_loads_and_meters_round_trip() {
    let table: AudioBusBindings = serde_json::from_str(r#"{"parameters":[],"bindings":[]}"#).unwrap();
    assert!(table.meters.is_empty());

    let row: AudioBusMeter = serde_json::from_str(r#"{"bus":"SFX","parameter":"loudness"}"#).unwrap();
    assert_eq!(row.envelope, AudioEnvelopeOptions::default());

    let table = metered("SFX", RMS);
    let text = serde_json::to_string(&table).unwrap();
    assert_eq!(serde_json::from_str::<AudioBusBindings>(&text).unwrap(), table);
}

#[test]
fn inspection_lists_meters_and_live_edits_reach_them() {
    let mut h = Harness::new();
    let edit: AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "sync",
        "edit": {
            "operation": "set_bus_bindings",
            "bindings": metered("Nowhere", AudioEnvelopeOptions::default()),
        },
    }))
    .unwrap();
    let mut context = crate::AudioLiveContext {
        audio: &mut h.audio,
        mixer: &mut h.mixer,
        events: Some(&mut h.events),
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    edit.apply(&mut context).unwrap();
    h.tick();
    let rows: Vec<AudioBusMeterInspection> = h.events.audio_bus_meter_inspection();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].bus, "Nowhere");
    assert_eq!(rows[0].parameter, "loudness");
    assert_eq!(rows[0].level_db, None);
    assert!(!rows[0].started_envelope);
    assert!(rows[0].error.as_deref().unwrap().contains("Nowhere"));
    let inspection = AudioInspection::capture(&h.audio, &h.mixer, Some(&h.events), None)
        .sync
        .unwrap();
    assert_eq!(inspection.bus_meters, rows);
}
