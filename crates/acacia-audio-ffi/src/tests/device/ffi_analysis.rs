//! The analysis exports over a world holding the mixer. The analyzers are
//! fed by hand, the way the render thread feeds them, so every test knows
//! exactly what was analyzed.

use std::f32::consts::PI;
use std::ptr::null_mut;

use crate::ffi_types::{FfiAudioLoudnessSnapshot, FfiAudioSpectrumSnapshot};
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use crossbeam_channel::Receiver;

use crate::device::{
    FFI_ERROR_BOOL, acacia_audio_mixer_get_loudness, acacia_audio_mixer_is_loudness_running,
    acacia_audio_mixer_is_spectrum_running, acacia_audio_mixer_read_loudness_histogram,
    acacia_audio_mixer_read_spectrum, acacia_audio_mixer_reset_loudness,
    acacia_audio_mixer_start_loudness, acacia_audio_mixer_start_spectrum,
    acacia_audio_mixer_stop_loudness, acacia_audio_mixer_stop_spectrum,
};
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_analysis::LoudnessSnapshot;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;

const RATE: u32 = 48_000;

/// A world holding the default mixer; its commands land on the receiver.
fn mixer_world() -> (World, Receiver<AudioCommand>) {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(sender, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    (world, receiver)
}

/// The analyzer the last start sent for the master bus's `slot`.
fn take_analyzer(receiver: &Receiver<AudioCommand>, slot: usize) -> Option<Box<dyn AudioAnalyzer>> {
    match receiver.try_recv().expect("an analyzer command") {
        AudioCommand::SetBusAnalyzer {
            bus,
            slot: sent,
            analyzer,
        } => {
            assert_eq!((bus.0, sent), (0, slot));
            analyzer
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// `frames` of a sine at `hz` and `amplitude` over `channels`, interleaved.
fn sine(frames: usize, hz: f32, amplitude: f32, channels: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|frame| {
            let value = amplitude * (2.0 * PI * hz * frame as f32 / RATE as f32).sin();
            std::iter::repeat_n(value, channels)
        })
        .collect()
}

/// A reading no read writes, to tell a written one apart.
const NO_READING: FfiAudioLoudnessSnapshot = FfiAudioLoudnessSnapshot {
    momentary_lufs: 7.0,
    short_term_lufs: 7.0,
    integrated_lufs: 7.0,
    max_momentary_lufs: 7.0,
    max_short_term_lufs: 7.0,
    true_peak_dbtp: 7.0,
    loudness_range_lu: 7.0,
    percentile_10_lufs: 7.0,
    percentile_95_lufs: 7.0,
    sample_rate: 7,
    dsp_sample: 7,
    sequence: 7,
};

fn loudness(bus: u32) -> Option<FfiAudioLoudnessSnapshot> {
    let mut out = NO_READING;
    match acacia_audio_mixer_get_loudness(bus, Out::from(&mut out)) {
        1 => Some(out),
        0 => None,
        other => panic!("the loudness read gave {other}"),
    }
}

fn from_ffi(reading: FfiAudioLoudnessSnapshot) -> LoudnessSnapshot {
    LoudnessSnapshot {
        momentary_lufs: reading.momentary_lufs,
        short_term_lufs: reading.short_term_lufs,
        integrated_lufs: reading.integrated_lufs,
        max_momentary_lufs: reading.max_momentary_lufs,
        max_short_term_lufs: reading.max_short_term_lufs,
        true_peak_dbtp: reading.true_peak_dbtp,
        loudness_range_lu: reading.loudness_range_lu,
        percentile_10_lufs: reading.percentile_10_lufs,
        percentile_95_lufs: reading.percentile_95_lufs,
        sample_rate: reading.sample_rate,
        dsp_sample: reading.dsp_sample,
        sequence: reading.sequence,
    }
}

/// A snapshot no read writes, to tell a written one apart.
const UNWRITTEN: FfiAudioSpectrumSnapshot = FfiAudioSpectrumSnapshot {
    sample_rate: 7,
    window_size: 7,
    dsp_sample: 7,
    sequence: 7,
    rms: 7.0,
    first_bin: 7,
    centroid_hz: 7.0,
};

/// `read_spectrum` on `bus` into `out`, with all of `bins` as the capacity.
#[cfg(feature = "analysis")]
fn read_spectrum(bus: u32, out: &mut FfiAudioSpectrumSnapshot, bins: &mut [f32]) -> i32 {
    let capacity = i32::try_from(bins.len()).expect("a test-sized buffer");
    // SAFETY: `bins` is writable for the `capacity` floats passed with it, and
    // the null phase buffer skips phase output.
    unsafe {
        acacia_audio_mixer_read_spectrum(
            bus,
            Out::from(out),
            bins.as_mut_ptr(),
            null_mut(),
            capacity,
        )
    }
}

#[cfg(feature = "analysis")]
#[test]
fn a_spectrum_crosses_with_its_header_and_every_bin() {
    const WINDOW: usize = 256;
    const BINS: usize = WINDOW / 2 + 1;
    let (mut world, receiver) = mixer_world();
    let mut out = UNWRITTEN;
    let mut bins = [-1.0_f32; BINS + 2];

    enter_world(&mut world, |scope| {
        assert_eq!(acacia_audio_mixer_is_spectrum_running(0), 0);
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 256, 1, 64, 0.0, -1.0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_mixer_is_spectrum_running(0), 1);
        assert_eq!(
            read_spectrum(0, &mut out, &mut bins[..BINS]),
            0,
            "no hop yet"
        );

        // Bin 8 of a 256-sample window at 48 kHz sits at 1500 Hz. Four hops.
        let mut analyzer = take_analyzer(&receiver, 0).expect("an analyzer to install");
        analyzer.analyze(&sine(WINDOW, 1_500.0, 0.5, 1), 1, RATE, 0);

        assert_eq!(
            read_spectrum(0, &mut out, &mut bins[..BINS - 1]),
            BINS as i32
        );
        assert_eq!(out, UNWRITTEN, "a short buffer takes nothing");
        assert!(bins.iter().all(|bin| *bin == -1.0));
        assert_eq!(
            // SAFETY: null buffers with capacity 0 only ask for the count.
            unsafe {
                acacia_audio_mixer_read_spectrum(0, Out::from(&mut out), null_mut(), null_mut(), 0)
            },
            BINS as i32,
            "a count query needs no buffer"
        );

        assert_eq!(read_spectrum(0, &mut out, &mut bins), BINS as i32);
        let rust = scope.with_mut(|world| {
            world
                .resource::<AudioMixer>()
                .spectrum(acacia_audio_core::BusId(0))
                .unwrap()
        });
        assert_eq!(
            out,
            FfiAudioSpectrumSnapshot {
                sample_rate: RATE,
                window_size: 256,
                dsp_sample: 256,
                sequence: 4,
                rms: rust.rms,
                first_bin: 0,
                centroid_hz: rust.centroid_hz(),
            }
        );
        assert_eq!(bins[..BINS], rust.magnitudes[..]);
        assert_eq!(bins[BINS..], [-1.0, -1.0], "only the bins are written");
        assert!((bins[8] - 0.5).abs() < 1e-3, "the peak reads {}", bins[8]);

        assert_eq!(acacia_audio_mixer_stop_spectrum(0), StatusCode::Ok);
        assert!(take_analyzer(&receiver, 0).is_none());
        assert_eq!(acacia_audio_mixer_is_spectrum_running(0), 0);
        assert_eq!(read_spectrum(0, &mut out, &mut bins[..BINS]), 0);
        assert_eq!(acacia_audio_mixer_stop_spectrum(0), StatusCode::Ok);
        assert!(receiver.is_empty(), "a bus without a tap sends nothing");
    })
    .expect("no world is bound");
}

#[cfg(feature = "analysis")]
#[test]
fn selected_spectrum_bins_and_phases_cross_the_abi_together() {
    let (mut world, receiver) = mixer_world();
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 256, 0, 256, 1125.0, 1875.0),
            StatusCode::Ok
        );
        let mut analyzer = take_analyzer(&receiver, 0).unwrap();
        analyzer.analyze(&sine(256, 1500.0, 0.5, 1), 1, RATE, 0);
        let mut out = UNWRITTEN;
        let mut magnitudes = [-9.0; 7];
        let mut phases = [-9.0; 7];
        let read = |out: &mut FfiAudioSpectrumSnapshot,
                    magnitudes: &mut [f32; 7],
                    phases: &mut [f32; 7],
                    capacity: i32| {
            // SAFETY: both buffers are writable for 7 floats, at least
            // `capacity`, and do not overlap.
            unsafe {
                acacia_audio_mixer_read_spectrum(
                    0,
                    Out::from(out),
                    magnitudes.as_mut_ptr(),
                    phases.as_mut_ptr(),
                    capacity,
                )
            }
        };
        assert_eq!(read(&mut out, &mut magnitudes, &mut phases, 4), 5);
        assert_eq!(out, UNWRITTEN);
        assert_eq!(magnitudes, [-9.0; 7]);
        assert_eq!(phases, [-9.0; 7]);
        assert_eq!(read(&mut out, &mut magnitudes, &mut phases, 7), 5);
        assert_eq!(out.first_bin, 6);
        assert!((out.centroid_hz - 1500.0).abs() < 0.01);
        assert!((magnitudes[2] - 0.5).abs() < 1e-5);
        assert!((phases[2] + PI / 2.0).abs() < 1e-5);
        assert_eq!(magnitudes[5..], [-9.0; 2]);
        assert_eq!(phases[5..], [-9.0; 2]);
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 256, 0, 256, 1501.0, 1502.0),
            StatusCode::InvalidArgument
        );
        assert!(
            receiver.is_empty(),
            "bad replacement leaves the original tap installed"
        );
        let first_bin = scope.with_mut(|world| {
            world
                .resource::<AudioMixer>()
                .spectrum(acacia_audio_core::BusId(0))
                .unwrap()
                .first_bin
        });
        assert_eq!(first_bin, 6);
    })
    .expect("no world is bound");
}

