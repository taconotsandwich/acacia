//! The systems tests that need neither paint nor input: they mount, style,
//! lay out, animate and hit test documents.

use crate::systems::hit_test::canvas_pointer_position;

pub(super) mod draw_list;
mod inline_spans;
pub(super) mod keyed;
pub(super) mod table;
mod work_counters;
include!("layout_and_cache.rs");
include!("frame_scope_and_scratch.rs");
include!("pointer.rs");
include!("style.rs");
include!("gestures.rs");
include!("interaction_policy.rs");
include!("window_partition.rs");
include!("window_views.rs");
include!("window_routing.rs");
mod layout_events;
mod motion_events;
pub(super) mod scroll_rest;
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
include!("inline_layout.rs");
include!("inline_intrinsic.rs");
include!("text_scale.rs");
include!("white_space.rs");
include!("letter_spacing.rs");
include!("word_spacing.rs");
include!("text_overflow.rs");
mod font_size_fit;
include!("outline.rs");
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
include!("immediate_styles.rs");

use crate::test_support::systems::{
    ANCHOR_DOC, CANVAS_DOC, DERIVED_DOC, FADE, GEOMETRY_DOC, INTO_VIEW_CONTENT, MODAL_TABS,
    NESTED_SCROLL_DOC, ORDERED_ROW, PLATFORM_DOC, ROLE_DOC, SCALED_TEXT_DOC, SECOND_WINDOW,
    TAB_PAGE, TOGGLE_DOC, TWO_CONTEXTS, accessible_canvas, asks_for_another_frame, assert_close,
    assert_rect, atlas_region, box_doc, build_test_state, canvas, canvas_on_window, canvas_rect,
    clip_doc, conditional_document, covered_surface, custom_property_css, declaring,
    derived_content, element, element_rect, ellipsis_id, empty_doc, fading_canvas, fading_document,
    finished_fade, focus_kinds, focused, font_size_css, font_size_document, hits_at, holds,
    input_canvas, input_canvas_scaled, inset_document, keys_under, laid_out_width, line_width,
    mount_at, mount_text_canvas, mounted_longhand, move_focus, named, navigation_world, node_index,
    node_layout, notched_window, offset_of, on_demand_canvas, opacity_at, overlay_document,
    platform_id, poison, publish, raster_keys, reached, resolved, restyle, root_font_size_css,
    root_font_size_document, running, same_glyphs_apart, scaled_overlay_state, scaled_text_node,
    scroll_canvas, semantics, set_inline_style_property, settled_canvas, shape_overflowing,
    shape_tracked, shape_under, shape_worded, shaped_case, shaped_direction, shaped_glyphs,
    shaped_line_heights, show_element, stage_doc, stated, stated_root_size, surface,
    text_child_idx, two_display_world, viewport_document, viewport_scroll_area, walk_by_name,
    width_of, world_with_text_in_container,
};
