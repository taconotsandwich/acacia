use acacia_audio::AudioCommand;
use acacia_audio_ffi::ffi_types::{FfiAudioMixMatrix, FfiAudioOscillatorOptions};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{audio_world, audio_world_with_queue_capacity};

fn matrix(gains: *const f32) -> FfiAudioMixMatrix {
    FfiAudioMixMatrix {
        input_channels: 1,
        output_channels: 2,
        gains,
        gain_count: 2,
    }
}

/// Start a 440 Hz oscillator mixed through `mix_matrix`.
fn play(mix_matrix: &FfiAudioMixMatrix, out: Out<'_, u32>) -> StatusCode {
    let oscillator = FfiAudioOscillatorOptions {
        frequency: 440.0,
        waveform: 0,
        noise_seed: 1,
    };
    // SAFETY: the spatializer name, the markers and the curve are null with
    // zero lengths, and the matrix gains hold `gain_count` readable floats.
    unsafe {
        acacia_audio_play_oscillator(
            Some(&oscillator),
            None,
            std::ptr::null(),
            0,
            None,
            std::ptr::null(),
            0,
            None,
            Some(mix_matrix),
            None,
            std::ptr::null(),
            0,
            out,
        )
    }
}

/// Replace a voice's matrix with `matrix`, or default mixing for `None`.
fn set(voice: u32, matrix: Option<&FfiAudioMixMatrix>) -> StatusCode {
    // SAFETY: a matrix's gains hold `gain_count` readable floats, or it is
    // refused before they are read.
    unsafe { acacia_audio_voice_set_mix_matrix(voice, matrix) }
}

/// Copy a voice's matrix gains into `out`.
fn gains(voice: u32, out: &mut [f32]) -> StatusCode {
    // SAFETY: `out` holds `out.len()` writable floats.
    unsafe { acacia_audio_voice_get_mix_matrix_gains(voice, out.as_mut_ptr(), out.len() as u32) }
}

/// The channel counts and presence a voice's matrix reports.
fn info(voice: u32) -> (StatusCode, (u16, u16, u8)) {
    let (mut inputs, mut outputs, mut present) = (0, 0, 0);
    let status = acacia_audio_voice_get_mix_matrix_info(
        voice,
        Out::from(&mut inputs),
        Out::from(&mut outputs),
        Out::from(&mut present),
    );
    (status, (inputs, outputs, present))
}

#[test]
fn voice_matrix_ffi_owns_start_and_update_data_and_rolls_back_full_queues() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let mut gains_storage = [0.25, -0.5];
    let gains_ptr = gains_storage.as_mut_ptr();
    let value = matrix(gains_ptr.cast_const());
    enter_world(&mut world, |_| {
        let mut voice = 0;
        assert_eq!(play(&value, Out::from(&mut voice)), StatusCode::Ok);
        // SAFETY: `gains_ptr` points to the two floats of `gains_storage`,
        // which nothing else borrows here.
        unsafe { std::slice::from_raw_parts_mut(gains_ptr, 2) }.fill(9.0);
        assert_eq!(info(voice), (StatusCode::Ok, (1, 2, 1)));
        let mut copied = [0.0; 2];
        assert_eq!(gains(voice, &mut copied), StatusCode::Ok);
        assert_eq!(copied, [0.25, -0.5]);
        assert_eq!(set(voice, None), StatusCode::PoolFull);
        let AudioCommand::PlayOscillator { start, .. } = rx.recv().unwrap() else {
            panic!("oscillator start");
        };
        assert_eq!(start.mix_matrix.unwrap().gains(), &[0.25, -0.5]);
        assert_eq!(set(voice, Some(&value)), StatusCode::Ok);
        // SAFETY: as above; the update copied the gains before this write.
        unsafe { std::slice::from_raw_parts_mut(gains_ptr, 2) }.fill(17.0);
        let AudioCommand::SetVoiceMixMatrix {
            matrix: Some(updated),
            ..
        } = rx.recv().unwrap()
        else {
            panic!("matrix update");
        };
        assert_eq!(updated.gains(), &[9.0, 9.0]);
        assert_eq!(gains(voice, &mut copied), StatusCode::Ok);
        assert_eq!(copied, [9.0, 9.0]);
        assert_eq!(set(voice, None), StatusCode::Ok);
        assert_eq!(info(voice), (StatusCode::Ok, (0, 0, 0)));
        assert_eq!(gains(voice, &mut copied), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn voice_matrix_ffi_rejects_bad_descriptors_and_stale_read_capacities() {
    let (mut world, rx) = audio_world();
    rx.try_iter().for_each(drop);
    let gains_storage = [1.0, 1.0];
    let nan = [f32::NAN, 0.0];
    let value = matrix(gains_storage.as_ptr());
    let mut voice = 0;
    enter_world(&mut world, |_| {
        assert_eq!(play(&value, Out::from(&mut voice)), StatusCode::Ok);
        rx.recv().unwrap();
        for invalid in [
            FfiAudioMixMatrix {
                gains: std::ptr::null(),
                ..value
            },
            FfiAudioMixMatrix {
                gain_count: 1,
                ..value
            },
            FfiAudioMixMatrix {
                input_channels: 2,
                output_channels: 1,
                ..value
            },
            FfiAudioMixMatrix {
                gain_count: 4097,
                ..value
            },
            matrix(nan.as_ptr()),
        ] {
            assert_eq!(set(voice, Some(&invalid)), StatusCode::InvalidArgument);
        }
        let mut copied = [7.0; 2];
        assert_eq!(gains(voice, &mut copied[..1]), StatusCode::InvalidArgument);
        assert_eq!(copied, [7.0; 2]);
        // SAFETY: a null gain array is reported before anything is written.
        let status =
            unsafe { acacia_audio_voice_get_mix_matrix_gains(voice, std::ptr::null_mut(), 2) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "gains: null pointer with length 2");
        assert_eq!(
            acacia_audio_voice_get_mix_matrix_info(voice, Out::null(), Out::null(), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "inputs: null pointer");
        assert_eq!(set(u32::MAX, Some(&value)), StatusCode::InvalidArgument);
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
    assert_eq!(set(voice, Some(&value)), StatusCode::InternalError);
}
