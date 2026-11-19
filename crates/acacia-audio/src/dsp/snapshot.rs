use std::io::{self, Write};

use serde::{Deserialize, Serialize};

use super::{DspEffectKind, DspParam};

mod reader;
pub(crate) use reader::{Reader, Sequence};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DspSnapshotError {
    #[error("this processor does not support snapshots")]
    Unsupported,
    #[error("the processor snapshot writer rejected the output")]
    WriteFailed,
    #[error("invalid processor snapshot or mismatched preparation")]
    InvalidState,
}

pub(super) fn size(kind: DspEffectKind, state: impl Serialize) -> Result<usize, DspSnapshotError> {
    postcard::experimental::serialized_size(&(kind as u8, state))
        .map_err(|_| DspSnapshotError::InvalidState)
}

pub(super) fn write(
    kind: DspEffectKind,
    state: impl Serialize,
    output: &mut dyn Write,
) -> Result<usize, DspSnapshotError> {
    write_value((kind as u8, state), output)
}

pub(crate) fn write_value(
    value: impl Serialize,
    output: &mut dyn Write,
) -> Result<usize, DspSnapshotError> {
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
        .map_err(|_| DspSnapshotError::WriteFailed)
}

pub(super) fn read<'a, T: Deserialize<'a>>(
    kind: DspEffectKind,
    input: &'a [u8],
) -> Result<T, DspSnapshotError> {
    let ((saved_kind, state), remaining): ((u8, T), _) =
        postcard::take_from_bytes(input).map_err(|_| DspSnapshotError::InvalidState)?;
    if saved_kind != kind as u8 || !remaining.is_empty() {
        return Err(DspSnapshotError::InvalidState);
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

pub(super) fn parameters(values: &[f32], params: &[DspParam]) -> bool {
    values.len() >= params.len()
        && values.iter().all(|value| value.is_finite())
        && values.iter().zip(params).all(|(value, param)| {
            param
                .float_bounds()
                .is_some_and(|(min, max, _)| (min..=max).contains(value))
        })
}
