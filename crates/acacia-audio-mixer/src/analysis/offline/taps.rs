use super::{AudioClipAnalysis, AudioClipAnalysisOptions};
#[cfg(feature = "analysis")]
use crate::analysis::{ConstantQAnalyzer, OnsetAnalyzer, SpectrumAnalyzer};
use crate::analysis::{EnvelopeAnalyzer, LoudnessAnalyzer};
use crate::mixer::analysis::AudioAnalyzer;
use crate::{EnvelopeSnapshot, LoudnessHistogram, LoudnessSnapshot};
use acacia_audio_core::AudioError;
test_access! {

pub(super) struct Taps {
    loudness: Option<Box<LoudnessAnalyzer>>,
    envelope: Option<Box<EnvelopeAnalyzer>>,
    #[cfg(feature = "analysis")]
    spectrum: Option<Box<SpectrumAnalyzer>>,
    #[cfg(feature = "analysis")]
    constant_q: Option<Box<ConstantQAnalyzer>>,
    #[cfg(feature = "analysis")]
    onset: Option<Box<OnsetAnalyzer>>,
}
}

impl Taps {
    pub(super) fn new(
        options: &AudioClipAnalysisOptions,
        rate: u32,
        layout: &acacia_audio_core::SpeakerLayout,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        Ok(Self {
            loudness: options
                .loudness
                .then(|| LoudnessAnalyzer::new(rate, layout, Some(memory)).map(Box::new))
                .transpose()?,
            envelope: options
                .envelope
                .as_ref()
                .map(|options| EnvelopeAnalyzer::new(options, rate, Some(memory)).map(Box::new))
                .transpose()?,
            #[cfg(feature = "analysis")]
            spectrum: options
                .spectrum
                .as_ref()
                .map(|options| SpectrumAnalyzer::new(options, rate, Some(memory)).map(Box::new))
                .transpose()?,
            #[cfg(feature = "analysis")]
            constant_q: options
                .constant_q
                .as_ref()
                .map(|options| ConstantQAnalyzer::new(options, rate, Some(memory)).map(Box::new))
                .transpose()?,
            #[cfg(feature = "analysis")]
            onset: options
                .onset
                .as_ref()
                .map(|options| OnsetAnalyzer::new(options, rate, Some(memory)).map(Box::new))
                .transpose()?,
        })
    }
    test_access! {

        pub(super) fn analyze(&mut self, samples: &[f32], channels: usize, rate: u32, start: u64) {
            if let Some(tap) = &mut self.loudness {
                tap.analyze(samples, channels, rate, start);
            }
            if let Some(tap) = &mut self.envelope {
                tap.analyze(samples, channels, rate, start);
            }
            #[cfg(feature = "analysis")]
            {
                if let Some(tap) = &mut self.spectrum {
                    tap.analyze(samples, channels, rate, start);
                }
                if let Some(tap) = &mut self.constant_q {
                    tap.analyze(samples, channels, rate, start);
                }
                if let Some(tap) = &mut self.onset {
                    tap.analyze(samples, channels, rate, start);
                }
            }
        }
    }

    pub(super) fn finish(&mut self, end: u64, rate: u32) {
        let _ = rate;
        if let Some(tap) = &mut self.loudness {
            tap.finish_offline(end);
        }
        if let Some(tap) = &mut self.envelope {
            tap.finish_offline();
        }
        #[cfg(feature = "analysis")]
        {
            if let Some(tap) = &mut self.spectrum {
                tap.finish_offline(rate, end, |_, _, _| {});
            }
            if let Some(tap) = &mut self.constant_q {
                tap.finish_offline(end);
            }
            if let Some(tap) = &mut self.onset {
                tap.finish_offline(end);
            }
        }
    }
}

impl AudioClipAnalysis {
    pub fn loudness(&self) -> Option<LoudnessSnapshot> {
        self.taps.loudness.as_ref()?.shared().read()
    }
    pub fn read_loudness_histogram(&self, out: &mut LoudnessHistogram) -> bool {
        self.taps
            .loudness
            .as_ref()
            .is_some_and(|tap| tap.shared().read_histogram(out))
    }
    pub fn envelope(&self) -> Option<EnvelopeSnapshot> {
        self.taps.envelope.as_ref()?.shared().read()
    }
    #[cfg(feature = "analysis")]
    pub fn read_spectrum(&self, out: &mut crate::SpectrumSnapshot) -> bool {
        self.taps
            .spectrum
            .as_ref()
            .is_some_and(|tap| tap.shared().read_into(out))
    }
    #[cfg(feature = "analysis")]
    pub fn read_constant_q(&self, out: &mut crate::ConstantQSnapshot) -> bool {
        self.taps
            .constant_q
            .as_ref()
            .is_some_and(|tap| tap.shared().read_into(out))
    }
    #[cfg(feature = "analysis")]
    pub fn onset(&self) -> Option<crate::OnsetSnapshot> {
        self.taps.onset.as_ref()?.shared().read()
    }
    #[cfg(feature = "analysis")]
    pub fn poll_onset(&self) -> Option<crate::OnsetEvent> {
        self.taps.onset.as_ref()?.shared().poll()
    }
}
