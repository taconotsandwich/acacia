#[cfg(feature = "ffi")]
use super::*;
#[cfg(feature = "ffi")]
use acacia_audio_device::AudioInput;
use acacia_audio_device::AudioInputMonitorOptions;
#[cfg(feature = "ffi")]
use acacia_audio_device::AudioInputSession;
use acacia_audio_mixer::input::drift::AudioInputDriftOptions;
use acacia_audio_mixer::input::drift::{DriftController, DriftMeter};

#[test]
fn independent_clocks_stay_bounded_for_ten_minutes() {
    for rate in [44_100, 48_000, 96_000] {
        for ppm in [-750.0, -100.0, 100.0, 750.0] {
            let target = rate / 50;
            let meter = DriftMeter::new(AudioInputDriftOptions::default(), target);
            let mut controller = DriftController::default();
            let mut queued = f64::from(target);
            let block = 480;
            let dt = block as f64 / 48_000.0;
            let mut previous = 0.0;
            for tick in 0..60_000 {
                let correction = controller.update(
                    &meter,
                    queued as usize,
                    rate,
                    block,
                    48_000,
                    tick * block as u64,
                );
                assert!(correction.abs() <= 1000.0);
                assert!((correction - previous).abs() <= 5.000001);
                queued += f64::from(rate) * dt * (ppm - correction) / 1_000_000.0;
                assert!(
                    queued > f64::from(target) * 0.5 && queued < f64::from(target) * 1.5,
                    "rate={rate} ppm={ppm} queued={queued}"
                );
                previous = correction;
            }
            assert!(
                (queued - f64::from(target)).abs() < 2.0,
                "queue {queued}, target {target}"
            );
            assert!(
                (previous - ppm).abs() < 40.0,
                "correction {previous}, drift {ppm}"
            );
        }
    }
}

#[test]
fn callback_jitter_is_filtered_and_a_clock_break_resets_the_controller() {
    let meter = DriftMeter::new(AudioInputDriftOptions::default(), 960);
    let mut controller = DriftController::default();
    let mut correction: f64 = 0.0;
    for tick in 0..10_000 {
        let queued = if tick % 2 == 0 { 720 } else { 1200 };
        correction = controller.update(&meter, queued, 48_000, 480, 48_000, tick * 480);
        assert!(
            correction.abs() < 80.0,
            "jitter changed rate by {correction} ppm"
        );
    }
    assert!(correction.abs() < 60.0);
    for tick in 10_000..10_500 {
        correction = controller.update(&meter, 2400, 48_000, 480, 48_000, tick * 480);
    }
    meter.publish(correction as f32, 2400);
    assert!(meter.read().limited);
    let reset = controller.update(&meter, 960, 48_000, 480, 48_000, 20_000 * 480);
    assert_eq!(reset, 0.0);
}

#[test]
fn monitor_correction_reaches_rendering_without_callback_allocations() {
    let mut rig = super::monitor::rig(48_000, 1);
    let options = AudioInputMonitorOptions::default();
    let voice = rig.input.monitor(&mut rig.audio, &options).unwrap();
    rig.apply_commands();
    rig.writer.write(&[0.25; 1200]);
    let mut out = [0.0; 480];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for _ in 0..200 {
            rig.mixer.render(&mut out, 480, 1, 48_000);
            rig.mixer.advance_clock(480);
            rig.writer.write(&[0.25; 481]);
        }
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let status = rig.input.monitor_drift().unwrap();
    assert_eq!(status.target_frames, 960);
    assert!(status.correction_ppm > 500.0, "{status:?}");
    assert!(status.correction_ppm <= 1000.0);
    assert_eq!(rig.input.diagnostics().monitor_underrun_frames, 0);
    assert_eq!(rig.input.diagnostics().monitor_overflow_frames, 0);
    assert!(out.iter().all(|value| (*value - 0.25).abs() < 0.001));
    assert_eq!(rig.input.monitor_voice(), Some(voice));
}

