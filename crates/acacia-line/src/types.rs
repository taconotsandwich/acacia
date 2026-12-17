/// Controls how the ribbon mesh is oriented relative to the camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum LineAlignment {
    /// Ribbon always faces the camera (billboard). Default.
    #[default]
    View = 0,
    /// Ribbon aligned to the entity's local Z axis.
    TransformZ = 1,
}

impl LineAlignment {
    /// Convert from an integer (for FFI). Returns `None` for invalid values.
    #[doc(hidden)]
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::View),
            1 => Some(Self::TransformZ),
            _ => None,
        }
    }
}

/// Controls how UV.x coordinates are computed along the ribbon length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum TextureMode {
    /// UV.x stretches 0..1 across the entire line length.
    #[default]
    Stretch = 0,
    /// UV.x tiles based on world-space distance.
    Tile = 1,
    /// UV.x spans 0..1 within each segment.
    DistributePerSegment = 2,
}

impl TextureMode {
    /// Convert from an integer (for FFI). Returns `None` for invalid values.
    #[doc(hidden)]
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Stretch),
            1 => Some(Self::Tile),
            2 => Some(Self::DistributePerSegment),
            _ => None,
        }
    }
}
