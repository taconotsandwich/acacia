use super::support::{audio_world, make_audio_handle, play};
use acacia_audio::{AudioClock, AudioCommand, BeatClock};
use acacia_audio_ffi::ffi_types::FfiAudioQuantization;
use acacia_audio_ffi::*;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// The sample and seconds the clock quantizes `kind` and `multiple` to.
fn quantize(kind: u8, multiple: u8) -> Result<(u64, f64), StatusCode> {
    let mut sample = 0_u64;
    let mut seconds = 0.0_f64;
    match acacia_audio_clock_quantize(
        kind,
        multiple,
        Out::from(&mut sample),
        Out::from(&mut seconds),
    ) {
        StatusCode::Ok => Ok((sample, seconds)),
        status => Err(status),
    }
}

#[test]
fn tick_resolution_crosses_ffi_and_invalid_changes_preserve_the_grid() {
    let (mut world, _rx) = audio_world();
    let dsp = world.resource::<AudioClock>().0.clone();
    world.insert_resource(BeatClock::new(dsp.clone()));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_clock_get_ticks_per_quarter_note(), 480);
        assert_eq!(
            acacia_audio_clock_set_ticks_per_quarter_note(24),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_clock_get_ticks_per_quarter_note(), 24);
        dsp.advance(1);
        assert_eq!(quantize(23, 1), Ok((1_000, 1_000.0 / 48_000.0)));
        assert_eq!(
            acacia_audio_clock_set_ticks_per_quarter_note(0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_clock_get_ticks_per_quarter_note(), 24);
        assert_eq!(
            acacia_audio_clock_set_ticks_per_quarter_note(u16::MAX),
            StatusCode::Ok
        );
        assert_eq!(quantize(23, 1).map(|(sample, _)| sample), Ok(1));
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_clock_get_ticks_per_quarter_note(), 0);
    assert_eq!(
        acacia_audio_clock_set_ticks_per_quarter_note(480),
        StatusCode::InternalError
    );
}

#[test]
fn note_grids_cross_ffi_at_exact_sample_boundaries() {
    let (mut world, _rx) = audio_world();
    let dsp = world.resource::<AudioClock>().0.clone();
    world.insert_resource(BeatClock::new(dsp.clone()));
    enter_world(&mut world, |_| {
        dsp.advance(1);
        let periods = [
            96_000, 48_000, 24_000, 12_000, 6_000, 3_000, 144_000, 72_000, 36_000, 18_000, 9_000,
            4_500, 64_000, 32_000, 16_000, 8_000, 4_000, 2_000, 50,
        ];
        for (kind, expected) in (5..=23).zip(periods) {
            assert_eq!(
                quantize(kind, 1),
                Ok((expected, expected as f64 / 48_000.0)),
                "kind {kind}"
            );
        }
        dsp.advance(7_999);
        assert_eq!(quantize(20, 1).map(|(sample, _)| sample), Ok(8_000));
        dsp.advance(1);
        assert_eq!(quantize(20, 1).map(|(sample, _)| sample), Ok(16_000));
        assert_eq!(acacia_audio_clock_set_signature(7, 8), StatusCode::Ok);
        assert_eq!(quantize(7, 1).map(|(sample, _)| sample), Ok(48_000));
        assert_eq!(quantize(24, 5).map(|(sample, _)| sample), Ok(38_400));
        assert_eq!(quantize(25, 1), Err(StatusCode::InvalidArgument));
    })
    .expect("no world is bound");
}

