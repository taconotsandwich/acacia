//! The systems tests that reach paint and not input: they run
//! `ui_paint_system` or a paint helper.

use acacia_app::{SortLayer, SortOrder};

use super::build_nine_slice;
use super::geometry::line_text_offset_x;
use crate::test_support::*;
use crate::*;
use acacia_ui_mount::systems::*;
use acacia_ui_mount::test_support::systems::*;

mod box_surfaces_tests;
mod grid_placement;
mod stacking_tests;

mod canvas_mount;
mod colors;
pub(crate) mod draw_list;
mod inline_generated;
mod inline_spans;
pub(crate) mod retained_collections;
mod settled_frame;
pub(crate) mod vector_image;
pub(crate) mod vector_path;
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
include!("overflow.rs");
include!("clip_tree.rs");
include!("clip_path.rs");
include!("popups.rs");
include!("visual_order.rs");
include!("inline_layout.rs");
include!("text_scale.rs");
include!("text_atlas_growth.rs");
mod text_atlas_clear;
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
include!("tables.rs");

use acacia_core::Entity;
use acacia_ecs::World;

use acacia_ui_mount::UIWorldViews;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode};

use acacia_ui_mount::canvas_state::UIFontAssets;

use acacia_ui_mount::mounted::UIDocumentStore;

use acacia_loader::AssetServer;

use acacia_ui_layout::DirtyFlags;

use {
    acacia_ui_paint::BatchKind, acacia_ui_paint::ClipId, acacia_ui_paint::UIDrawList,
    acacia_ui_paint::UIOverlayDrawList, acacia_ui_paint::UIScreenCameraDrawList, acacia_ui_paint::UIWorldSpaceDrawList,
};

use {acacia_text::TextAlign, acacia_ui_style::MediaEnvironment};

use acacia_text::{FontSystem, GlyphAtlas};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use acacia_ui_mount::systems::style::resolve_styles_for_canvas;
