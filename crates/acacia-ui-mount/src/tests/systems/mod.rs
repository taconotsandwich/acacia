//! The systems tests that need neither paint nor input: they mount, style,
//! lay out, animate and hit test documents.

use acacia_app::{SortLayer, SortOrder};

use crate::systems::hit_test::canvas_pointer_position;

mod accessibility_rest;
mod anchor_insets;
mod atlas_clear;
mod bind_style;
mod bindings_ecs;
mod document_change;
pub(super) mod draw_list;
mod engine_elements;
mod fractional_layout;
mod inert;
mod inline_bidi;
mod inline_generated;
mod inline_shaping;
mod inline_spans;
pub(super) mod keyed;
mod landing;
mod layout_check;
mod mark_counts;
mod media_preferences;
mod modal_cover;
mod plan_kept;
mod pooled_copies;
mod selector_direction;
mod semantics_labels;
pub(super) mod table;
mod work_counters;
mod zero_line_height;
include!("layout_and_cache.rs");
include!("frame_scope_and_scratch.rs");
include!("pointer.rs");
include!("style.rs");
include!("gestures.rs");
include!("interaction_policy.rs");
include!("window_partition.rs");
include!("window_views.rs");
include!("window_routing.rs");
mod motion_events;
pub(super) mod scroll_rest;
mod scrollbars;
mod view_builds;
mod wheel;
mod window_hit;
include!("focus_scopes.rs");
include!("focus_navigation.rs");
include!("presentation_focus_moves.rs");
include!("paint_and_css.rs");
include!("mounted_style.rs");
include!("presentation_states.rs");
include!("native_controls.rs");
include!("semantics.rs");
include!("controls_and_nine_slice.rs");
include!("scrolling.rs");
include!("scroll_anchoring.rs");
mod snapshot;
pub(super) mod tree;
pub(super) mod virtual_list;
include!("scroll_into_view.rs");
include!("overflow.rs");
include!("popups.rs");
include!("visual_order.rs");
include!("display_modes.rs");
include!("block_flow.rs");
include!("inline_flow.rs");
include!("inline_layout.rs");
include!("inline_intrinsic.rs");
include!("text_scale.rs");
include!("white_space.rs");
include!("letter_spacing.rs");
include!("word_spacing.rs");
include!("text_overflow.rs");
include!("outline.rs");
include!("text_direction.rs");
include!("text_transform.rs");
include!("font_style.rs");
include!("text_css.rs");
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
include!("position_and_replaced.rs");

use crate::test_support::systems::{
    ANCHOR_DOC, CANVAS_DOC, DERIVED_DOC, GEOMETRY_DOC, INTO_VIEW_CONTENT, MODAL_TABS, NESTED_SCROLL_DOC, ORDERED_ROW,
    PLATFORM_DOC, ROLE_DOC, SCALED_TEXT_DOC, SECOND_WINDOW, TAB_PAGE, TOGGLE_DOC, TWO_CONTEXTS, accessible_canvas,
    assert_close, assert_rect, atlas_region, box_doc, build_test_state, canvas, canvas_on_window, canvas_rect,
    clip_doc, conditional_document, covered_surface, custom_property_css, derived_content, element, element_rect,
    ellipsis_id, empty_doc, focus_kinds, focused, font_size_css, font_size_document, hits_at, holds, input_canvas,
    input_canvas_scaled, inset_document, keys_under, laid_out_width, line_width, mount_text_canvas, move_focus, named,
    navigation_world, node_index, node_layout, notched_window, offset_of, overlay_document, platform_id,
    platform_id_for, poison, publish, raster_keys, reached, resolved, restyle_class, root_font_size_css,
    root_font_size_document, same_glyphs_apart, scaled_overlay_state, scaled_text_node, scroll_canvas, semantics,
    shape_overflowing, shape_tracked, shape_under, shape_worded, shaped_case, shaped_direction, shaped_glyphs,
    shaped_line_heights, show_element, stage_doc, stated, stated_root_size, surface, text_child_idx, two_display_world,
    viewport_document, viewport_scroll_area, walk_by_name, width_of, world_with_text_in_container,
};
