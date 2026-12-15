use std::io::{self, Write};

use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};

use super::{AudioEffectKind, AudioEffectParameterInfo};

mod reader;
pub use reader::{Reader, Sequence};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AudioProcessorSnapshotError {
    #[error("this processor does not support snapshots")]
    Unsupported,
    #[error("the processor snapshot writer rejected the output")]
    WriteFailed,
    #[error("invalid processor snapshot or mismatched preparation")]
    InvalidState,
}

pub(super) fn size(kind: AudioEffectKind, state: impl Serialize) -> Result<usize, AudioProcessorSnapshotError> {
    postcard::experimental::serialized_size(&(kind as u8, state)).map_err(|_| AudioProcessorSnapshotError::InvalidState)
}

pub(super) fn write(
    kind: AudioEffectKind,
    state: impl Serialize,
    output: &mut dyn Write,
) -> Result<usize, AudioProcessorSnapshotError> {
    write_value((kind as u8, state), output)
}

pub fn write_value(value: impl Serialize, output: &mut dyn Write) -> Result<usize, AudioProcessorSnapshotError> {
    struct Counter<'a> {
        output: &'a mut dyn Write,
        written: usize,
    }
    impl Write for Counter<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let count = self.output.write(bytes)?;
            self.written += count;
            Ok(count)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.output.flush()
        }
    }
    postcard::to_io(&value, Counter { output, written: 0 })
        .map(|writer| writer.written)
        .map_err(|_| AudioProcessorSnapshotError::WriteFailed)
}

pub(super) fn read<'a, T: Deserialize<'a>>(
    kind: AudioEffectKind,
    input: &'a [u8],
) -> Result<T, AudioProcessorSnapshotError> {
    let ((saved_kind, state), remaining): ((u8, T), _) =
        postcard::take_from_bytes(input).map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
    if saved_kind != kind as u8 || !remaining.is_empty() {
        return Err(AudioProcessorSnapshotError::InvalidState);
    }
    Ok(state)
}

/// State added after a snapshot layout shipped. It writes nothing when absent,
/// so an effect that does not use the addition keeps its old bytes, and readers
/// tell the layouts apart by whether input remains.
pub(super) struct Trailer<T>(pub(super) Option<T>);

impl<T: Serialize> Serialize for Trailer<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Some(value) => value.serialize(serializer),
            None => serializer.serialize_unit(),
        }
    }
}

pub(super) fn parameters(values: &[f32], params: &[AudioEffectParameterInfo]) -> bool {
    values.len() >= params.len()
        && values.iter().all(|value| value.is_finite())
        && values.iter().zip(params).all(|(value, param)| {
            param
                .float_bounds()
                .is_some_and(|(min, max, _)| (min..=max).contains(value))
        })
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

/// Stream `size` snapshot bytes directly into a Serde sequence without
/// allocating an intermediate snapshot buffer.
pub fn serialize_writer_to_seq<S: Serializer>(
    size: usize,
    serializer: S,
    size_mismatch_msg: &'static str,
    write_snapshot: impl FnOnce(&mut dyn Write) -> Result<usize, AudioProcessorSnapshotError>,
) -> Result<S::Ok, S::Error> {
    let mut writer = SequenceWriter {
        sequence: serializer.serialize_seq(Some(size))?,
        remaining: size,
        error: None,
    };
    let result = write_snapshot(&mut writer);
    if let Some(error) = writer.error {
        return Err(error);
    }
    let written = result.map_err(serde::ser::Error::custom)?;
    if written != size || writer.remaining != 0 {
        return Err(serde::ser::Error::custom(size_mismatch_msg));
    }
    writer.sequence.end()
}
