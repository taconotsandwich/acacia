use serde::{Deserialize, Serialize};

/// CSS / SVG `stroke-linecap`: how the open ends of a stroked path are capped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StrokeLinecap {
    #[default]
    Butt,
    Round,
    Square,
}

/// CSS / SVG `stroke-linejoin`: how corners between segments of a stroked path
/// are joined.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StrokeLinejoin {
    #[default]
    Miter,
    Round,
    Bevel,
}
