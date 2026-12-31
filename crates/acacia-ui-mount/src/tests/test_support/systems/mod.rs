//! The systems tests that need neither paint nor input: they mount, style,
//! lay out, animate and hit test documents.

use crate::action_events::UIActionQueueExt;

pub mod draw_list;
pub mod inert;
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
pub mod motion_events;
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
include!("generated_content.rs");
include!("presentation_geometry.rs");
include!("transforms.rs");
include!("transforms_3d.rs");

use crate::systems::*;

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode};

use acacia_ui_core::dom::DomTree;

use crate::mounted::UIDocumentStore;

use crate::css_loader::CascadingStyleSheets;

use acacia_loader::AssetServer;

use acacia_ui_layout::{DirtyFlags, computed_to_taffy};

use acacia_ui_paint::{UIDrawList, UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList};

use acacia_ui_style::{Display, MediaEnvironment, Viewport};

use acacia_text::{FontSystem, GlyphAtlas, ShapedText};

use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use crate::systems::style::resolve_styles_for_canvas;

use acacia_ecs::World;

use acacia_ui_api::{UIActionPayloadData, UIEventId, UIEventPhase};

use crate::mounted::MountedUIInstance;

/// Write the computed style of `node` in place, the way no pass does: a test
/// pins a value there to see whether a pass resolved the style again.
pub fn pin_computed(
    world: &mut World,
    node: acacia_core::Entity,
    write: impl FnOnce(&mut acacia_ui_style::ComputedStyle),
) {
    let mut entry = world
        .get_component_mut::<crate::components::UIComputedStyle>(node)
        .expect("a styled node");
    let mut style = entry.computed().clone();
    write(&mut style);
    entry.set_computed(style);
}

pub fn with_canvas_mut<R>(
    world: &mut World,
    entity: acacia_core::Entity,
    f: impl FnOnce(&mut World, &mut MountedUIInstance) -> R,
) -> R {
    world
        .resource_scope::<UIDocumentStore, _>(|world, mut store| {
            let state = store.get_mut(entity).expect("canvas must be mounted");
            f(world, state)
        })
        .expect("UIDocumentStore resource must be installed")
}

#[cfg(test)]
pub(crate) mod controls;
