//! Typed style payloads shared by the cascade, the presentation surface, and
//! every generated language binding.

mod effect;
mod paint;
mod track;
mod units;
mod value;

pub use effect::{
    UiCubicBezier, UiDropShadow, UiFilterItem, UiFilterItemData, UiFilterItemKind, UiFilterList,
    UiStepPosition, UiSteps, UiTimingFunction, UiTimingFunctionData, UiTimingFunctionKind,
    UiTransformList, UiTransformMatrix3d, UiTransformOp, UiTransformOpData, UiTransformOpKind,
    UiTransformRotation3d, UiTransformScale, UiTransformScale3d,
};
pub use paint::{
    UiClipCircle, UiClipEllipse, UiClipInset, UiClipPath, UiClipPathData, UiClipPathKind,
    UiClipPolygon, UiFillRule, UiGradient, UiGradientConic, UiGradientGeometry,
    UiGradientGeometryData, UiGradientKind, UiGradientRadial, UiGradientStop,
    UiRadialGradientShape, UiShadow,
};
pub use track::{UiTrack, UiTrackKind, UiTrackRepeat, UiTrackRepeatData, UiTrackRepeatKind};
pub use units::{
    UiAngle, UiCornerRadii, UiDuration, UiEdgeSizes, UiLengthPercentage, UiLengthPercentageUnit,
    UiPosition2,
};
pub use value::{UiPropertyValue, UiPropertyValueData, UiPropertyValueKind, UiRange};

#[cfg(test)]
#[path = "tests/style/mod.rs"]
mod tests;
