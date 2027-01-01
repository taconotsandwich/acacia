use super::*;
use acacia_audio_core::engine::AudioClipInternal;

fn clip(samples: Vec<f32>) -> AudioClip {
    let frames = samples.len() as u64;
    AudioClip::buffered(samples.into(), 48_000, 1, frames, frames as f64 / 48_000.0)
}

fn options(start: u64, end: Option<u64>) -> AudioClipAnalysisOptions {
    AudioClipAnalysisOptions {
        start_frame: start,
        end_frame: end,
        envelope: Some(AudioEnvelopeOptions {
            attack_ms: 0.0,
            release_ms: 0.0,
            hop_size: 256,
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn selected_samples_exclude_surrounding_pcm_and_keep_source_timestamps() {
    let memory = acacia_audio_core::AudioMemory::default();
    let source = clip(vec![f32::NAN, 0.25, -0.5, 0.75, f32::INFINITY]);
    let mut analysis = AudioClipAnalysis::new(&source, &options(1, Some(4)), &memory).unwrap();
    assert_eq!(analysis.progress().start_frame, 1);
    assert_eq!(analysis.progress().total_frames, Some(3));
    analysis.step(2).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        analysis.step(65_536).unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let result = analysis.progress();
    assert_eq!(result.state, AudioClipAnalysisState::Finished);
    assert_eq!(result.processed_frames, 3);
    assert_eq!(result.peak, 0.75);
    assert_eq!(result.rms, (0.875_f32 / 3.0).sqrt());
    assert_eq!(analysis.envelope().unwrap().dsp_sample, 4);
    assert_eq!(analysis.loudness().unwrap().dsp_sample, 4);
    assert_eq!(analysis.step(1).unwrap(), result);
    drop((analysis, source));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn empty_open_and_invalid_ranges_have_explicit_boundaries() {
    let memory = acacia_audio_core::AudioMemory::default();
    let source = clip(vec![1.0, 0.25, 0.5, 0.75]);
    for (start, end) in [(3, Some(2)), (5, None), (1, Some(5)), (u64::MAX, None)] {
        assert!(matches!(
            AudioClipAnalysis::new(&source, &options(start, end), &memory),
            Err(AudioError::InvalidParameter { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    for (start, end) in [(2, Some(2)), (4, None)] {
        let mut analysis = AudioClipAnalysis::new(&source, &options(start, end), &memory).unwrap();
        let result = analysis.step(32).unwrap();
        assert_eq!(result.start_frame, start);
        assert_eq!(result.total_frames, Some(0));
        assert_eq!(result.processed_frames, 0);
        assert_eq!(result.peak, 0.0);
        assert_eq!(result.rms, 0.0);
        assert_eq!(result.state, AudioClipAnalysisState::Finished);
    }
    let mut analysis = AudioClipAnalysis::new(&source, &options(1, None), &memory).unwrap();
    assert_eq!(analysis.step(8).unwrap().processed_frames, 3);
    assert_eq!(analysis.progress().peak, 0.75);
}

#[cfg(feature = "wav")]
#[test]
fn ranged_streaming_analysis_matches_buffered_pcm_at_unaligned_boundaries() {
    let samples: Vec<f32> = (0..5000).map(|i| (i as f32 * 0.17).sin() * 0.25).collect();
    let mut bytes = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(
            &mut bytes,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for &sample in &samples {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
    }
    let sources = [
        clip(samples),
        acacia_audio_core::engine::streaming_encoded_clip(
            "range.wav".into(),
            acacia_audio_core::AudioCodec::Wav,
            bytes.into_inner().into(),
            48_000,
            1,
            5000,
            5000.0 / 48_000.0,
        ),
    ];
    let mut results = Vec::new();
    for source in &sources {
        let mut analysis = AudioClipAnalysis::new(
            source,
            &options(777, Some(3791)),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        while analysis.step(137).unwrap().state != AudioClipAnalysisState::Finished {}
        assert_eq!(analysis.progress().processed_frames, 3014);
        assert_eq!(analysis.envelope().unwrap().dsp_sample, 3791);
        results.push((analysis.progress(), analysis.loudness(), analysis.envelope()));
    }
    assert_eq!(results[0], results[1]);
}

#[cfg(feature = "analysis")]
#[test]
fn spectral_snapshots_and_onset_events_use_original_asset_positions() {
    let source = clip(
        (0..5000)
            .map(|i| (std::f32::consts::TAU * 1500.0 * i as f32 / 48_000.0).sin() * 0.5)
            .collect(),
    );
    let mut configuration = options(777, Some(2777));
    configuration.spectrum = Some(crate::AudioSpectrumOptions {
        window_size: 256,
        hop_size: 256,
        ..Default::default()
    });
    configuration.constant_q = Some(crate::AudioConstantQOptions {
        min_hz: 1500.0,
        bands: 1,
        hop_size: 256,
        ..Default::default()
    });
    configuration.onset = Some(crate::AudioOnsetOptions::default());
    let mut analysis =
        AudioClipAnalysis::new(&source, &configuration, &acacia_audio_core::AudioMemory::default()).unwrap();
    analysis.step(65_536).unwrap();
    let mut spectrum = crate::AudioSpectrumSnapshot::default();
    let mut constant_q = crate::AudioConstantQSnapshot::default();
    assert!(analysis.read_spectrum(&mut spectrum));
    assert!(analysis.read_constant_q(&mut constant_q));
    assert_eq!(spectrum.dsp_sample, 2777);
    assert_eq!(constant_q.dsp_sample, 2777);
    assert_eq!(analysis.onset().unwrap().dsp_sample, 2777);
    assert!((spectrum.peak().unwrap().1 - 0.5).abs() < 0.001);
    assert!((constant_q.peak().unwrap().1 - 0.5).abs() < 0.01);
    assert!((777..2777).contains(&analysis.poll_onset().unwrap().dsp_sample));
}

struct CoarseDecoder {
    frame: u64,
    end: u64,
}

impl AudioDecoder for CoarseDecoder {
    fn decode(&mut self, out: &mut [f32], frames: usize) -> Result<usize, AudioError> {
        let count = frames.min(self.end.saturating_sub(self.frame) as usize);
        for value in &mut out[..count] {
            *value = self.frame as f32;
            self.frame += 1;
        }
        Ok(count)
    }
    fn seek(&mut self, frame: u64) -> Result<u64, AudioError> {
        self.frame = frame.saturating_sub(3);
        Ok(self.frame)
    }
    fn total_frames(&self) -> Option<u64> {
        None
    }
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn channels(&self) -> u16 {
        1
    }
}

#[test]
fn coarse_seek_preroll_is_bounded_and_excluded_and_truncation_fails() {
    for end in [9, 10] {
        let mut analysis = AudioClipAnalysis::new(
            &clip(vec![0.0; 12]),
            &options(8, Some(10)),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        analysis.source = Source::Decoder(Box::new(CoarseDecoder { frame: 0, end }));
        analysis.skip_frames = 8 - analysis.source.seek(8, 1).unwrap();
        assert_eq!(analysis.step(2).unwrap().processed_frames, 0);
        assert_eq!(analysis.skip_frames, 1);
        assert_eq!(analysis.step(2).unwrap().processed_frames, 1);
        assert_eq!(analysis.progress().peak, 8.0);
        if end == 10 {
            let result = analysis.step(2).unwrap();
            assert_eq!(result.state, AudioClipAnalysisState::Finished);
            assert_eq!(result.processed_frames, 2);
            assert_eq!(result.peak, 9.0);
        } else {
            assert!(analysis.step(2).is_err());
            assert_eq!(analysis.progress().state, AudioClipAnalysisState::Failed);
            assert_eq!(analysis.progress().processed_frames, 1);
        }
    }
}
