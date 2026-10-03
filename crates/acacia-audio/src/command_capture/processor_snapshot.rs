use std::io::{self, Write};

use serde::{Serialize, Serializer, ser::SerializeSeq};

use crate::voice::time_stretch::PreparedTimeStretch;
use crate::{DspEffect, DspSnapshotError};

pub(crate) struct BorrowedSampleBits<'a>(pub(crate) &'a [f32]);

impl Serialize for BorrowedSampleBits<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for sample in self.0 {
            sequence.serialize_element(&sample.to_bits())?;
        }
        sequence.end()
    }
}

pub(crate) struct BorrowedSnapshot<'a> {
    source: Source<'a>,
    size: usize,
}

enum Source<'a> {
    Effect(&'a dyn DspEffect),
    TimeStretch(&'a PreparedTimeStretch),
    Spatializer(&'a dyn crate::HrtfSpatializer),
    Oscillator(&'a crate::voice::oscillator::Oscillator),
    Granular(&'a crate::voice::granular::Granulator),
    Stream(crate::voice::stream::snapshot::BorrowedStreamSnapshot<'a>),
    Graph(&'a crate::source_graph::runtime::GraphRenderer),
    GraphClip(&'a crate::mixer::state::GraphClip),
}

impl<'a> BorrowedSnapshot<'a> {
    pub(crate) fn graph(
        processor: &'a crate::source_graph::runtime::GraphRenderer,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Graph(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub(crate) fn graph_clip(
        processor: &'a crate::mixer::state::GraphClip,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::GraphClip(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub(crate) fn stream(
        processor: &'a crate::voice::stream::StreamingVoiceSource,
    ) -> Result<Self, DspSnapshotError> {
        let state = processor.snapshot();
        let size = state.size()?;
        Ok(Self {
            source: Source::Stream(state),
            size,
        })
    }

    pub(crate) fn oscillator(
        processor: &'a crate::voice::oscillator::Oscillator,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Oscillator(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub(crate) fn granular(
        processor: &'a crate::voice::granular::Granulator,
    ) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            source: Source::Granular(processor),
            size: processor.snapshot_size()?,
        })
    }

    pub(crate) fn spatializer(
        processor: &'a dyn crate::HrtfSpatializer,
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
        let result = match &self.source {
            Source::Effect(effect) => effect.write_snapshot(&mut writer),
            Source::TimeStretch(processor) => processor.write_snapshot(&mut writer),
            Source::Spatializer(processor) => processor.write_snapshot(&mut writer),
            Source::Oscillator(processor) => processor.write_snapshot(&mut writer),
            Source::Granular(processor) => processor.write_snapshot(&mut writer),
            Source::Stream(state) => state.write(&mut writer),
            Source::Graph(processor) => processor.write_snapshot(&mut writer),
            Source::GraphClip(processor) => processor.write_snapshot(&mut writer),
        };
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
