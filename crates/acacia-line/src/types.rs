/// Controls how the ribbon mesh is oriented relative to the camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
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
#[non_exhaustive]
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

/// Why a value of a [`LineRenderer`](crate::LineRenderer) or a
/// [`TrailRenderer`](crate::TrailRenderer) was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum LineRendererError {
    #[error("a width must be finite and not negative")]
    InvalidWidth,
    #[error("the time a trail point lasts must be finite and not negative")]
    InvalidTime,
    #[error("the distance between trail points must be finite and not negative")]
    InvalidVertexDistance,
    #[error("a color channel must be from 0 to 1")]
    InvalidColor,
    #[error("point {index} has a component that is NaN or infinite")]
    NonFinitePosition { index: usize },
    #[error("there is no point {index}: the line has {point_count}")]
    PointOutOfBounds { index: usize, point_count: usize },
}
