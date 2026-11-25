use super::AudioCommandReplay;
use crate::command_capture::analyzers::AnalyzerReader;
use acacia_audio_analysis::*;

impl AudioCommandReplay {
    /// Export PCM admitted to the original file writer after replay finishes.
    /// Encoding and speaker order match the original capture. Its filesystem
    /// errors are not replayed; this call reports errors at the supplied path.
    /// Export leaves the retained PCM intact, including after an I/O failure.
    #[cfg(feature = "wav")]
    pub fn export_capture(
        &mut self,
        analyzer: u64,
        path: impl AsRef<std::path::Path>,
    ) -> Result<crate::AudioCaptureStatus, acacia_audio_core::AudioError> {
        if !self.is_finished() {
            return Err(super::invalid(
                "captures can be exported after replay finishes",
            ));
        }
        match self.context.analyzers.reader_mut(analyzer) {
            Some(AnalyzerReader::FileCapture(capture)) => capture.export(path.as_ref()),
            _ => Err(super::invalid("recorded file capture is unavailable")),
        }
    }

    pub fn recording_status(
        &self,
        analyzer: u64,
    ) -> Option<acacia_audio_pcm::recording::AudioRecordingStatus> {
        match self.context.analyzers.reader(analyzer)? {
            AnalyzerReader::Recording(reader) => Some(reader.status()),
            _ => None,
        }
    }

    /// After replay finishes, take the frames admitted to this recording during
    /// the captured interval. A concurrent native `finish` may have returned a
    /// shorter prefix while its last callback was still writing.
    pub fn take_recording(
        &mut self,
        analyzer: u64,
    ) -> Result<acacia_audio_pcm::recording::AudioRecordedClip, acacia_audio_core::AudioError> {
        if !self.is_finished() {
            return Err(super::invalid(
                "recordings can be taken after replay finishes",
            ));
        }
        self.context
            .analyzers
            .take_recording(analyzer)
            .ok_or_else(|| super::invalid("recorded clip is unavailable"))
    }

    pub fn pcm_format(&self, analyzer: u64) -> Option<acacia_audio_pcm::AudioPcmFormat> {
        match self.context.analyzers.reader(analyzer)? {
            AnalyzerReader::Pcm(reader) => Some(reader.format()),
            _ => None,
        }
    }

    pub fn pcm_status(&self, analyzer: u64) -> Option<acacia_audio_pcm::AudioPcmStatus> {
        match self.context.analyzers.reader(analyzer)? {
            AnalyzerReader::Pcm(reader) => Some(reader.status()),
            _ => None,
        }
    }

    /// Read PCM admitted to the original subscription, including frames already
    /// read by its caller. Replay reads do not alter recorded overflow decisions.
    pub fn read_pcm(
        &mut self,
        analyzer: u64,
        output: &mut [f32],
    ) -> Result<acacia_audio_pcm::AudioPcmRead, acacia_audio_core::AudioError> {
        match self.context.analyzers.reader_mut(analyzer) {
            Some(AnalyzerReader::Pcm(reader)) => reader.read(output),
            _ => Err(super::invalid("recorded PCM reader is unavailable")),
        }
    }
    #[cfg(feature = "analysis")]
    pub fn onset(&self, analyzer: u64) -> Option<OnsetSnapshot> {
        match self.context.analyzers.reader(analyzer)? {
            AnalyzerReader::Onset(reader) => reader.read(),
            _ => None,
        }
    }

    /// Events follow recorded queue-admission decisions. Reading replayed events
    /// at a different pace does not change the recorded dropped-event counts.
    #[cfg(feature = "analysis")]
    pub fn poll_onset(&self, analyzer: u64) -> Option<OnsetEvent> {
        match self.context.analyzers.reader(analyzer)? {
            AnalyzerReader::Onset(reader) => reader.poll(),
            _ => None,
        }
    }
    /// Read a replayed tap by its recorded analyzer identity, including retired taps.
    pub fn envelope(&self, analyzer: u64) -> Option<EnvelopeSnapshot> {
        match self.context.analyzers.reader(analyzer)? {
            AnalyzerReader::Envelope(reader) => reader.read(),
            _ => None,
        }
    }

    pub fn loudness(&self, analyzer: u64) -> Option<LoudnessSnapshot> {
        match self.context.analyzers.reader(analyzer)? {
            AnalyzerReader::Loudness(reader) => reader.read(),
            _ => None,
        }
    }

    pub fn read_loudness_histogram(&self, analyzer: u64, output: &mut LoudnessHistogram) -> bool {
        match self.context.analyzers.reader(analyzer) {
            Some(AnalyzerReader::Loudness(reader)) => reader.read_histogram(output),
            _ => false,
        }
    }

    #[cfg(feature = "analysis")]
    pub fn read_spectrum(&self, analyzer: u64, output: &mut SpectrumSnapshot) -> bool {
        match self.context.analyzers.reader(analyzer) {
            Some(AnalyzerReader::Spectrum(reader)) => reader.read_into(output),
            _ => false,
        }
    }

    #[cfg(feature = "analysis")]
    pub fn read_constant_q(&self, analyzer: u64, output: &mut ConstantQSnapshot) -> bool {
        match self.context.analyzers.reader(analyzer) {
            Some(AnalyzerReader::ConstantQ(reader)) => reader.read_into(output),
            _ => false,
        }
    }
}
