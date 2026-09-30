use super::*;
use crate::analysis::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedAnalyzerDefinition {
    Envelope {
        options: EnvelopeOptions,
        sample_rate: u32,
    },
    Loudness {
        layout: crate::SpeakerLayout,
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

pub(in crate::command_capture) enum AnalyzerReader {
    Envelope(Arc<EnvelopeShared>),
    Loudness(Arc<LoudnessShared>),
    #[cfg(feature = "analysis")]
    Spectrum(Arc<SpectrumShared>),
    #[cfg(feature = "analysis")]
    ConstantQ(Arc<ConstantQShared>),
    #[cfg(feature = "analysis")]
    Onset(Arc<OnsetShared>),
}

impl RecordedAnalyzerDefinition {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        let rate = match self {
            Self::Envelope { sample_rate, .. } | Self::Loudness { sample_rate, .. } => *sample_rate,
            #[cfg(feature = "analysis")]
            Self::Spectrum { sample_rate, .. }
            | Self::ConstantQ { sample_rate, .. }
            | Self::Onset { sample_rate, .. } => *sample_rate,
        };
        if rate == 0 || rate > 384000 {
            return Err(invalid("invalid analyzer sample rate"));
        }
        self.build(None).map(|_| ())
    }

    pub(super) fn build(
        &self,
        event_capacity: Option<usize>,
    ) -> Result<(Box<dyn AudioAnalyzer>, AnalyzerReader), AudioError> {
        #[cfg(not(feature = "analysis"))]
        let _ = event_capacity;
        Ok(match self {
            Self::Envelope {
                options,
                sample_rate,
            } => {
                let analyzer = EnvelopeAnalyzer::new(options, *sample_rate)?;
                let reader = AnalyzerReader::Envelope(analyzer.shared());
                (Box::new(analyzer), reader)
            }
            Self::Loudness {
                layout,
                sample_rate,
            } => {
                let analyzer = LoudnessAnalyzer::new(*sample_rate, layout);
                let reader = AnalyzerReader::Loudness(analyzer.shared());
                (Box::new(analyzer), reader)
            }
            #[cfg(feature = "analysis")]
            Self::Spectrum {
                options,
                sample_rate,
            } => {
                let analyzer = SpectrumAnalyzer::new(options, *sample_rate)?;
                let reader = AnalyzerReader::Spectrum(analyzer.shared());
                (Box::new(analyzer), reader)
            }
            #[cfg(feature = "analysis")]
            Self::ConstantQ {
                options,
                sample_rate,
            } => {
                let analyzer = ConstantQAnalyzer::new(options, *sample_rate)?;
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
                    event_capacity.unwrap_or(options.event_capacity),
                )?;
                let reader = AnalyzerReader::Onset(analyzer.shared());
                (Box::new(analyzer), reader)
            }
        })
    }

    pub(super) fn allows_reset(&self) -> bool {
        matches!(self, Self::Envelope { .. } | Self::Loudness { .. }) || self.allows_onsets()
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
