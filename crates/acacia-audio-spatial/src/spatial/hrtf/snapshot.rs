use super::BuiltInSpatializer;
use acacia_audio_effects::{AudioProcessorSnapshotError, effects::snapshot};
use serde::{Deserialize, Serialize};

const MAGIC: [u8; 4] = *b"SPAT";

pub(super) fn size(kind: BuiltInSpatializer, state: impl Serialize) -> Result<usize, AudioProcessorSnapshotError> {
    postcard::experimental::serialized_size(&(MAGIC, kind, state))
        .map_err(|_| AudioProcessorSnapshotError::InvalidState)
}

pub(super) fn write(
    kind: BuiltInSpatializer,
    state: impl Serialize,
    output: &mut dyn std::io::Write,
) -> Result<usize, AudioProcessorSnapshotError> {
    snapshot::write_value((MAGIC, kind, state), output)
}

pub(super) fn read<'a, T: Deserialize<'a>>(
    kind: BuiltInSpatializer,
    input: &'a [u8],
) -> Result<T, AudioProcessorSnapshotError> {
    let mut reader = reader(kind, input)?;
    let state = reader.read()?;
    reader.finish()?;
    Ok(state)
}

pub(super) fn reader(
    kind: BuiltInSpatializer,
    input: &[u8],
) -> Result<snapshot::Reader<'_>, AudioProcessorSnapshotError> {
    snapshot::Reader::with_header((MAGIC, kind), input)
}
