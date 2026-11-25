use super::*;
use acacia_audio_analysis::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedAnalyzerDefinition {
    #[cfg(feature = "wav")]
    FileCapture {
        layout: acacia_audio_core::SpeakerLayout,
        sample_rate: u32,
        options: acacia_audio_mixer::AudioCaptureOptions,
    },
    Recording {
        format: acacia_audio_pcm::AudioPcmFormat,
        options: acacia_audio_pcm::recording::AudioRecordingOptions,
        layout: acacia_audio_core::SpeakerLayout,
    },
    Pcm {
        format: acacia_audio_pcm::AudioPcmFormat,
        options: acacia_audio_pcm::AudioPcmOptions,
    },
    Envelope {
        options: EnvelopeOptions,
        sample_rate: u32,
    },
    Loudness {
        layout: acacia_audio_core::SpeakerLayout,
        sample_rate: u32,
    },
    #[cfg(feature = "analysis")]
    Spectrum {
        options: SpectrumOptions,
        sample_rate: u32,
    },
    #[cfg(feature = "analysis")]
    ConstantQ {
        options: ConstantQOptions,
        sample_rate: u32,
    },
    #[cfg(feature = "analysis")]
    Onset {
        options: OnsetOptions,
        sample_rate: u32,
    },
}
test_access! {

pub(crate) enum AnalyzerReader {
    #[cfg(feature = "wav")]
    FileCapture(acacia_audio_mixer::mixer::capture::ReplayCapture),
    Recording(acacia_audio_pcm::recording::AudioRecording),
    Pcm(acacia_audio_pcm::AudioPcmSubscription),
    Envelope(Arc<EnvelopeShared>),
    Loudness(Arc<LoudnessShared>),
    #[cfg(feature = "analysis")]
    Spectrum(Arc<SpectrumShared>),
    #[cfg(feature = "analysis")]
    ConstantQ(Arc<ConstantQShared>),
    #[cfg(feature = "analysis")]
    Onset(Arc<OnsetShared>),
}
}