#[test]
fn invalid_or_rejected_replacement_keeps_the_current_monitor() {
    let mut rig = super::monitor::rig(48_000, 1);
    let options = AudioInputMonitorOptions::default();
    let voice = rig.input.monitor(&mut rig.audio, &options).unwrap();
    rig.apply_commands();
    for drift in [
        AudioInputDriftOptions {
            max_correction_ppm: f32::NAN,
            ..Default::default()
        },
        AudioInputDriftOptions {
            max_correction_ppm: 0.0,
            ..Default::default()
        },
        AudioInputDriftOptions {
            response_seconds: f32::INFINITY,
            ..Default::default()
        },
        AudioInputDriftOptions {
            response_seconds: 0.0,
            ..Default::default()
        },
    ] {
        assert!(
            rig.input
                .monitor(
                    &mut rig.audio,
                    &AudioInputMonitorOptions {
                        drift: Some(drift),
                        ..options.clone()
                    }
                )
                .is_err()
        );
        assert_eq!(rig.input.monitor_voice(), Some(voice));
    }
    assert!(
        rig.input
            .monitor(
                &mut rig.audio,
                &AudioInputMonitorOptions {
                    volume: -1.0,
                    ..options.clone()
                }
            )
            .is_err()
    );
    assert_eq!(rig.input.monitor_voice(), Some(voice));
    let mut accepted = options;
    accepted.drift = None;
    let next = rig.input.monitor(&mut rig.audio, &accepted).unwrap();
    assert_ne!(voice, next);
    assert_eq!(rig.input.monitor_drift(), None);
}

#[test]
fn short_requested_latency_leaves_room_for_the_resampling_filter() {
    let mut rig = super::monitor::rig(16_000, 1);
    rig.input
        .monitor(
            &mut rig.audio,
            &AudioInputMonitorOptions {
                latency_ms: 1,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        rig.input.monitor_drift().unwrap().target_frames
            >= acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD as u32 + 32
    );
}

#[cfg(feature = "ffi")]
#[test]
fn ffi_reports_optional_drift_status_and_rejects_invalid_configuration() {
    use acacia_audio_device::ffi::input::{
        acacia_audio_input_get_monitor_drift, acacia_audio_input_monitor,
    };
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioInputDriftStatus, StatusCode};
    let (_writer, reader) = ring(4800, 1, &clock(48_000));
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::new();
    let id = input.retain_managed(session).0;
    let (sender, _commands) = crossbeam_channel::bounded(8);
    let audio = acacia_audio_device::AudioState::new(
        sender,
        &acacia_audio_mixer::config::AudioConfig::default(),
    );
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(input);
    world.insert_resource(audio);
    enter_world(&mut world, |_| {
        let mut status = FfiAudioInputDriftStatus {
            correction_ppm: 7.0,
            buffered_frames: 7,
            target_frames: 7,
            limited: 7,
        };
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            0
        );
        assert_eq!(status.target_frames, 7);
        let mut voice = 0;
        let monitor = |max_ppm, response_seconds, voice: &mut u32| {
            // SAFETY: no concurrency options are passed, so no group is read.
            unsafe {
                acacia_audio_input_monitor(
                    id,
                    0,
                    1.0,
                    128,
                    0,
                    0,
                    20,
                    max_ppm,
                    response_seconds,
                    None,
                    Out::from(voice),
                )
            }
        };
        assert_eq!(monitor(500.0, 3.0, &mut voice), StatusCode::Ok);
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            1
        );
        assert_eq!(status.target_frames, 960);
        assert_eq!(status.correction_ppm, 0.0);
        assert_eq!(status.limited, 0);
        assert_eq!(acacia_audio_input_get_monitor_drift(id, Out::null()), -1);
        let running = voice;
        assert_eq!(
            monitor(f32::NAN, 3.0, &mut voice),
            StatusCode::InvalidArgument
        );
        assert_eq!(voice, running);
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            1
        );
        assert_eq!(monitor(0.0, 0.0, &mut voice), StatusCode::Ok);
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            0
        );
    })
    .expect("no world is bound");
}
