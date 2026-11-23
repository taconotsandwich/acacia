use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

fn source() -> AudioClip {
    AudioClip::buffered(Arc::from([0.25; 128]), 48_000, 1, 128, 128.0 / 48_000.0)
}

#[test]
fn offline_jobs_share_payload_residency_and_release_working_buffers_independently() {
    let source = source();
    let memory = AudioMemory::default();
    let options = AudioClipAnalysisOptions::default();
    let first = AudioClipAnalysis::new(&source, &options, &memory).unwrap();
    let one = memory
        .usage(Some(AudioMemoryCategory::Analysis))
        .reserved_bytes;
    let second = AudioClipAnalysis::new(&source, &options, &memory).unwrap();
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Analysis))
            .reserved_bytes,
        2 * one
    );
    assert_eq!(memory.samples().pcm_bytes, 128 * 4);
    drop(source);
    let first = std::thread::spawn(move || {
        let mut first = first;
        assert_eq!(
            first.step(128).unwrap().state,
            AudioClipAnalysisState::Finished
        );
        first
    })
    .join()
    .unwrap();
    drop(first);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Analysis))
            .reserved_bytes,
        one
    );
    assert_eq!(memory.samples().pcm_bytes, 128 * 4);
    drop(second);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn rejected_offline_preparation_does_not_admit_the_source_or_leak_analyzers() {
    let source = source();
    let options = AudioClipAnalysisOptions::default();
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), 0)
        .unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            AudioClipAnalysis::new(&source, &options, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), u64::MAX)
        .unwrap();
    memory
        .set_limit(
            Some(AudioMemoryCategory::Samples),
            source.sample_bytes() - 1,
        )
        .unwrap();
    assert!(matches!(
        AudioClipAnalysis::new(&source, &options, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), u64::MAX)
        .unwrap();
    let invalid = AudioClipAnalysisOptions {
        envelope: Some(crate::EnvelopeOptions {
            attack_ms: f32::NAN,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(AudioClipAnalysis::new(&source, &invalid, &memory).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "analysis")]
#[test]
fn offline_spectral_taps_share_the_job_budget_and_release_after_analysis() {
    let source = source();
    let memory = AudioMemory::default();
    let options = AudioClipAnalysisOptions {
        envelope: Some(Default::default()),
        spectrum: Some(crate::SpectrumOptions {
            window_size: 128,
            ..Default::default()
        }),
        constant_q: Some(crate::ConstantQOptions {
            min_hz: 1500.0,
            bands: 1,
            ..Default::default()
        }),
        onset: Some(Default::default()),
        ..Default::default()
    };
    let mut job = AudioClipAnalysis::new(&source, &options, &memory).unwrap();
    let admitted = memory
        .usage(Some(AudioMemoryCategory::Analysis))
        .reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), admitted)
        .unwrap();
    assert!(matches!(
        AudioClipAnalysis::new(&source, &options, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(
            job.step(128).unwrap().state,
            AudioClipAnalysisState::Finished
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(job.loudness().is_some());
    assert!(job.envelope().is_some());
    assert!(job.onset().is_some());
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Analysis))
            .reserved_bytes,
        admitted
    );
    drop(job);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Analysis))
            .reserved_bytes,
        0
    );
    assert_eq!(memory.samples().pcm_bytes, source.sample_bytes());
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "wav")]
#[test]
fn offline_decoder_admission_precedes_open_and_failed_open_releases_working_memory() {
    let directory = tempfile::tempdir().unwrap();
    let source = AudioClip::streaming(
        directory.path().join("missing.wav"),
        acacia_audio_core::AudioCodec::Wav,
        48_000,
        1,
        128,
        128.0 / 48_000.0,
    );
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    assert!(matches!(
        AudioClipAnalysis::new(&source, &Default::default(), &memory),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Streams),
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), u64::MAX)
        .unwrap();
    assert!(AudioClipAnalysis::new(&source, &Default::default(), &memory).is_err());
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Streams))
            .reserved_bytes,
        0
    );
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes > 0);
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
