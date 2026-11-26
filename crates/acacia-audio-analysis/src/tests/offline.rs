use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn clip(samples: Vec<f32>, channels: u16) -> AudioClip {
    let frames = (samples.len() / usize::from(channels)) as u64;
    AudioClip::buffered(
        samples.into(),
        48000,
        channels,
        frames,
        frames as f64 / 48000.0,
    )
}

#[test]
fn bounded_steps_keep_exact_statistics_and_flush_the_final_sample() {
    let source = clip(vec![0.0, 0.0, 0.0, 1.0], 1);
    let mut analysis = AudioClipAnalysis::new(
        &source,
        &AudioClipAnalysisOptions {
            envelope: Some(EnvelopeOptions {
                attack_ms: 0.0,
                release_ms: 0.0,
                hop_size: 256,
                ..Default::default()
            }),
            ..Default::default()
        },
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert_eq!(analysis.progress().state, AudioClipAnalysisState::Ready);
    assert_eq!(analysis.progress().total_frames, Some(4));
    assert_eq!(analysis.step(2).unwrap().processed_frames, 2);
    assert_eq!(analysis.progress().rms, 0.0);
    let operations = measure_memory_operations(|| {
        analysis.step(2).unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let progress = analysis.progress();
    assert_eq!(progress.state, AudioClipAnalysisState::Finished);
    assert_eq!(progress.peak, 1.0);
    assert_eq!(progress.rms, 0.5);
    let loudness = analysis.loudness().unwrap();
    assert_eq!(loudness.dsp_sample, 4);
    assert_eq!(loudness.integrated_lufs, f32::NEG_INFINITY);
    assert!(loudness.true_peak_dbtp > -0.4, "{loudness:?}");
    let envelope = analysis.envelope().unwrap();
    assert_eq!(envelope.dsp_sample, 4);
    assert_eq!(envelope.level, 1.0);
    assert_eq!(analysis.step(65536).unwrap(), progress);
    assert_eq!(analysis.loudness().unwrap(), loudness);
}

#[test]
fn malformed_clips_and_nonfinite_pcm_fail_without_corrupting_progress() {
    let mut bad = clip(vec![0.0; 4], 1);
    bad.channels = 0;
    assert!(
        AudioClipAnalysis::new(
            &bad,
            &Default::default(),
            &acacia_audio_core::AudioMemory::default()
        )
        .is_err()
    );
    bad.channels = 3;
    assert!(
        AudioClipAnalysis::new(
            &bad,
            &Default::default(),
            &acacia_audio_core::AudioMemory::default()
        )
        .is_err()
    );
    let mut analysis = AudioClipAnalysis::new(
        &clip(vec![0.5, f32::NAN], 1),
        &Default::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert!(analysis.step(0).is_err());
    assert_eq!(analysis.progress().state, AudioClipAnalysisState::Ready);
    analysis.step(1).unwrap();
    assert!(analysis.step(1).is_err());
    assert_eq!(analysis.progress().state, AudioClipAnalysisState::Failed);
    assert_eq!(analysis.progress().processed_frames, 1);
    assert_eq!(analysis.progress().rms, 0.5);
    assert!(analysis.error().unwrap().contains("non-finite"));
    assert!(analysis.step(1).is_err());
}

#[test]
fn an_empty_clip_finishes_and_a_job_can_move_to_a_worker() {
    let mut analysis = AudioClipAnalysis::new(
        &clip(Vec::new(), 2),
        &Default::default(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let progress = std::thread::spawn(move || analysis.step(32).unwrap())
        .join()
        .unwrap();
    assert_eq!(progress.state, AudioClipAnalysisState::Finished);
    assert_eq!(progress.processed_frames, 0);
    assert_eq!(progress.rms, 0.0);
}

#[cfg(feature = "analysis")]
#[test]
fn all_taps_flush_partial_hops_at_the_same_source_clock() {
    let source = clip(
        (0..1500)
            .map(|index| (std::f32::consts::TAU * 1500.0 * index as f32 / 48000.0).sin() * 0.5)
            .collect(),
        1,
    );
    let options = AudioClipAnalysisOptions {
        spectrum: Some(crate::SpectrumOptions {
            window_size: 256,
            hop_size: 256,
            ..Default::default()
        }),
        constant_q: Some(crate::ConstantQOptions {
            min_hz: 1500.0,
            bands: 1,
            hop_size: 256,
            ..Default::default()
        }),
        onset: Some(crate::OnsetOptions::default()),
        ..Default::default()
    };
    let mut analysis = AudioClipAnalysis::new(
        &source,
        &options,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    analysis.step(65536).unwrap();
    let mut spectrum = crate::SpectrumSnapshot::default();
    let mut constant_q = crate::ConstantQSnapshot::default();
    assert!(analysis.read_spectrum(&mut spectrum));
    assert!(analysis.read_constant_q(&mut constant_q));
    assert_eq!(spectrum.dsp_sample, 1500);
    assert_eq!(constant_q.dsp_sample, 1500);
    assert!((spectrum.peak().unwrap().1 - 0.5).abs() < 0.001);
    assert!((constant_q.peak().unwrap().1 - 0.5).abs() < 0.01);
    assert_eq!(analysis.onset().unwrap().dsp_sample, 1500);
    assert!(analysis.poll_onset().is_some());
}

#[cfg(feature = "wav")]
#[test]
fn streaming_bytes_and_disk_match_buffered_analysis() {
    let samples: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.13).sin() * 0.25).collect();
    let mut bytes = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(
            &mut bytes,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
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
    let bytes = bytes.into_inner();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("analysis.wav");
    std::fs::write(&path, &bytes).unwrap();
    let sources = [
        clip(samples, 1),
        AudioClip::streaming_encoded(
            "missing.wav".into(),
            acacia_audio_core::AudioCodec::Wav,
            bytes.into(),
            48000,
            1,
            48000,
            1.0,
        ),
        AudioClip::streaming(
            path,
            acacia_audio_core::AudioCodec::Wav,
            48000,
            1,
            48000,
            1.0,
        ),
    ];
    let mut results = Vec::new();
    for source in &sources {
        let mut analysis = AudioClipAnalysis::new(
            source,
            &Default::default(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        while analysis.step(777).unwrap().state != AudioClipAnalysisState::Finished {}
        results.push((analysis.progress(), analysis.loudness()));
    }
    assert_eq!(results[0], results[1]);
    assert_eq!(results[0], results[2]);
}
