use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::{
    BatchKind, ClipId, ClipShape, NineSliceSource, UiBackgroundImageLayout,
    UiBackgroundPositionAxis, UiBackgroundRepeatStyle, UiBackgroundSize, UiBackgroundSizeValue,
    UiBatch, UiCanvasDrawEntry, UiDrawList, UiFilterOp, UiGradientDrawInstance, UiGradientQuad,
    UiGradientRamps, UiImageInstance, UiImageLength, UiImagePlacement, UiImageSampler,
    UiImageSource, UiLayerEffect, UiLayerId, UiMaskMode, UiObjectFit, UiObjectImageLayout,
    UiOverlayDrawList, UiRectInstance, UiScreenCameraDrawList, UiShadowInstance, UiTextInstance,
    UiWorldSpaceDrawList,
};
use acacia_ui_style::{
    BackgroundBox, BackgroundImage, BackgroundPosition, BackgroundPositionAxis,
    BackgroundRepeatStyle, BackgroundSize, BackgroundSizeValue, BorderImage, BorderImageSliceValue,
    BorderImageWidthValue, ClipPath, Color, ComputedStyle, Corners, Display, FillRule, FilterOp,
    ImageRendering, LengthPercentage, MaskMode, ObjectFit, OutlineStyle, PseudoElement,
    ShapeRadius, Sides, TextAlign, TextDecorationStyle, Visibility,
};
use acacia_ui_text::ShapedText;
use acacia_ui_text::{TextFieldState, TextSelection};

use crate::canvas_state::{TextMeasureKey, UiDebugHighlight};
use crate::geometry_cache::{GeometryCache, NineSliceGeometry, NodeGeometry};
use crate::mounted::generated::GeneratedBoxes;
use crate::mounted::{MountedDom, UiDocumentStore};

use super::coordinates::ChildSpace;
use super::{
    authoring_screen_camera_target, screen_camera_viewport_for_state, screen_space_rect,
    ui_frame_context,
};

// Computed styles and the public style ABI keep authored sRGB values. Paint
// instances and sampled images meet in linear RGB at this boundary.
pub(super) fn linear_rgba(color: Color, opacity: f32) -> [f32; 4] {
    acacia_ui_paint::srgb_to_linear([color.r, color.g, color.b, color.a * opacity])
}

mod background;
mod boxes;
mod builder;
mod cache;
mod clip_path;
mod decoration;
mod generated_text;
mod geometry;
pub(crate) mod image_values;
mod mount;
mod nine_slice;
mod outline;
mod path;
mod selection;
mod system;

use background::emit_background_image;
use boxes::{PaintedBox, background_paint_box, sides_px};
use builder::DrawListBuilder;
use cache::paint_node_cached;
pub(crate) use clip_path::clip_path_shape;
use generated_text::paint_generated_box;
#[cfg(test)]
pub(super) use geometry::line_text_offset_x;
use geometry::{
    ReplacedImage, SelectedRun, TextPositioning, constrain_corner_radii,
    emit_node_geometry_with_opacity, replay_geometry_with_opacity, replay_outline_with_opacity,
};
#[cfg(test)]
use geometry::{constrained_corner_radii, emit_borders_to_geo};
use image_values::{
    image_quad, ui_background_image_layout, ui_image_sampler, ui_object_image_layout,
};
pub(super) use nine_slice::build_nine_slice;
use nine_slice::resolve_lp;
mod world_text;
use outline::push_outline;
use selection::push_selection_highlight;
pub use system::ui_paint_system;

#[cfg(test)]
#[path = "../tests/systems/paint/border_geometry_tests/mod.rs"]
mod border_geometry_tests;
#[cfg(test)]
#[path = "../tests/systems/paint/selection_highlight_tests/mod.rs"]
mod selection_highlight_tests;
