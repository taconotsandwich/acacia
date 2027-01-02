//! Residency and loading state of a runtime asset handle.

/// Residency and loading state of an asset handle in the asset server.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AssetState {
    /// Handle created, not yet queued.
    #[default]
    NotLoaded = 0,
    /// Decode or I/O in flight on a worker thread.
    Loading = 1,
    /// Asset ready to read.
    Loaded = 2,
    /// Loader returned an error or checksum mismatch.
    Failed = 3,
    /// Asset not found in any loaded catalog.
    Missing = 4,
}

impl AssetState {
    /// Converts a raw byte discriminant back into an [`AssetState`],
    /// defaulting out-of-range values to [`AssetState::NotLoaded`].
    pub(crate) const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::NotLoaded,
            1 => Self::Loading,
            2 => Self::Loaded,
            3 => Self::Failed,
            4 => Self::Missing,
            _ => Self::NotLoaded,
        }
    }
}

#[cfg(test)]
#[path = "tests/asset_state.rs"]
mod tests;
