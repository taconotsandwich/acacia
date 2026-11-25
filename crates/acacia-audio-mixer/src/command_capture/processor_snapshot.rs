use std::io::{self, Write};

use serde::{Serialize, Serializer, ser::SerializeSeq};

use acacia_audio_voice::voice::time_stretch::PreparedTimeStretch;

use acacia_audio_effects::DspEffect;
use acacia_audio_effects::DspSnapshotError;
test_access! {



pub(crate) struct BorrowedSampleBits<'a>(pub(crate) &'a [f32]);
}

impl Serialize for BorrowedSampleBits<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for sample in self.0 {
            sequence.serialize_element(&sample.to_bits())?;
        }
        sequence.end()
    }
}
test_access! {

pub(crate) struct BorrowedSnapshot<'a> {
    source: Source<'a>,
    size: usize,
}
}

enum Source<'a> {
    Empty,
    Effect(&'a dyn DspEffect),
    Analyzer(&'a dyn acacia_audio_analysis::AudioAnalyzer),
    TimeStretch(&'a PreparedTimeStretch),
    Spatializer(&'a dyn acacia_audio_spatial::HrtfSpatializer),
    Oscillator(&'a acacia_audio_voice::voice::oscillator::Oscillator),
    Granular(&'a acacia_audio_voice::voice::granular::Granulator),
    Stream(acacia_audio_voice::voice::stream::snapshot::BorrowedStreamSnapshot<'a>),
    Graph(&'a crate::source_graph::runtime::GraphRenderer),
    GraphClip(&'a dyn crate::source_graph::runtime::clip::GraphClip),
}

impl<'a> BorrowedSnapshot<'a> {
    pub(crate) fn byte_len(&self) -> usize {
        self.size
    }

    pub(crate) fn write(&self, output: &mut dyn Write) -> Result<usize, DspSnapshotError> {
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
            Source::GraphClip(processor) => processor.write_snapshot(output),
        }
    }

    pub(crate) fn empty() -> Self {
        Self {
            source: Source::Empty,
            size: 0,
        }
    }

    pub(crate) fn analyzer(
        analyzer: &'a dyn acacia_audio_analysis::AudioAnalyzer,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Analyzer(analyzer),
            size: analyzer.snapshot_size()?,
        })
    }
    test_access! {

        pub(crate) fn graph(
            processor: &'a crate::source_graph::runtime::GraphRenderer,
        ) -> Result<Self, DspSnapshotError> {
            Ok(Self {
                source: Source::Graph(processor),
                size: processor.snapshot_size()?,
            })
        }
    }

    pub(crate) fn graph_clip(
        processor: &'a dyn crate::source_graph::runtime::clip::GraphClip,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::GraphClip(processor),
            size: processor.snapshot_size()?,
        })
    }
    test_access! {

        pub(crate) fn stream(
            processor: &'a acacia_audio_voice::voice::stream::StreamingVoiceSource,
        ) -> Result<Self, DspSnapshotError> {
            let state = processor.snapshot();
            let size = state.size()?;
            Ok(Self {
                source: Source::Stream(state),
                size,
            })
        }
    }

    pub(crate) fn oscillator(
        processor: &'a acacia_audio_voice::voice::oscillator::Oscillator,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Oscillator(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub(crate) fn granular(
        processor: &'a acacia_audio_voice::voice::granular::Granulator,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Granular(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub(crate) fn spatializer(
        processor: &'a dyn acacia_audio_spatial::HrtfSpatializer,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Spatializer(processor),
            size: processor.snapshot_size()?,
        })
    }
    pub(crate) fn new(effect: &'a dyn DspEffect) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Effect(effect),
            size: effect.snapshot_size()?,
        })
    }

    pub(super) fn time_stretch(
        processor: &'a PreparedTimeStretch,
    ) -> Result<Self, DspSnapshotError> {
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
        let mut writer = SequenceWriter {
            sequence: serializer.serialize_seq(Some(self.size))?,
            remaining: self.size,
            error: None,
        };
        let result = self.write(&mut writer);
        if let Some(error) = writer.error {
            return Err(error);
        }
        let written = result.map_err(serde::ser::Error::custom)?;
        if written != self.size || writer.remaining != 0 {
            return Err(serde::ser::Error::custom("processor snapshot size changed"));
        }
        writer.sequence.end()
    }
}

struct SequenceWriter<S: SerializeSeq> {
    sequence: S,
    remaining: usize,
    error: Option<S::Error>,
}

impl<S: SerializeSeq> Write for SequenceWriter<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.error.is_some() || bytes.len() > self.remaining {
            return Err(io::ErrorKind::WriteZero.into());
        }
        for byte in bytes {
            if let Err(error) = self.sequence.serialize_element(byte) {
                self.error = Some(error);
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        self.remaining -= bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
