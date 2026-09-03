use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ui_controls::TextSelection;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::{
    BatchKind, NineSliceSource, UiBackgroundImageLayout, UiBackgroundPositionAxis,
    UiBackgroundRepeatStyle, UiBackgroundSize, UiBackgroundSizeValue, UiBatch, UiCanvasDrawEntry,
    UiDrawList, UiDynamicSourceId, UiImageInstance, UiImageLength, UiImagePlacement,
    UiImageSampler, UiImageSource, UiObjectFit, UiObjectImageLayout, UiOverlayDrawList, UiPainter,
    UiRectInstance, UiScreenCameraDrawList, UiShadowInstance, UiTextInstance, UiWorldSpaceDrawList,
    DEFAULT_PRIMARY_WINDOW_SIZE,
};
use acacia_ui_style::{
    BackgroundBox, BackgroundPositionAxis, BackgroundRepeatStyle, BackgroundSize,
    BackgroundSizeValue, BorderImage, BorderImageSliceValue, BorderImageWidthValue, Color,
    ComputedStyle, Display, ImageRendering, LengthPercentage, ObjectFit, PseudoElement, Sides,
    TextAlign, TextDecorationStyle, Visibility,
};
use acacia_ui_text::ShapedText;
use acacia_window::PRIMARY_WINDOW_ID;

use crate::canvas::CanvasScaleMode;
use crate::canvas_state::{TextMeasureKey, UiDebugHighlight, UiTextComposition};
use crate::geometry_cache::{GeometryCache, NineSliceGeometry, NodeGeometry};
use crate::mounted::generated::GeneratedBoxes;
use crate::mounted::{MountedDom, UiDocumentStore};

use super::{
    authoring_screen_camera_target, screen_camera_viewport_for_state, screen_space_rect,
    ui_frame_context,
};

mod boxes;
mod builder;
mod cache;
mod decoration;
mod geometry;
mod nine_slice;
mod selection;
mod system;

use boxes::{background_paint_box, sides_px};
use builder::DrawListBuilder;
use cache::paint_node_cached;
#[cfg(test)]
pub(super) use geometry::line_text_offset_x;
#[cfg(test)]
use geometry::{constrained_corner_radii, emit_borders_to_geo};
use geometry::{
    emit_node_geometry_with_opacity, replay_geometry, replay_geometry_with_opacity,
    ui_image_sampler, ReplacedImage, SelectedRun, TextPositioning,
};
pub(super) use nine_slice::build_nine_slice;
use nine_slice::resolve_lp;
use selection::push_selection_highlight;
pub use system::ui_paint_system;

#[cfg(test)]
#[path = "../tests/systems/paint/border_geometry_tests/mod.rs"]
mod border_geometry_tests;
#[cfg(test)]
#[path = "../tests/systems/paint/selection_highlight_tests/mod.rs"]
mod selection_highlight_tests;
