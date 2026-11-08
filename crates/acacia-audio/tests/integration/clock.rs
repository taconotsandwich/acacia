use super::support::{audio_world, make_audio_handle, play};
use acacia_audio::ffi::*;
use acacia_audio::{AudioClock, AudioCommand, BeatClock};
use std::mem::MaybeUninit;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// The sample and seconds the clock quantizes `kind` and `multiple` to.
fn quantize(kind: u8, multiple: u8) -> Result<(u64, f64), StatusCode> {
    let mut sample = MaybeUninit::uninit();
    let mut seconds = MaybeUninit::uninit();
    match acacia_audio_clock_quantize(kind, multiple, Some(&mut sample), Some(&mut seconds)) {
        // SAFETY: the export writes both outputs before it returns `Ok`.
        StatusCode::Ok => Ok(unsafe { (sample.assume_init(), seconds.assume_init()) }),
        status => Err(status),
    }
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
        let mut seconds = MaybeUninit::new(-1.0);
        assert_eq!(
            acacia_audio_clock_quantize(0, 1, None, Some(&mut seconds)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "sample: null pointer");
        // SAFETY: `seconds` started initialized.
        assert_eq!(unsafe { seconds.assume_init() }, -1.0);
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
            assert_eq!(start.start_at, Some(at));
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