#[test]
fn musical_subscriptions_and_catchup_loss_cross_ffi_with_their_grid_identity() {
    use acacia_audio::{AudioEvents, AudioMixer, AudioState};
    let (mut world, _rx) = audio_world();
    let dsp = world.resource::<AudioClock>().0.clone();
    world.insert_resource(BeatClock::new(dsp.clone()));
    enter_world(&mut world, |_| {
        for (kind, multiple) in [(23, 1), (14, 1), (4, 3), (24, 5)] {
            assert_eq!(
                acacia_audio_clock_subscribe_subdivision(kind, multiple),
                StatusCode::Ok
            );
        }
        assert_eq!(
            acacia_audio_clock_subscribe_subdivision(0, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_clock_subscribe_subdivision(24, 0),
            StatusCode::InvalidArgument
        );
        let mut values = [FfiAudioQuantization {
            kind: 0,
            multiple: 0,
        }; 4];
        assert_eq!(
            // SAFETY: `values` is writable for the capacity passed with it.
            unsafe { acacia_audio_clock_get_subdivisions(values.as_mut_ptr(), 4) },
            4
        );
        assert_eq!(
            values.map(|value| (value.kind, value.multiple)),
            [(4, 3), (14, 1), (23, 1), (24, 5)]
        );
        for (kind, multiple) in [(14, 1), (4, 3), (24, 5)] {
            assert_eq!(
                acacia_audio_clock_unsubscribe_subdivision(kind, multiple),
                StatusCode::Ok
            );
        }
    })
    .expect("no world is bound");
    let mut beat = world.remove_resource::<BeatClock>().unwrap();
    let mut audio = world.remove_resource::<AudioState>().unwrap();
    let mut mixer = world.remove_resource::<AudioMixer>().unwrap();
    let mut events = AudioEvents::new(&audio, 512, 0x6163_6163_6961).unwrap();
    dsp.advance(240_000);
    events.update(
        &mut audio,
        &mut mixer,
        &mut beat,
        |_| panic!("no clips"),
        |_| panic!("no events"),
        |_| panic!("no snapshots"),
    );
    assert_eq!(events.dropped_clock_notices(), 716);
    assert_eq!(events.dropped_notices(), 1_432);
    assert_eq!(events.drain_notices().count(), 4096);
    world.insert_resource(events);
    world.insert_resource(beat);
    let mut count = 0;
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_clock_get_dropped_notices(Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 716);
        assert_eq!(
            acacia_audio_clock_get_dropped_notices(Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_clock_get_dropped_notices(Out::from(&mut count)),
        StatusCode::InternalError
    );
    assert_eq!(count, 716);
}

#[test]
fn managed_clock_controls_preserve_tempo_continuity_and_quantize_to_exact_samples() {
    let (mut world, _rx) = audio_world();
    let dsp = world.resource::<AudioClock>().0.clone();
    world.insert_resource(BeatClock::new(dsp.clone()));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_clock_get_bpm(), 120.0);
        assert_eq!(acacia_audio_clock_get_signature(), 0x0404);
        assert_eq!(acacia_audio_clock_get_bar(), 1);
        dsp.advance(24_000);
        assert_eq!(acacia_audio_clock_get_beat(), 1.0);
        assert_eq!(acacia_audio_clock_set_bpm(60.0), StatusCode::Ok);
        assert_eq!(acacia_audio_clock_get_beat(), 1.0);
        dsp.advance(12_000);
        assert_eq!(acacia_audio_clock_get_beat(), 1.25);
        for (kind, multiple, expected) in [
            (0, 1, 36_000),
            (1, 1, 72_000),
            (2, 1, 48_000),
            (3, 1, 168_000),
            (4, 3, 120_000),
        ] {
            assert_eq!(
                quantize(kind, multiple),
                Ok((expected, expected as f64 / 48_000.0))
            );
        }
        assert_eq!(acacia_audio_clock_set_signature(3, 8), StatusCode::Ok);
        assert_eq!(acacia_audio_clock_get_signature(), 0x0803);
        assert_eq!(quantize(3, 1).map(|(sample, _)| sample), Ok(120_000));
        assert_eq!(quantize(255, 1), Err(StatusCode::InvalidArgument));
        assert_eq!(quantize(4, 0), Err(StatusCode::InvalidArgument));
        let mut seconds = -1.0_f64;
        assert_eq!(
            acacia_audio_clock_quantize(0, 1, Out::null(), Out::from(&mut seconds)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "sample: null pointer");
        assert_eq!(seconds, -1.0);
        for bpm in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MAX] {
            assert_eq!(acacia_audio_clock_set_bpm(bpm), StatusCode::InvalidArgument);
        }
        assert_eq!(acacia_audio_clock_get_bpm(), 60.0);
        assert_eq!(
            acacia_audio_clock_set_signature(0, 4),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_clock_get_signature(), 0x0803);
    })
    .expect("no world is bound");
    assert!(acacia_audio_clock_get_bpm().is_nan());
    assert_eq!(acacia_audio_clock_get_bar(), 0);
    assert_eq!(acacia_audio_clock_set_bpm(120.0), StatusCode::InternalError);
}