#[cfg(feature = "analysis")]
#[test]
fn bad_spectrum_calls_fail_before_the_mixer_hears_of_them() {
    let (mut world, receiver) = mixer_world();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 256, 6, 0, 0.0, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "audio spectrum window must be in 0..=5");
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 1_000, 1, 0, 0.0, -1.0),
            StatusCode::InvalidArgument
        );
        assert!(
            peek_last_error().contains("window_size"),
            "{}",
            peek_last_error()
        );
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 256, 1, 257, 0.0, -1.0),
            StatusCode::InvalidArgument
        );
        assert!(
            peek_last_error().contains("hop_size"),
            "{}",
            peek_last_error()
        );
        assert_eq!(
            acacia_audio_mixer_start_spectrum(99, 256, 1, 0, 0.0, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_stop_spectrum(99),
            StatusCode::InvalidArgument
        );
        assert!(receiver.is_empty());

        // An unknown bus has no tap, as `spectrum_running` and `read_spectrum` say.
        let mut out = UNWRITTEN;
        let mut bins = [0.0_f32; 4];
        assert_eq!(acacia_audio_mixer_is_spectrum_running(99), 0);
        assert_eq!(read_spectrum(99, &mut out, &mut bins), 0);
        assert_eq!(
            // SAFETY: `bins` is writable for the capacity passed with it.
            unsafe {
                acacia_audio_mixer_read_spectrum(0, Out::null(), bins.as_mut_ptr(), null_mut(), 4)
            },
            -1
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            // SAFETY: the export refuses the negative capacity before any write.
            unsafe {
                acacia_audio_mixer_read_spectrum(
                    0,
                    Out::from(&mut out),
                    bins.as_mut_ptr(),
                    null_mut(),
                    -1,
                )
            },
            -1
        );
        assert_eq!(peek_last_error(), "magnitudes: negative length -1");
        assert_eq!(
            // SAFETY: the export refuses the null buffer before any write.
            unsafe {
                acacia_audio_mixer_read_spectrum(0, Out::from(&mut out), null_mut(), null_mut(), 4)
            },
            -1
        );
        assert_eq!(peek_last_error(), "magnitudes: null pointer with length 4");
        assert_eq!(out, UNWRITTEN);
    })
    .expect("no world is bound");
}

