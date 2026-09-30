use super::AudioCommandReplay;
use crate::analysis::*;
use crate::command_capture::analyzers::AnalyzerReader;

impl AudioCommandReplay {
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
