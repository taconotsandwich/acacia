#[cfg(feature = "analysis")]
use acacia_audio_analysis::{AudioConstantQSnapshot, AudioOnsetEvent, AudioOnsetSnapshot, AudioSpectrumSnapshot};
use acacia_audio_analysis::{AudioEnvelopeSnapshot, AudioLoudnessHistogram, AudioLoudnessSnapshot};

use super::AudioCommandCaptureLog;
use crate::control_host::DeviceHost;

use acacia_audio_capture::host::Rehost;
use acacia_audio_core::{AudioError, AudioMemory};

pub struct AudioCommandCapture {
    pub(crate) inner: acacia_audio_capture::AudioCommandCapture,
}
impl AudioCommandCapture {
    pub fn stop(&self) {
        self.inner.stop();
    }
    pub fn snapshot(&self) -> AudioCommandCaptureLog {
        self.inner.snapshot().rehost::<DeviceHost>()
    }
}
impl acacia_audio_capture_api::AudioCommandCaptureInternal for AudioCommandCapture {
    #[cfg(feature = "script-bridge")]
    fn memory(&self) -> &AudioMemory {
        acacia_audio_capture_api::AudioCommandCaptureInternal::memory(&self.inner)
    }
}
pub struct AudioCommandReplay {
    inner: acacia_audio_capture::AudioCommandReplay,
}
impl AudioCommandReplay {
    pub fn new(log: AudioCommandCaptureLog, memory: &AudioMemory) -> Result<Self, AudioError> {
        acacia_audio_capture::AudioCommandReplay::new(log.rehost::<acacia_audio_source_graph::MixerHost>(), memory)
            .map(|inner| Self { inner })
    }
    pub fn channels(&self) -> u16 {
        self.inner.channels()
    }
    pub fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }
    pub fn position_frames(&self) -> u64 {
        self.inner.position_frames()
    }
    pub fn total_frames(&self) -> u64 {
        self.inner.total_frames()
    }
    pub fn is_finished(&self) -> bool {
        self.inner.is_finished()
    }
    pub fn render(&mut self, output: &mut [f32]) -> Result<usize, AudioError> {
        self.inner.render(output)
    }
}

impl Drop for AudioCommandCapture {
    fn drop(&mut self) {
        // The inner capture owns shutdown; keep the public Drop implementation.
    }
}

impl AudioCommandReplay {
    #[cfg(feature = "wav")]
    pub fn export_capture(
        &mut self,
        analyzer: u64,
        path: impl AsRef<std::path::Path>,
    ) -> Result<acacia_audio_mixer::mixer::capture::AudioCaptureStatus, acacia_audio_core::AudioError> {
        self.inner.export_capture(analyzer, path)
    }

    pub fn recording_status(&self, analyzer: u64) -> Option<acacia_audio_pcm::recording::AudioRecordingStatus> {
        self.inner.recording_status(analyzer)
    }

    pub fn take_recording(
        &mut self,
        analyzer: u64,
    ) -> Result<acacia_audio_pcm::recording::AudioRecordedClip, acacia_audio_core::AudioError> {
        self.inner.take_recording(analyzer)
    }

    pub fn pcm_format(&self, analyzer: u64) -> Option<acacia_audio_pcm::AudioPcmFormat> {
        self.inner.pcm_format(analyzer)
    }

    pub fn pcm_status(&self, analyzer: u64) -> Option<acacia_audio_pcm::AudioPcmStatus> {
        self.inner.pcm_status(analyzer)
    }

    pub fn read_pcm(
        &mut self,
        analyzer: u64,
        output: &mut [f32],
    ) -> Result<acacia_audio_pcm::AudioPcmRead, acacia_audio_core::AudioError> {
        self.inner.read_pcm(analyzer, output)
    }
    #[cfg(feature = "analysis")]
    pub fn onset(&self, analyzer: u64) -> Option<AudioOnsetSnapshot> {
        self.inner.onset(analyzer)
    }
    #[cfg(feature = "analysis")]
    pub fn poll_onset(&self, analyzer: u64) -> Option<AudioOnsetEvent> {
        self.inner.poll_onset(analyzer)
    }

    pub fn envelope(&self, analyzer: u64) -> Option<AudioEnvelopeSnapshot> {
        self.inner.envelope(analyzer)
    }

    pub fn loudness(&self, analyzer: u64) -> Option<AudioLoudnessSnapshot> {
        self.inner.loudness(analyzer)
    }

    pub fn read_loudness_histogram(&self, analyzer: u64, output: &mut AudioLoudnessHistogram) -> bool {
        self.inner.read_loudness_histogram(analyzer, output)
    }
    #[cfg(feature = "analysis")]
    pub fn read_spectrum(&self, analyzer: u64, output: &mut AudioSpectrumSnapshot) -> bool {
        self.inner.read_spectrum(analyzer, output)
    }
    #[cfg(feature = "analysis")]
    pub fn read_constant_q(&self, analyzer: u64, output: &mut AudioConstantQSnapshot) -> bool {
        self.inner.read_constant_q(analyzer, output)
    }
}

#[cfg(feature = "test-support")]
impl std::ops::Deref for AudioCommandCapture {
    type Target = acacia_audio_capture::AudioCommandCapture;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}
