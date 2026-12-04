use serde::{Deserialize, Serialize};

/// Compression algorithm applied to packed content groups.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackCompression {
    None = 0,
    Lz4 = 1,
    #[default]
    Zstd = 2,
}

impl PackCompression {
    /// Canonical lowercase name for manifests and catalogs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Lz4 => "lz4",
            Self::Zstd => "zstd",
        }
    }

    /// Binary format tag byte (`0` = None, `1` = Lz4, `2` = Zstd).
    #[must_use]
    pub const fn to_tag(self) -> u8 {
        self as u8
    }

    /// Decode a binary format tag byte.
    #[must_use]
    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Self::None),
            1 => Some(Self::Lz4),
            2 => Some(Self::Zstd),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "tests/compression.rs"]
mod tests;