impl RecordedAnalyzerDefinition {
    pub(super) fn cloned_storage_bytes(&self) -> u64 {
        let layout = match self {
            #[cfg(feature = "wav")]
            Self::FileCapture { layout, .. } => Some(layout),
            Self::Recording { layout, .. } | Self::Loudness { layout, .. } => Some(layout),
            _ => None,
        };
        layout
            .and_then(acacia_audio_core::SpeakerLayout::speakers)
            .map_or(0, |speakers| std::mem::size_of_val(speakers) as u64)
    }
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            let rate = match self {
                #[cfg(feature = "wav")]
                Self::FileCapture { sample_rate, .. } => *sample_rate,
                Self::Pcm { format, .. } | Self::Recording { format, .. } => format.sample_rate,
                Self::Envelope { sample_rate, .. } | Self::Loudness { sample_rate, .. } => *sample_rate,
                #[cfg(feature = "analysis")]
                Self::Spectrum { sample_rate, .. }
                | Self::ConstantQ { sample_rate, .. }
                | Self::Onset { sample_rate, .. } => *sample_rate,
            };
            if rate == 0 || rate > 384000 {
                return Err(invalid("invalid analyzer sample rate"));
            }
            match self {
                #[cfg(feature = "wav")]
                Self::FileCapture {
                    options,
                    sample_rate,
                    ..
                } => acacia_audio_mixer::mixer::capture::validate(options, *sample_rate),
                Self::Recording {
                    format,
                    options,
                    layout,
                } => acacia_audio_pcm::recording::validate(
                    *format,
                    *options,
                    layout,
                    options.max_frames as usize,
                )
                .map(|_| ()),
                Self::Pcm { format, options } => options.validate(*format),
                Self::Loudness { .. } => Ok(()),
                Self::Envelope {
                    options,
                    sample_rate,
                } => options.validate(*sample_rate),
                #[cfg(feature = "analysis")]
                Self::Spectrum {
                    options,
                    sample_rate,
                } => options.validate(*sample_rate).map(|_| ()),
                #[cfg(feature = "analysis")]
                Self::ConstantQ {
                    options,
                    sample_rate,
                } => options.validate(*sample_rate),
                #[cfg(feature = "analysis")]
                Self::Onset {
                    options,
                    sample_rate,
                } => options.validate(*sample_rate).map(|_| ()),
            }
        }
    }

    pub(super) fn build(
        &self,
        capacity: super::replay::ReplayCapacity,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<(Box<dyn AudioAnalyzer>, AnalyzerReader), AudioError> {
        Ok(match self {
            #[cfg(feature = "wav")]
            Self::FileCapture {
                layout,
                sample_rate,
                options,
            } => {
                let (analyzer, reader) = acacia_audio_mixer::mixer::capture::ReplayCapture::new(
                    layout,
                    *sample_rate,
                    options,
                    capacity.pcm_frames,
                    memory,
                )?;
                (Box::new(analyzer), AnalyzerReader::FileCapture(reader))
            }
            Self::Recording {
                format,
                options,
                layout,
            } => {
                let (analyzer, reader) = acacia_audio_pcm::recording::start_with_capacity(
                    *format,
                    *options,
                    Some(layout.clone()),
                    capacity.pcm_frames,
                    Some(memory),
                )?;
                (Box::new(analyzer), AnalyzerReader::Recording(reader))
            }
            Self::Pcm { format, options } => {
                let capacity = (capacity.pcm_frames, capacity.pcm_blocks);
                let (analyzer, reader) = acacia_audio_pcm::subscribe_with_capacity(
                    *format,
                    Arc::new(acacia_audio_clock::DspClock::new(format.sample_rate)),
                    *options,
                    capacity,
                    Some(memory),
                )?;
                (Box::new(analyzer), AnalyzerReader::Pcm(reader))
            }
            Self::Envelope {
                options,
                sample_rate,
            } => {
                let analyzer = EnvelopeAnalyzer::new(options, *sample_rate, Some(memory))?;
                let reader = AnalyzerReader::Envelope(analyzer.shared());
                (Box::new(analyzer), reader)
            }
            Self::Loudness {
                layout,
                sample_rate,
            } => {
                let analyzer = LoudnessAnalyzer::new(*sample_rate, layout, Some(memory))?;
                let reader = AnalyzerReader::Loudness(analyzer.shared());
                (Box::new(analyzer), reader)
            }
            #[cfg(feature = "analysis")]
            Self::Spectrum {
                options,
                sample_rate,
            } => {
                let analyzer = SpectrumAnalyzer::new(options, *sample_rate, Some(memory))?;
                let reader = AnalyzerReader::Spectrum(analyzer.shared());
                (Box::new(analyzer), reader)
            }
            #[cfg(feature = "analysis")]
            Self::ConstantQ {
                options,
                sample_rate,
            } => {
                let analyzer = ConstantQAnalyzer::new(options, *sample_rate, Some(memory))?;
                let reader = AnalyzerReader::ConstantQ(analyzer.shared());
                (Box::new(analyzer), reader)
            }
            #[cfg(feature = "analysis")]
            Self::Onset {
                options,
                sample_rate,
            } => {
                let analyzer = OnsetAnalyzer::with_event_capacity(
                    options,
                    *sample_rate,
                    capacity.events,
                    Some(memory),
                )?;
                let reader = AnalyzerReader::Onset(analyzer.shared());
                (Box::new(analyzer), reader)
            }
        })
    }

    pub(super) fn allows_reset(&self) -> bool {
        matches!(self, Self::Envelope { .. } | Self::Loudness { .. }) || self.allows_onsets()
    }

    pub(super) fn allows_file_capture(&self) -> bool {
        #[cfg(feature = "wav")]
        {
            matches!(self, Self::FileCapture { .. })
        }
        #[cfg(not(feature = "wav"))]
        {
            false
        }
    }

    pub(super) fn allows_onsets(&self) -> bool {
        #[cfg(feature = "analysis")]
        {
            matches!(self, Self::Onset { .. })
        }
        #[cfg(not(feature = "analysis"))]
        {
            false
        }
    }
}

#[cfg(test)]
#[path = "../tests/analyzer_validation.rs"]
mod validation_tests;
