use super::*;

#[test]
fn validating_analyzer_recipes_does_not_allocate_processing_or_result_buffers() {
    let layout = acacia_audio_core::AudioSpeakerLayout::for_channels(2).unwrap();
    let format = acacia_audio_pcm::AudioPcmFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let recipes = [
        RecordedAnalyzerDefinition::Loudness {
            layout: layout.clone(),
            sample_rate: 48_000,
        },
        RecordedAnalyzerDefinition::Envelope {
            options: Default::default(),
            sample_rate: 48_000,
        },
        RecordedAnalyzerDefinition::Pcm {
            format,
            options: acacia_audio_pcm::AudioPcmOptions { capacity_frames: 16 },
        },
        RecordedAnalyzerDefinition::Recording {
            format,
            options: acacia_audio_pcm::recording::AudioRecordingOptions { max_frames: 16 },
            layout,
        },
        #[cfg(feature = "wav")]
        RecordedAnalyzerDefinition::FileCapture {
            layout: acacia_audio_core::AudioSpeakerLayout::for_channels(2).unwrap(),
            sample_rate: 48_000,
            options: Default::default(),
        },
        #[cfg(feature = "analysis")]
        RecordedAnalyzerDefinition::Spectrum {
            options: Default::default(),
            sample_rate: 48_000,
        },
        #[cfg(feature = "analysis")]
        RecordedAnalyzerDefinition::ConstantQ {
            options: Default::default(),
            sample_rate: 48_000,
        },
        #[cfg(feature = "analysis")]
        RecordedAnalyzerDefinition::Onset {
            options: Default::default(),
            sample_rate: 48_000,
        },
    ];
    let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for recipe in &recipes {
            assert!(recipe.validate().is_ok());
        }
    });
    assert_eq!((measured.allocations, measured.deallocations), (0, 0));
}

#[test]
fn invalid_analyzer_recipes_still_fail_without_preparing_resources() {
    let format = acacia_audio_pcm::AudioPcmFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let recipes = [
        RecordedAnalyzerDefinition::Loudness {
            layout: acacia_audio_core::AudioSpeakerLayout::for_channels(2).unwrap(),
            sample_rate: 0,
        },
        RecordedAnalyzerDefinition::Envelope {
            options: acacia_audio_analysis::AudioEnvelopeOptions {
                attack_ms: f32::NAN,
                ..Default::default()
            },
            sample_rate: 48_000,
        },
        RecordedAnalyzerDefinition::Pcm {
            format,
            options: acacia_audio_pcm::AudioPcmOptions { capacity_frames: 0 },
        },
        RecordedAnalyzerDefinition::Recording {
            format,
            options: acacia_audio_pcm::recording::AudioRecordingOptions { max_frames: 16 },
            layout: acacia_audio_core::AudioSpeakerLayout::for_channels(1).unwrap(),
        },
        #[cfg(feature = "wav")]
        RecordedAnalyzerDefinition::FileCapture {
            layout: acacia_audio_core::AudioSpeakerLayout::for_channels(2).unwrap(),
            sample_rate: 48_000,
            options: acacia_audio_mixer::AudioCaptureOptions {
                buffer_ms: 0,
                ..Default::default()
            },
        },
        #[cfg(feature = "analysis")]
        RecordedAnalyzerDefinition::Spectrum {
            options: acacia_audio_analysis::AudioSpectrumOptions {
                window_size: 129,
                ..Default::default()
            },
            sample_rate: 48_000,
        },
        #[cfg(feature = "analysis")]
        RecordedAnalyzerDefinition::ConstantQ {
            options: acacia_audio_analysis::AudioConstantQOptions {
                min_hz: 0.0,
                ..Default::default()
            },
            sample_rate: 48_000,
        },
        #[cfg(feature = "analysis")]
        RecordedAnalyzerDefinition::Onset {
            options: acacia_audio_analysis::AudioOnsetOptions {
                hop_size: 0,
                ..Default::default()
            },
            sample_rate: 48_000,
        },
    ];
    let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for recipe in &recipes {
            assert!(recipe.validate().is_err());
        }
    });
    assert_eq!((measured.allocations, measured.deallocations), (0, 0));
}

#[cfg(feature = "wav")]
#[test]
fn a_file_write_accepts_frames_only_while_its_file_is_open() {
    use acacia_audio_capture_api::{RecordedAnalyzerEvent, RecordedFileWrite};
    let definition = RecordedAnalyzerDefinition::FileCapture {
        layout: acacia_audio_core::AudioSpeakerLayout::for_channels(2).unwrap(),
        sample_rate: 48_000,
        options: Default::default(),
    };
    let write = |accepted, paused, stopped, finished| {
        crate::analyzers::event::validate_event(
            RecordedAnalyzerEvent::FileWrite(RecordedFileWrite {
                frames: 64,
                accepted,
                paused,
                stopped,
                finished,
            }),
            &definition,
        )
    };
    assert!(write(64, false, false, false).is_ok());
    for (paused, stopped, finished) in [(true, false, false), (false, true, false), (false, false, true)] {
        assert!(write(0, paused, stopped, finished).is_ok());
        assert!(write(64, paused, stopped, finished).is_err());
    }
}
