//! Residency and loading state of a runtime asset handle.

/// Residency and loading state of an asset handle in the asset server.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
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
    pub const fn from_u8(v: u8) -> Self {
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
mod tests {
    use super::AssetState;

    #[test]
    fn discriminants_and_from_u8_round_trip() {
        let states = [
            AssetState::NotLoaded,
            AssetState::Loading,
            AssetState::Loaded,
            AssetState::Failed,
            AssetState::Missing,
        ];
        for (expected, state) in states.into_iter().enumerate() {
            assert_eq!(state as u8, expected as u8);
            assert_eq!(AssetState::from_u8(expected as u8), state);
        }
        assert_eq!(AssetState::from_u8(99), AssetState::NotLoaded);
    }
}
