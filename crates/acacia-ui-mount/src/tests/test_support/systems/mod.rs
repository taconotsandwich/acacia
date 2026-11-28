//! The systems tests that need neither paint nor input: they mount, style,
//! lay out, animate and hit test documents.

pub mod draw_list;
pub mod keyed;
pub mod table;
#[cfg(test)]
pub(crate) mod work_counters;
include!("layout_and_cache.rs");
include!("style.rs");
include!("gestures.rs");
include!("interaction_policy.rs");
include!("window_partition.rs");
include!("window_views.rs");
include!("window_routing.rs");
#[cfg(test)]
pub(crate) mod layout_events;
#[cfg(test)]
pub(crate) mod motion_events;
pub mod scroll_rest;
include!("focus_scopes.rs");
include!("focus_navigation.rs");
include!("presentation_focus_moves.rs");
include!("paint_and_css.rs");
include!("mounted_style.rs");
include!("presentation_states.rs");
include!("native_controls.rs");
include!("semantics.rs");
include!("scrolling.rs");
include!("scroll_anchoring.rs");
#[cfg(test)]
pub(crate) mod snapshot;
pub mod tree;
pub mod virtual_list;
include!("scroll_into_view.rs");
include!("popups.rs");
include!("visual_order.rs");
include!("inline_layout.rs");
include!("text_scale.rs");
include!("white_space.rs");
include!("letter_spacing.rs");
include!("word_spacing.rs");
include!("text_overflow.rs");
#[cfg(test)]
pub(crate) mod font_size_fit;
include!("text_direction.rs");
include!("text_transform.rs");
include!("font_style.rs");
include!("custom_properties.rs");
include!("font_relative_units.rs");
include!("viewport_units.rs");
include!("accessibility.rs");
include!("media_queries.rs");
include!("container_queries.rs");
include!("safe_area.rs");
include!("interpolation.rs");
include!("generated_content.rs");
include!("animation.rs");
include!("presentation_geometry.rs");
include!("transforms.rs");
include!("transforms_3d.rs");

use crate::systems::*;

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};

use crate::dom::DomTree;

use crate::mounted::UiDocumentStore;

use crate::{css_loader::CascadingStyleSheets, transition};

use acacia_loader::AssetServer;

use acacia_ui_layout::{DirtyFlags, computed_to_taffy};

use acacia_ui_paint::{
    UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList, UiWorldSpaceDrawList,
};

use acacia_ui_style::{Display, MediaEnvironment, Viewport};

use acacia_ui_text::{FontSystem, GlyphAtlas, ShapedText};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use crate::systems::animation::{mount_for_node, tick_animations_for_canvas};

use crate::systems::style::resolve_styles_for_canvas;

use acacia_ecs::World;

use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase};

use crate::action_stream::UiActionStream;

use crate::mounted::MountedUiInstance;

#[cfg(test)]
pub(crate) mod controls;