#[cfg(not(feature = "analysis"))]
#[test]
fn every_spectrum_call_names_the_build_knob_without_analysis() {
    let (mut world, receiver) = mixer_world();
    let message = "spectrum analysis requires the audio_analysis build feature";
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 2_048, 1, 0, 0.0, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), message);
        assert_eq!(
            acacia_audio_mixer_stop_spectrum(0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_mixer_is_spectrum_running(0), FFI_ERROR_BOOL);
        let mut out = UNWRITTEN;
        let mut bins = [0.0_f32; 4];
        assert_eq!(
            // SAFETY: `bins` is writable for the capacity passed with it.
            unsafe {
                acacia_audio_mixer_read_spectrum(
                    0,
                    Out::from(&mut out),
                    bins.as_mut_ptr(),
                    null_mut(),
                    4,
                )
            },
            -1
        );
        assert_eq!(peek_last_error(), message);
        assert_eq!(out, UNWRITTEN);
        assert!(receiver.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn loudness_crosses_with_its_fields_and_starts_over_on_reset() {
    let (mut world, receiver) = mixer_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_mixer_is_loudness_running(0), 0);
        assert_eq!(acacia_audio_mixer_start_loudness(0), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_is_loudness_running(0), 1);
        assert_eq!(loudness(0), None, "no block yet");

        // Half a second of a stereo 1 kHz tone: five blocks, the momentary
        // window full.
        let mut analyzer = take_analyzer(&receiver, 1).expect("an analyzer to install");
        analyzer.analyze(&sine(24_000, 1_000.0, 0.5, 2), 2, RATE, 0);
        let tone = loudness(0).expect("a reading");
        assert_eq!(from_ffi(tone), world_loudness());
        assert_eq!(
            (tone.sample_rate, tone.dsp_sample, tone.sequence),
            (RATE, 24_000, 5)
        );
        assert!(tone.integrated_lufs.is_finite(), "{}", tone.integrated_lufs);

        assert_eq!(acacia_audio_mixer_reset_loudness(0), StatusCode::Ok);
        analyzer.analyze(&vec![0.0; 48_000], 2, RATE, 24_000);
        let silence = loudness(0).expect("a reading");
        assert_eq!(from_ffi(silence), world_loudness());
        assert_eq!(
            silence.integrated_lufs,
            f32::NEG_INFINITY,
            "the tone is forgotten"
        );
        assert_eq!(silence.dsp_sample, 48_000);

        assert_eq!(acacia_audio_mixer_stop_loudness(0), StatusCode::Ok);
        assert!(take_analyzer(&receiver, 1).is_none());
        assert_eq!(acacia_audio_mixer_is_loudness_running(0), 0);
        assert_eq!(loudness(0), None);
        assert_eq!(acacia_audio_mixer_stop_loudness(0), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_reset_loudness(0), StatusCode::Ok);
        assert!(receiver.is_empty(), "a bus without a tap sends nothing");

        assert_eq!(
            acacia_audio_mixer_start_loudness(99),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_stop_loudness(99),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_reset_loudness(99),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_mixer_is_loudness_running(99), 0);
        assert_eq!(loudness(99), None);
        assert_eq!(acacia_audio_mixer_get_loudness(0, Out::null()), -1);
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

/// Read the master bus's loudness histogram into `header` and `counts`.
fn read_histogram(header: &mut FfiAudioLoudnessSnapshot, counts: &mut [u64], capacity: i32) -> i32 {
    assert!(capacity <= counts.len() as i32);
    // SAFETY: `counts` is writable for at least `capacity` values.
    unsafe {
        acacia_audio_mixer_read_loudness_histogram(
            0,
            Out::from(header),
            counts.as_mut_ptr(),
            capacity,
        )
    }
}

#[test]
fn loudness_histogram_crosses_atomically_and_short_buffers_stay_untouched() {
    let (mut world, receiver) = mixer_world();
    let mut header = NO_READING;
    let mut counts = [u64::MAX; 1002];
    enter_world(&mut world, |scope| {
        assert_eq!(read_histogram(&mut header, &mut counts, 1002), 0);
        assert_eq!(acacia_audio_mixer_start_loudness(0), StatusCode::Ok);
        let mut analyzer = take_analyzer(&receiver, 1).unwrap();
        assert_eq!(read_histogram(&mut header, &mut counts, 1002), 0);
        analyzer.analyze(&sine(RATE as usize * 4, 1000.0, 0.1, 2), 2, RATE, 0);
        assert_eq!(read_histogram(&mut header, &mut counts, 999), 1000);
        assert_eq!(header, NO_READING);
        assert_eq!(counts, [u64::MAX; 1002]);
        // SAFETY: a null count buffer with a zero capacity asks for the size.
        let required = unsafe {
            acacia_audio_mixer_read_loudness_histogram(0, Out::from(&mut header), null_mut(), 0)
        };
        assert_eq!(required, 1000);
        assert_eq!(header, NO_READING);
        assert_eq!(read_histogram(&mut header, &mut counts, 1002), 1000);
        let rust = scope.with_mut(|world| {
            world
                .resource::<AudioMixer>()
                .loudness_histogram(acacia_audio_core::BusId(0))
                .unwrap()
        });
        assert_eq!(from_ffi(header), rust.snapshot);
        assert_eq!(counts[..1000], rust.counts);
        assert_eq!(counts[1000..], [u64::MAX; 2]);
        assert_eq!(counts[..1000].iter().sum::<u64>(), 11);
        assert!(header.percentile_10_lufs.is_finite());
        assert_eq!(header.loudness_range_lu, 0.0);

        // SAFETY: the count buffer is writable for 1002 values.
        let status = unsafe {
            acacia_audio_mixer_read_loudness_histogram(0, Out::null(), counts.as_mut_ptr(), 1002)
        };
        assert_eq!(status, -1);
        assert_eq!(peek_last_error(), "out: null pointer");
        // SAFETY: the null count buffer is reported before anything is read.
        let status = unsafe {
            acacia_audio_mixer_read_loudness_histogram(0, Out::from(&mut header), null_mut(), 1)
        };
        assert_eq!(status, -1);
        assert_eq!(peek_last_error(), "counts: null pointer with length 1");
        // SAFETY: the negative capacity is reported before anything is read.
        let status = unsafe {
            acacia_audio_mixer_read_loudness_histogram(
                0,
                Out::from(&mut header),
                counts.as_mut_ptr(),
                -1,
            )
        };
        assert_eq!(status, -1);
        assert_eq!(peek_last_error(), "counts: negative length -1");

        assert_eq!(acacia_audio_mixer_reset_loudness(0), StatusCode::Ok);
        analyzer.analyze(&[0.0; 2], 2, RATE, RATE as u64 * 4);
        assert_eq!(read_histogram(&mut header, &mut counts, 1000), 1000);
        assert!(counts[..1000].iter().all(|count| *count == 0));
        assert_eq!(header.percentile_10_lufs, f32::NEG_INFINITY);
    })
    .expect("no world is bound");
    assert_eq!(read_histogram(&mut header, &mut counts, 1000), -1);
}

/// The reading the Rust side gets from the bound world's mixer.
fn world_loudness() -> LoudnessSnapshot {
    acacia_scripting_core::ffi::access::read_resource_optional::<AudioMixer, _>(|mixer| {
        mixer.loudness(acacia_audio_core::BusId(0))
    })
    .flatten()
    .flatten()
    .expect("a reading on the Rust side")
}

#[test]
fn every_analysis_export_fails_without_the_mixer() {
    let message = "AudioMixer resource or world not found";

    assert_eq!(
        acacia_audio_mixer_start_loudness(0),
        StatusCode::InternalError
    );
    assert_eq!(peek_last_error(), message);
    assert_eq!(
        acacia_audio_mixer_stop_loudness(0),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_audio_mixer_reset_loudness(0),
        StatusCode::InternalError
    );
    assert_eq!(acacia_audio_mixer_is_loudness_running(0), FFI_ERROR_BOOL);
    let mut reading = NO_READING;
    assert_eq!(
        acacia_audio_mixer_get_loudness(0, Out::from(&mut reading)),
        -1
    );
    assert_eq!(peek_last_error(), message);

    #[cfg(feature = "analysis")]
    {
        let mut out = UNWRITTEN;
        let mut bins = [0.0_f32; 4];
        assert_eq!(
            acacia_audio_mixer_start_spectrum(0, 2_048, 1, 0, 0.0, -1.0),
            StatusCode::InternalError
        );
        assert_eq!(
            acacia_audio_mixer_stop_spectrum(0),
            StatusCode::InternalError
        );
        assert_eq!(acacia_audio_mixer_is_spectrum_running(0), FFI_ERROR_BOOL);
        assert_eq!(read_spectrum(0, &mut out, &mut bins), -1);
        assert_eq!(peek_last_error(), message);
        assert_eq!(out, UNWRITTEN);
    }
}
