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
