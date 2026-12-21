//! Compiled assets and presentation facts crossing the editor play boundary.

mod address;
mod capture;
mod model;
mod restore;

use acacia_ecs::World;

use crate::MountedUIInstance;

const SCHEMA: u32 = 2;
const MAGIC: &[u8; 8] = b"ACUIVIEW";

/// A refused presentation snapshot. The receiving mount remains unchanged.
#[derive(Debug)]
pub struct UISnapshotError(String);

impl std::fmt::Display for UISnapshotError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for UISnapshotError {}

fn invalid(message: impl std::fmt::Display) -> UISnapshotError {
    UISnapshotError(message.to_string())
}

/// Capture the compiled asset and the live presentation it owns as opaque bytes.
pub fn capture(world: &World, state: &MountedUIInstance) -> Result<Vec<u8>, UISnapshotError> {
    let snapshot = capture::capture(world, state)?;
    let mut bytes = MAGIC.to_vec();
    bytes.extend(postcard::to_allocvec(&snapshot).map_err(invalid)?);
    Ok(bytes)
}

/// Validate and restore through the compiled loader and canonical projector.
pub fn restore(world: &mut World, state: &mut MountedUIInstance, bytes: &[u8]) -> Result<(), UISnapshotError> {
    let payload = bytes
        .strip_prefix(MAGIC)
        .ok_or_else(|| invalid("invalid UI snapshot magic"))?;
    let (snapshot, trailing): (model::Snapshot, _) = postcard::take_from_bytes(payload).map_err(invalid)?;
    if !trailing.is_empty() || snapshot.schema != SCHEMA {
        return Err(invalid("unsupported UI snapshot schema or trailing data"));
    }
    restore::restore(world, state, snapshot)
}

#[cfg(test)]
#[path = "tests/snapshot/mod.rs"]
mod tests;
