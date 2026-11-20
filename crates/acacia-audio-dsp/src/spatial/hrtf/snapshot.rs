use super::Spatializer;
use crate::DspSnapshotError;
use serde::{Deserialize, Serialize};

const MAGIC: [u8; 4] = *b"SPAT";

pub(super) fn size(kind: Spatializer, state: impl Serialize) -> Result<usize, DspSnapshotError> {
    postcard::experimental::serialized_size(&(MAGIC, kind, state))
        .map_err(|_| DspSnapshotError::InvalidState)
}

pub(super) fn write(
    kind: Spatializer,
    state: impl Serialize,
    output: &mut dyn std::io::Write,
) -> Result<usize, DspSnapshotError> {
    crate::dsp::snapshot::write_value((MAGIC, kind, state), output)
}

pub(super) fn read<'a, T: Deserialize<'a>>(
    kind: Spatializer,
    input: &'a [u8],
) -> Result<T, DspSnapshotError> {
    let mut reader = reader(kind, input)?;
    let state = reader.read()?;
    reader.finish()?;
    Ok(state)
}

pub(super) fn reader(
    kind: Spatializer,
    input: &[u8],
) -> Result<crate::dsp::snapshot::Reader<'_>, DspSnapshotError> {
    crate::dsp::snapshot::Reader::with_header((MAGIC, kind), input)
}
