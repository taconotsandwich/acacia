//! The systems tests that reach paint and not input: they run
//! `ui_paint_system` or a paint helper.

use super::build_nine_slice;
use super::geometry::line_text_offset_x;
use crate::test_support::*;
use crate::*;
use acacia_ui_mount::systems::*;
use acacia_ui_mount::test_support::systems::*;
use acacia_ui_mount::test_support::{number_value, px_value};

mod box_surfaces_tests;
mod grid_placement;
mod stacking_tests;

mod canvas_mount;
mod colors;
pub(crate) mod draw_list;
mod inline_spans;
pub(crate) mod retained_collections;
pub(crate) mod vector_image;
pub(crate) mod vector_path;
mod world_text;
mod writable_text;
include!("frame_scope_and_scratch.rs");
include!("style.rs");
include!("window_partition.rs");
include!("window_views.rs");
include!("paint_and_css.rs");
include!("native_controls.rs");
include!("controls_and_nine_slice.rs");
include!("text_input_placeholder.rs");
include!("field_content.rs");
include!("scrollbars.rs");
include!("scrollbar_style.rs");
include!("overflow.rs");
include!("clip_tree.rs");
include!("clip_path.rs");
include!("popups.rs");
include!("visual_order.rs");
include!("inline_layout.rs");
include!("text_scale.rs");
include!("text_atlas_growth.rs");
include!("text_decoration.rs");
mod text_ranges;
mod text_selection;
pub(crate) mod text_shadow;
mod text_stroke;
include!("outline.rs");
include!("generated_boxes.rs");
include!("generated_content.rs");
include!("replaced_images.rs");
include!("background_clip.rs");
include!("transforms.rs");
include!("transforms_3d.rs");
include!("hit_test_alpha.rs");
include!("layers.rs");
include!("masks.rs");
include!("filters.rs");
include!("blends.rs");
include!("gradient_background.rs");

use acacia_ecs::World;

use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode};

use acacia_ui_mount::canvas_state::UiFontAssets;

use acacia_ui_mount::mounted::UiDocumentStore;

use acacia_loader::AssetServer;

use acacia_ui_layout::DirtyFlags;

use {
    acacia_ui_paint::BatchKind, acacia_ui_paint::ClipId, acacia_ui_paint::UiDrawList,
    acacia_ui_paint::UiOverlayDrawList, acacia_ui_paint::UiScreenCameraDrawList, acacia_ui_paint::UiWorldSpaceDrawList,
};

use {acacia_ui_style::MediaEnvironment, acacia_ui_style::TextAlign};

use acacia_ui_text::{FontSystem, GlyphAtlas};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use acacia_ui_mount::systems::style::resolve_styles_for_canvas;
