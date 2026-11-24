use acacia_audio_core::SpeakerLayout;
use acacia_audio_effects::dsp::DspSnapshotError;
#[cfg(feature = "analysis")]
use acacia_audio_mixer::analysis::onset::OnsetAnalyzer;
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
#[cfg(feature = "analysis")]
use acacia_audio_mixer::{
    analysis::ConstantQOptions, analysis::ConstantQSnapshot, analysis::OnsetOptions,
    analysis::SpectrumOptions, analysis::SpectrumSnapshot, analysis::SpectrumWindow,
    analysis::constant_q::ConstantQAnalyzer, analysis::spectrum::SpectrumAnalyzer,
};
use acacia_audio_mixer::{
    analysis::EnvelopeMode, analysis::EnvelopeOptions, analysis::LoudnessHistogram,
    analysis::envelope::EnvelopeAnalyzer, analysis::loudness::LoudnessAnalyzer,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

pub(crate) fn save(analyzer: &dyn AudioAnalyzer) -> Vec<u8> {
    let mut bytes = vec![0; analyzer.snapshot_size().unwrap()];
    let operations = measure_memory_operations(|| {
        assert_eq!(analyzer.snapshot_size().unwrap(), bytes.len());
        assert_eq!(
            analyzer.write_snapshot(&mut bytes.as_mut_slice()).unwrap(),
            bytes.len()
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    bytes
}

fn signal(frames: usize, channels: usize, start: u64) -> Vec<f32> {
    (0..frames * channels)
        .map(|index| {
            let frame = start + (index / channels) as u64;
            ((frame as f32 * 0.071 + (index % channels) as f32).sin() * 0.4)
                * if frame % 23011 < 13003 { 1.0 } else { 0.13 }
        })
        .collect()
}

fn reject_corrupt(analyzer: &mut dyn AudioAnalyzer) {
    let bytes = save(analyzer);
    let mut trailing = bytes.clone();
    trailing.push(0);
    let mut wrong_kind = bytes.clone();
    wrong_kind[1] ^= 0x20;
    for bad in [&[][..], &bytes[..bytes.len() - 1], &trailing, &wrong_kind] {
        assert_eq!(
            analyzer.restore_snapshot(bad),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(analyzer), bytes);
    }
    let mut short = vec![0; bytes.len() - 1];
    let operations = measure_memory_operations(|| {
        assert_eq!(
            analyzer.write_snapshot(&mut short.as_mut_slice()),
            Err(DspSnapshotError::WriteFailed)
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn analyzer_snapshots_preserve_envelope_history_publication_and_pending_resets() {
    for mode in [EnvelopeMode::Peak, EnvelopeMode::Rms] {
        let options = EnvelopeOptions {
            mode,
            hop_size: 37,
            ..Default::default()
        };
        for warm in [0, 11, 4117] {
            let mut original = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
            let mut restored = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
            original.analyze(&signal(warm, 2, 101), 2, 44100, 101);
            if warm == 11 {
                original.shared().request_reset();
            }
            let bytes = save(&original);
            restored.restore_snapshot(&bytes).unwrap();
            assert_eq!(save(&restored), bytes);
            assert_eq!(restored.shared().read(), original.shared().read());
            for (frames, rate) in [(17, 44100), (373, 44100), (73, 48000)] {
                let input = signal(frames, 2, 709);
                original.analyze(&input, 2, rate, 709);
                restored.analyze(&input, 2, rate, 709);
                assert_eq!(restored.shared().read(), original.shared().read());
                assert_eq!(save(&restored), save(&original));
            }
            reject_corrupt(&mut restored);
            let mut wrong = EnvelopeAnalyzer::new(
                &EnvelopeOptions {
                    hop_size: 38,
                    ..options
                },
                48000,
                None,
            )
            .unwrap();
            assert_eq!(
                wrong.restore_snapshot(&bytes),
                Err(DspSnapshotError::InvalidState)
            );
        }
    }
}

#[test]
fn analyzer_snapshots_preserve_loudness_windows_histograms_filters_and_true_peaks() {
    for (rate, layout, frames) in [
        (48000, SpeakerLayout::stereo(), 163117),
        (96000, SpeakerLayout::surround_5_1(), 13117),
        (192000, SpeakerLayout::mono(), 3117),
    ] {
        for warm in [0, frames] {
            let channels = layout.channels();
            let mut original = LoudnessAnalyzer::new(rate, &layout, None).unwrap();
            let mut restored = LoudnessAnalyzer::new(rate, &layout, None).unwrap();
            original.analyze(&signal(warm, channels, 101), channels, rate, 101);
            let bytes = save(&original);
            restored.restore_snapshot(&bytes).unwrap();
            assert_eq!(save(&restored), bytes);
            assert_eq!(restored.shared().read(), original.shared().read());
            for more in [17, 33731, 211] {
                let input = signal(more, channels, 1000001);
                original.analyze(&input, channels, rate, 1000001);
                restored.analyze(&input, channels, rate, 1000001);
                let mut expected = LoudnessHistogram::default();
                let mut actual = LoudnessHistogram::default();
                assert_eq!(
                    restored.shared().read_histogram(&mut actual),
                    original.shared().read_histogram(&mut expected)
                );
                assert_eq!(actual, expected);
                assert_eq!(save(&restored), save(&original));
            }
            original.shared().request_reset();
            restored.restore_snapshot(&save(&original)).unwrap();
            let input = signal(17003, channels, 19);
            for analyzer in [&mut original, &mut restored] {
                analyzer.analyze(&input, channels, rate, 19);
            }
            assert_eq!(save(&restored), save(&original));
            for analyzer in [&mut original, &mut restored] {
                analyzer.analyze(&input, channels, 44100, 23);
            }
            assert_eq!(save(&restored), save(&original));
            reject_corrupt(&mut restored);
            let mut wrong = LoudnessAnalyzer::new(
                rate,
                &SpeakerLayout::discrete((channels + 1) as u16).unwrap(),
                None,
            )
            .unwrap();
            assert_eq!(
                wrong.restore_snapshot(&bytes),
                Err(DspSnapshotError::InvalidState)
            );
        }
    }
}

#[cfg(feature = "analysis")]
#[test]
fn analyzer_snapshots_preserve_spectrum_windows_phases_and_partial_hops() {
    for window in [SpectrumWindow::Hann, SpectrumWindow::BlackmanHarris] {
        let options = SpectrumOptions {
            window_size: 256,
            hop_size: 73,
            window,
            min_hz: 200.0,
            max_hz: Some(14000.0),
        };
        for warm in [0, 37, 1317] {
            let mut original = SpectrumAnalyzer::new(&options, 48000, None).unwrap();
            let mut restored = SpectrumAnalyzer::new(&options, 48000, None).unwrap();
            original.analyze(&signal(warm, 2, 101), 2, 48000, 101);
            if warm == 1317 {
                original.reset();
            }
            let bytes = save(&original);
            restored.restore_snapshot(&bytes).unwrap();
            assert_eq!(save(&restored), bytes);
            for frames in [0, 17, 137, 373] {
                let input = signal(frames, 2, 4001);
                original.analyze(&input, 2, 48000, 4001);
                restored.analyze(&input, 2, 48000, 4001);
                let mut actual = SpectrumSnapshot::default();
                let mut expected = SpectrumSnapshot::default();
                assert_eq!(
                    restored.shared().read_into(&mut actual),
                    original.shared().read_into(&mut expected)
                );
                assert_eq!(actual, expected);
                assert_eq!(save(&restored), save(&original));
            }
            reject_corrupt(&mut restored);
            let mut wrong = SpectrumAnalyzer::new(
                &SpectrumOptions {
                    window: SpectrumWindow::Triangle,
                    ..options.clone()
                },
                48000,
                None,
            )
            .unwrap();
            assert_eq!(
                wrong.restore_snapshot(&bytes),
                Err(DspSnapshotError::InvalidState)
            );
        }
    }
}

#[cfg(feature = "analysis")]
#[test]
fn analyzer_snapshots_preserve_constant_q_windows_phases_and_partial_hops() {
    let options = ConstantQOptions {
        min_hz: 220.0,
        bands: 24,
        hop_size: 79,
        ..Default::default()
    };
    for warm in [0, 37, 3211] {
        let mut original = ConstantQAnalyzer::new(&options, 48000, None).unwrap();
        let mut restored = ConstantQAnalyzer::new(&options, 48000, None).unwrap();
        original.analyze(&signal(warm, 2, 101), 2, 48000, 101);
        if warm == 3211 {
            original.reset();
        }
        let bytes = save(&original);
        restored.restore_snapshot(&bytes).unwrap();
        assert_eq!(save(&restored), bytes);
        for frames in [0, 17, 137, 373] {
            let input = signal(frames, 2, 4001);
            original.analyze(&input, 2, 48000, 4001);
            restored.analyze(&input, 2, 48000, 4001);
            let mut actual = ConstantQSnapshot::default();
            let mut expected = ConstantQSnapshot::default();
            assert_eq!(
                restored.shared().read_into(&mut actual),
                original.shared().read_into(&mut expected)
            );
            assert_eq!(actual, expected);
            assert_eq!(save(&restored), save(&original));
        }
        reject_corrupt(&mut restored);
        let mut wrong = ConstantQAnalyzer::new(
            &ConstantQOptions {
                window: SpectrumWindow::Hamming,
                ..options.clone()
            },
            48000,
            None,
        )
        .unwrap();
        assert_eq!(
            wrong.restore_snapshot(&bytes),
            Err(DspSnapshotError::InvalidState)
        );
    }
}

#[cfg(feature = "analysis")]
#[test]
fn analyzer_snapshots_preserve_onset_windows_candidates_and_pending_resets() {
    let options = OnsetOptions {
        window_size: 128,
        hop_size: 31,
        history_ms: 20.0,
        min_interval_ms: 3.0,
        ..Default::default()
    };
    for warm in [0, 37, 817, 5317] {
        let mut original = OnsetAnalyzer::new(&options, 48000, None).unwrap();
        let mut restored = OnsetAnalyzer::new(&options, 48000, None).unwrap();
        if warm != 0 {
            original.analyze(&signal(warm, 1, 101), 1, 48000, 101);
        }
        if warm == 817 {
            original.shared().request_reset();
        }
        let bytes = save(&original);
        restored.restore_snapshot(&bytes).unwrap();
        assert_eq!(save(&restored), bytes);
        assert_eq!(restored.shared().read(), original.shared().read());
        // The capture interval starts after any pre-existing queued events.
        while original.shared().poll().is_some() {}
        assert!(restored.shared().poll().is_none());
        let mut start = 101 + warm as u64;
        for frames in [17, 373, 4097, 17311] {
            let input = signal(frames, 1, start);
            original.analyze(&input, 1, 48000, start);
            restored.analyze(&input, 1, 48000, start);
            start += frames as u64;
            assert_eq!(restored.shared().read(), original.shared().read());
            assert_eq!(save(&restored), save(&original));
            assert_eq!(
                std::iter::from_fn(|| restored.shared().poll()).collect::<Vec<_>>(),
                std::iter::from_fn(|| original.shared().poll()).collect::<Vec<_>>(),
            );
        }
        reject_corrupt(&mut restored);
        let mut wrong = OnsetAnalyzer::new(
            &OnsetOptions {
                sensitivity: 2.7,
                ..options.clone()
            },
            48000,
            None,
        )
        .unwrap();
        assert_eq!(
            wrong.restore_snapshot(&bytes),
            Err(DspSnapshotError::InvalidState)
        );
    }
}

#[test]
fn analyzer_snapshots_preserve_pcm_tap_timing_and_reject_mismatched_writers() {
    let format = acacia_audio_mixer::pcm::AudioPcmFormat {
        channels: 2,
        sample_rate: 48000,
    };
    let clock = std::sync::Arc::new(acacia_audio_mixer::clock::DspClock::new(48000));
    let options = acacia_audio_mixer::pcm::AudioPcmOptions {
        capacity_frames: 13,
    };
    let (mut original, mut reader) =
        acacia_audio_mixer::pcm::subscribe(format, clock.clone(), options, None).unwrap();
    original.analyze(&signal(37, 2, 101), 2, 48000, 101);
    reader.read(&mut [0.0; 26]).unwrap();
    original.reset();
    let bytes = save(&original);
    let (mut restored, mut actual) =
        acacia_audio_mixer::pcm::subscribe(format, clock, options, None).unwrap();
    restored.restore_snapshot(&bytes).unwrap();
    assert_eq!(save(&restored), bytes);
    assert_eq!(actual.status(), reader.status());
    original.analyze(&signal(19, 2, 151), 2, 48000, 151);
    restored.analyze(&signal(19, 2, 151), 2, 48000, 151);
    let mut expected_pcm = [0.0; 26];
    let mut actual_pcm = [0.0; 26];
    assert_eq!(
        actual.read(&mut actual_pcm).unwrap(),
        reader.read(&mut expected_pcm).unwrap()
    );
    assert_eq!(actual_pcm, expected_pcm);
    assert_eq!(actual.status(), reader.status());
    reject_corrupt(&mut restored);
    let (mut wrong, _recording) = acacia_audio_mixer::pcm::recording::start(
        format,
        acacia_audio_mixer::pcm::recording::AudioRecordingOptions { max_frames: 13 },
        None,
        None,
    )
    .unwrap();
    let before = save(&wrong);
    assert_eq!(
        wrong.restore_snapshot(&bytes),
        Err(DspSnapshotError::InvalidState)
    );
    assert_eq!(save(&wrong), before);
}

#[test]
fn analyzer_snapshots_preserve_recording_controls_and_reject_live_destination_buffers() {
    let format = acacia_audio_mixer::pcm::AudioPcmFormat {
        channels: 2,
        sample_rate: 48000,
    };
    let options = acacia_audio_mixer::pcm::recording::AudioRecordingOptions { max_frames: 97 };
    let (mut original, reader) =
        acacia_audio_mixer::pcm::recording::start(format, options, None, None).unwrap();
    original.analyze(&signal(37, 2, 101), 2, 48000, 101);
    reader.set_paused(true).unwrap();
    let bytes = save(&original);
    let (mut restored, actual) =
        acacia_audio_mixer::pcm::recording::start(format, options, None, None).unwrap();
    restored.restore_snapshot(&bytes).unwrap();
    assert_eq!(save(&restored), bytes);
    assert_eq!(
        actual.status(),
        acacia_audio_mixer::pcm::recording::AudioRecordingStatus {
            frames: 0,
            ..reader.status()
        }
    );
    reader.set_paused(false).unwrap();
    actual.set_paused(false).unwrap();
    original.analyze(&signal(17, 2, 151), 2, 48000, 151);
    restored.analyze(&signal(17, 2, 151), 2, 48000, 151);
    assert_eq!(
        actual.status(),
        acacia_audio_mixer::pcm::recording::AudioRecordingStatus {
            frames: 17,
            ..reader.status()
        }
    );
    let before = save(&restored);
    assert_eq!(
        restored.restore_snapshot(&bytes),
        Err(DspSnapshotError::InvalidState)
    );
    assert_eq!(save(&restored), before);
    reject_corrupt(&mut restored);
}
