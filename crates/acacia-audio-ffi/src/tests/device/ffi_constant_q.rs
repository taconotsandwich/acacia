use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
#[cfg(feature = "analysis")]
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

fn header() -> FfiAudioConstantQSnapshot {
    FfiAudioConstantQSnapshot {
        min_hz: -1.0,
        bands_per_octave: 99,
        sample_rate: 1,
        window_size: 1,
        dsp_sample: 1,
        sequence: 1,
    }
}

/// `read_constant_q` on bus 0 into `out`, with `capacity` of both buffers.
#[cfg(feature = "analysis")]
fn read(
    out: &mut FfiAudioConstantQSnapshot,
    magnitudes: &mut [f32; 26],
    phases: &mut [f32; 26],
    capacity: i32,
) -> i32 {
    assert!(capacity <= 26);
    // SAFETY: both buffers are writable for 26 floats, at least `capacity`,
    // and do not overlap.
    unsafe {
        acacia_audio_mixer_read_constant_q(
            0,
            Out::from(out),
            magnitudes.as_mut_ptr(),
            phases.as_mut_ptr(),
            capacity,
        )
    }
}

#[cfg(feature = "analysis")]
#[test]
fn constant_q_preserves_bands_phase_and_existing_taps_through_the_abi() {
    use acacia_audio_analysis::SpectrumOptions;
    use acacia_audio_core::BusId;
    use acacia_audio_device::{AudioMixer, AudioState};
    use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let config = AudioConfig::default();
    let state = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    mixer
        .start_spectrum(BusId(0), &SpectrumOptions::default())
        .unwrap();
    receiver.try_recv().unwrap();
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(mixer);
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_audio_mixer_start_constant_q(0, 220.0, 24, 12, 256, 1),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_mixer_is_constant_q_running(0), 1);
        let mut analyzer = match receiver.try_recv().unwrap() {
            AudioCommand::SetBusAnalyzer {
                slot,
                analyzer: Some(analyzer),
                ..
            } => {
                assert!(slot < acacia_audio_analysis::MAX_BUS_ANALYZERS);
                assert!(slot >= 3 + acacia_audio_pcm::MAX_SUBSCRIPTIONS);
                analyzer
            }
            other => panic!("unexpected command {other:?}"),
        };
        let (mut out, mut magnitudes, mut phases) = (header(), [-1.0; 26], [-1.0; 26]);
        assert_eq!(read(&mut out, &mut magnitudes, &mut phases, 26), 0);
        let samples: Vec<_> = (0..4096)
            .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / 48000.0).sin())
            .collect();
        analyzer.analyze(&samples, 1, 48000, 100);
        assert_eq!(read(&mut out, &mut magnitudes, &mut phases, 23), 24);
        assert_eq!(out, header());
        assert_eq!(magnitudes, [-1.0; 26]);
        assert_eq!(phases, [-1.0; 26]);
        assert_eq!(read(&mut out, &mut magnitudes, &mut phases, 26), 24);
        let snapshot =
            scope.with_mut(|world| world.resource::<AudioMixer>().constant_q(BusId(0)).unwrap());
        assert_eq!(magnitudes[..24], snapshot.magnitudes);
        assert_eq!(phases[..24], snapshot.phases);
        assert_eq!(magnitudes[24..], [-1.0; 2]);
        assert_eq!(phases[24..], [-1.0; 2]);
        assert_eq!(out.min_hz, 220.0);
        assert_eq!(out.bands_per_octave, 12);
        assert_eq!(out.sample_rate, 48000);
        assert_eq!(out.window_size as usize, snapshot.window_size);
        assert_eq!(out.dsp_sample, 4196);
        assert_eq!(out.sequence, 16);
        assert_eq!(
            acacia_audio_mixer_start_constant_q(0, f32::NAN, 24, 12, 256, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_start_constant_q(0, 220.0, 24, 12, 256, 6),
            StatusCode::InvalidArgument
        );
        assert!(receiver.is_empty());
        assert!(scope.with_mut(|world| world.resource::<AudioMixer>().spectrum_running(BusId(0))));
        assert_eq!(acacia_audio_mixer_stop_constant_q(0), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_is_constant_q_running(0), 0);
        assert_eq!(acacia_audio_mixer_stop_constant_q(0), StatusCode::Ok);
        assert_eq!(receiver.len(), 1);
        assert_eq!(read(&mut out, &mut magnitudes, &mut phases, 26), 0);
    })
    .expect("no world is bound");
}

#[test]
fn missing_world_or_build_feature_fails_without_writing_outputs() {
    let expected = if cfg!(feature = "analysis") {
        StatusCode::InternalError
    } else {
        StatusCode::InvalidArgument
    };
    assert_eq!(
        acacia_audio_mixer_start_constant_q(0, 220.0, 24, 12, 256, 1),
        expected
    );
    assert_eq!(acacia_audio_mixer_stop_constant_q(0), expected);
    assert_eq!(acacia_audio_mixer_is_constant_q_running(0), FFI_ERROR_BOOL);
    let mut out = header();
    assert_eq!(
        // SAFETY: null buffers with capacity 0 only ask for the count.
        unsafe {
            acacia_audio_mixer_read_constant_q(
                0,
                Out::from(&mut out),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        },
        -1
    );
    assert_eq!(out, header());
    assert!(peek_last_error().contains(if cfg!(feature = "analysis") {
        "AudioMixer"
    } else {
        "audio_analysis"
    }));
    assert_eq!(
        // SAFETY: the export refuses the null buffer before any write.
        unsafe {
            acacia_audio_mixer_read_constant_q(
                0,
                Out::from(&mut out),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                1,
            )
        },
        -1
    );
    assert_eq!(peek_last_error(), "magnitudes: null pointer with length 1");
    assert_eq!(out, header());
}
