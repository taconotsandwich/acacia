#![forbid(unsafe_code)]

use std::collections::HashMap;

use acacia_core::{Color, Entity};
use acacia_ecs::World;
use acacia_text::ShapedText;
use acacia_text::{TextAlign, TextDecorationStyle};
use acacia_text::{TextFieldState, TextSelection};
use acacia_ui_api::UIImageSampler;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_paint::{
    BatchKind, ClipId, ClipShape, NineSliceSource, UIBatch, UICanvasDrawEntry, UIColorMatrix, UIDrawList, UIEffect,
    UIGradientDrawInstance, UIGradientMask, UIGradientQuad, UIGradientStopGpu, UIImageInstance, UIImagePlacement,
    UIImageSource, UILayerId, UIMaskMode, UIMaskPlacement, UIMaskSource, UIOverlayDrawList, UIRectInstance,
    UIScreenCameraDrawList, UIShadowInstance, UITextInstance, UIWorldSpaceDrawList,
};
use acacia_ui_style::{
    BackgroundBox, BackgroundImage, BackgroundPositionAxis, BackgroundRepeat, BackgroundSize, BackgroundSizeValue,
    BorderImage, BorderImageSliceValue, BorderImageWidthValue, ComputedStyle, Display, FilterOp, LengthPercentage,
    MaskClip, MaskMode, OutlineStyle, PseudoElement, Visibility,
};

use acacia_ui_mount::canvas_state::UIDebugHighlight;
use acacia_ui_mount::ecs_dom::{UITreeView, UIWorldViews};
use acacia_ui_mount::geometry_cache::{
    BackgroundLayerGeometry, BackgroundLayerKind, ControlPartGeometry, GeometryCache, NineSliceGeometry, NodeGeometry,
    TextEffect,
};
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::mounted::generated::GeneratedBoxes;
use acacia_ui_mount::systems::geometry::boxes::{
    PaintedBox, background_paint_box, constrained_corner_radii, constrained_elliptical_corner_radii,
    containing_block_width, content_paint_box, has_elliptical_radii, has_nonzero_radii, padding_paint_box, paint_box,
    scalar_corner_radii,
};
use acacia_ui_mount::systems::geometry::clip_path::{clip_path_shape, transform_clip_shape};
use acacia_ui_mount::systems::geometry::image_values::{
    image_quad, ui_background_image_layout_at, ui_image_sampler, ui_mask_image_layout, ui_object_image_layout,
};
pub(crate) use acacia_ui_mount::systems::geometry::linear_rgba;
use acacia_ui_mount::systems::geometry::resolve_lp;

pub(crate) fn srgb_rgba(color: Color, opacity: f32) -> [f32; 4] {
    [color.r(), color.g(), color.b(), color.a() * opacity]
}

use acacia_ui_mount::systems::coordinates::ChildSpace;
use acacia_ui_mount::systems::{layout::canvas_screen_rect, ui_frame_context};

mod background;
mod border;
mod builder;
mod cache;
mod decoration;
mod draw;
mod generated_text;
mod geometry;
mod glyphs;
mod mount;
mod nine_slice;
mod outline;
mod path;
mod selection;
mod stacking;
mod system;
mod table;
mod vector;

use background::emit_background_layers;
use border::emit_borders_to_geo;
use builder::DrawListBuilder;
use cache::paint_node_cached;
use geometry::{
    ReplacedImage, SelectedRun, TextPositioning, emit_node_geometry_with_opacity, replay_geometry_with_opacity,
    replay_geometry_with_style, replay_outline_with_opacity,
};
use nine_slice::build_nine_slice;
use outline::push_outline;
use selection::push_selection_highlight;
pub use system::{changed_windows, ui_paint_system};

#[cfg(test)]
#[path = "tests/lib/border_geometry_tests/mod.rs"]
mod border_geometry_tests;
#[cfg(test)]
#[path = "tests/lib/selection_highlight_tests/mod.rs"]
mod selection_highlight_tests;
#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/test_support/mod.rs"]
pub mod test_support;
