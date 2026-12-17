//! Typed style payloads shared by the cascade, the presentation surface, and
//! every generated language binding.

mod effect;
mod paint;
mod track;
mod units;
mod value;

pub use effect::{
    UIBlendMode, UIDropShadow, UIEase, UIFilterItem, UIFilterItemData, UIFilterItemKind, UIFilterList, UITransformList,
    UITransformMatrix3d, UITransformOp, UITransformOpData, UITransformOpKind, UITransformRotation3d, UITransformScale,
    UITransformScale3d,
};
pub use paint::{
    UIBackgroundRepeatStyle, UIClipCircle, UIClipEllipse, UIClipInset, UIClipPath, UIClipPathData, UIClipPathKind,
    UIClipPolygon, UIFillRule, UIGradient, UIGradientConic, UIGradientGeometry, UIGradientGeometryData, UIGradientKind,
    UIGradientRadial, UIGradientStop, UIImageSampler, UIObjectFit, UIRadialGradientShape, UIShadow,
};
pub use track::{UITrack, UITrackKind, UITrackRepeat, UITrackRepeatData, UITrackRepeatKind};
pub use units::{
    UIAngle, UICornerRadii, UIDuration, UIEdgeSizes, UILengthPercentage, UILengthPercentageUnit, UIPosition2,
};
pub use value::{UIPropertyValue, UIPropertyValueData, UIPropertyValueKind, UITextRange};

#[cfg(test)]
#[path = "tests/style/mod.rs"]
mod tests;