#[test]
fn explicit_start_sample_crosses_ffi_without_truncation_or_confusion_with_absence() {
    let (mut world, rx) = audio_world();
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        for at in [0, (1_u64 << 40) + 123] {
            let options = FfiAudioPlayOptions {
                flags: 1 << 11,
                start_sample: at,
                ..Default::default()
            };
            assert!(play(asset, Some(&options)).is_ok());
            let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
                panic!("scheduled play")
            };
            assert_eq!(start.start_at, Some(at.into()));
        }
        let options = FfiAudioPlayOptions {
            start_sample: 100,
            ..Default::default()
        };
        assert!(play(asset, Some(&options)).is_ok());
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("immediate play")
        };
        assert_eq!(start.start_at, None);
    })
    .expect("no world is bound");
}

#[test]
fn subdivisions_and_output_latency_cross_ffi() {
    let (mut world, _rx) = audio_world();
    let dsp = world.resource::<AudioClock>().0.clone();
    world.insert_resource(BeatClock::new(dsp));
    let empty = FfiAudioQuantization {
        kind: 0,
        multiple: 0,
    };
    let mut divisions = [empty; 4];
    let mut frames = u64::MAX;
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_clock_subscribe_subdivision(24, 16),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_clock_subscribe_subdivision(24, 8),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_clock_subscribe_subdivision(24, 16),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_clock_subscribe_subdivision(24, 0),
            StatusCode::InvalidArgument
        );
        // SAFETY: each buffer is null with capacity 0 or `divisions`, writable
        // for the capacity passed with it; a negative capacity is refused before
        // any write.
        unsafe {
            assert_eq!(
                acacia_audio_clock_get_subdivisions(std::ptr::null_mut(), 0),
                2
            );
            // A buffer short of the count is left alone.
            assert_eq!(
                acacia_audio_clock_get_subdivisions(divisions.as_mut_ptr(), 1),
                2
            );
            assert_eq!(divisions, [empty; 4]);
            assert_eq!(
                acacia_audio_clock_get_subdivisions(divisions.as_mut_ptr(), 4),
                2
            );
            assert_eq!(
                divisions,
                [
                    FfiAudioQuantization {
                        kind: 24,
                        multiple: 8
                    },
                    FfiAudioQuantization {
                        kind: 24,
                        multiple: 16
                    },
                    empty,
                    empty
                ]
            );
            assert_eq!(
                acacia_audio_clock_get_subdivisions(divisions.as_mut_ptr(), -1),
                -1
            );
        }
        assert_eq!(
            acacia_audio_clock_unsubscribe_subdivision(24, 8),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_clock_unsubscribe_subdivision(24, 12),
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `divisions` is writable for the capacity passed with it.
            unsafe { acacia_audio_clock_get_subdivisions(divisions.as_mut_ptr(), 4) },
            1
        );
        assert_eq!(
            divisions[0],
            FfiAudioQuantization {
                kind: 24,
                multiple: 16
            }
        );

        // No output stream runs, so nothing is queued ahead of a device.
        assert_eq!(
            acacia_audio_clock_get_output_latency_frames(Out::from(&mut frames)),
            StatusCode::Ok
        );
        assert_eq!(frames, 0);
        assert_eq!(acacia_audio_clock_get_output_latency_seconds(), 0.0);
        assert_eq!(
            acacia_audio_clock_get_output_latency_frames(Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");

    assert_eq!(
        acacia_audio_clock_subscribe_subdivision(24, 8),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_audio_clock_unsubscribe_subdivision(24, 8),
        StatusCode::InternalError
    );
    assert_eq!(
        // SAFETY: a null buffer with capacity 0 only asks for the count.
        unsafe { acacia_audio_clock_get_subdivisions(std::ptr::null_mut(), 0) },
        -1
    );
    assert_eq!(
        acacia_audio_clock_get_output_latency_frames(Out::from(&mut frames)),
        StatusCode::InternalError
    );
    assert!(acacia_audio_clock_get_output_latency_seconds().is_nan());
}
