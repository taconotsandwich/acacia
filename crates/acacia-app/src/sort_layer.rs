use serde::{Deserialize, Serialize};

/// A sort layer of the project, by the index of its name in the render
/// crate's `SortLayerSettings::layers`. Every renderer that sorts draws a
/// lower layer before a higher one, whatever its [`SortOrder`]; an index past
/// the configured layers still sorts by its value.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SortLayer(u8);

impl SortLayer {
    /// The layer at `index` in `SortLayerSettings::layers`.
    #[must_use]
    pub const fn new(index: u8) -> Self {
        Self(index)
    }

    /// The layer's index in `SortLayerSettings::layers`.
    #[must_use]
    pub const fn index(self) -> u8 {
        self.0
    }
}

/// Where a renderer draws within its [`SortLayer`]: a lower order draws
/// first, so a higher one shows on top.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SortOrder(i16);

impl SortOrder {
    /// The order `value`.
    #[must_use]
    pub const fn new(value: i16) -> Self {
        Self(value)
    }

    /// The order's value.
    #[must_use]
    pub const fn value(self) -> i16 {
        self.0
    }
}

#[cfg(test)]
#[path = "tests/sort_layer.rs"]
mod tests;
