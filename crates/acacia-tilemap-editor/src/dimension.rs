use core::fmt;

/// The dimension selector passed to shared tilemap editor routes and handlers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TilemapDimension {
    D2,
    D3,
}

impl TilemapDimension {
    /// Every supported tilemap dimension.
    pub const ALL: [Self; 2] = [Self::D2, Self::D3];

    /// Canonical wire string for this dimension.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::D2 => "2d",
            Self::D3 => "3d",
        }
    }

    /// Parses a canonical wire string (`"2d"` or `"3d"`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "2d" => Some(Self::D2),
            "3d" => Some(Self::D3),
            _ => None,
        }
    }
}

impl fmt::Display for TilemapDimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
