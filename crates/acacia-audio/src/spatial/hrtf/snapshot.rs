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
    let ((magic, saved_kind, state), remaining): (([u8; 4], Spatializer, T), _) =
        postcard::take_from_bytes(input).map_err(|_| DspSnapshotError::InvalidState)?;
    if magic != MAGIC || kind != saved_kind || !remaining.is_empty() {
        return Err(DspSnapshotError::InvalidState);
    }
    Ok(state)
}
