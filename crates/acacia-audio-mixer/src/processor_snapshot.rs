use std::io::Write;

use serde::{Serialize, Serializer};

use acacia_audio_voice::voice::time_stretch::PreparedTimeStretch;

use acacia_audio_effects::AudioEffectProcessor;
use acacia_audio_effects::AudioProcessorSnapshotError;
pub struct BorrowedSnapshot<'a> {
    source: Source<'a>,
    size: usize,
}

enum Source<'a> {
    Empty,
    Effect(&'a dyn AudioEffectProcessor),
    Analyzer(&'a dyn acacia_audio_analysis::AudioAnalyzer),
    TimeStretch(&'a PreparedTimeStretch),
    Spatializer(&'a dyn acacia_audio_spatial::HrtfSpatializer),
    Oscillator(&'a acacia_audio_voice::voice::oscillator::Oscillator),
    Granular(&'a acacia_audio_voice::voice::granular::Granulator),
    Stream(acacia_audio_voice::voice::stream::snapshot::BorrowedStreamSnapshot<'a>),
    Graph(&'a acacia_audio_source_graph::runtime::GraphRenderer),
}

impl<'a> BorrowedSnapshot<'a> {
    pub fn byte_len(&self) -> usize {
        self.size
    }

    pub fn write(&self, output: &mut dyn Write) -> Result<usize, AudioProcessorSnapshotError> {
        match &self.source {
            Source::Empty => Ok(0),
            Source::Effect(effect) => effect.write_snapshot(output),
            Source::Analyzer(analyzer) => analyzer.write_snapshot(output),
            Source::TimeStretch(processor) => processor.write_snapshot(output),
            Source::Spatializer(processor) => processor.write_snapshot(output),
            Source::Oscillator(processor) => processor.write_snapshot(output),
            Source::Granular(processor) => processor.write_snapshot(output),
            Source::Stream(state) => state.write(output),
            Source::Graph(processor) => processor.write_snapshot(output),
        }
    }

    pub fn empty() -> Self {
        Self {
            source: Source::Empty,
            size: 0,
        }
    }

    pub fn analyzer(
        analyzer: &'a dyn acacia_audio_analysis::AudioAnalyzer,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: Source::Analyzer(analyzer),
            size: analyzer.snapshot_size()?,
        })
    }
    pub fn graph(
        processor: &'a acacia_audio_source_graph::runtime::GraphRenderer,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: Source::Graph(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub fn stream(
        processor: &'a acacia_audio_voice::voice::stream::StreamingVoiceSource,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        let state = processor.snapshot();
        let size = state.size()?;
        Ok(Self {
            source: Source::Stream(state),
            size,
        })
    }

    pub fn oscillator(
        processor: &'a acacia_audio_voice::voice::oscillator::Oscillator,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: Source::Oscillator(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub fn granular(
        processor: &'a acacia_audio_voice::voice::granular::Granulator,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: Source::Granular(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub fn spatializer(
        processor: &'a dyn acacia_audio_spatial::HrtfSpatializer,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: Source::Spatializer(processor),
            size: processor.snapshot_size()?,
        })
    }
    pub fn new(effect: &'a dyn AudioEffectProcessor) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: Source::Effect(effect),
            size: effect.snapshot_size()?,
        })
    }

    pub fn time_stretch(processor: &'a PreparedTimeStretch) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: Source::TimeStretch(processor),
            size: processor.snapshot_size()?,
        })
    }
}

// Stream bytes into the capture's bounded serializer. A large delay buffer
// must not allocate a full temporary snapshot before the payload limit applies.
impl Serialize for BorrowedSnapshot<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        acacia_audio_effects::effects::snapshot::serialize_writer_to_seq(
            self.size,
            serializer,
            "processor snapshot size changed",
            |writer| self.write(writer),
        )
    }
}
