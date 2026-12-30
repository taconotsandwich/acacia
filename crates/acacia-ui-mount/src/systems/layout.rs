use acacia_ecs::{Resource, World};
use acacia_text::FontSystem;
use acacia_ui_layout::DirtyFlags;

use crate::containers;
use crate::ecs_dom::{UIWorldViews, collect_pre_order};
use crate::media_preferences::UIMediaPreferences;
use crate::mounted::{MountedUIInstance, UIDocumentStore};

use super::style::media_for_canvas;
use super::{mark_canvas_layout_dirty, ui_frame_context};

mod anchors;
mod collections;
pub mod geometry;
pub(crate) mod replaced;
mod text;
pub(in crate::systems) use text::{
    font_style, line_overflow, measure_text_node, resolve_text_indent, resolve_underline_offset,
};
use text::{
    reshape_control_display_text, reshape_generated_content, reshape_text_at_final_widths, sweep_measure_cache,
};
pub use text::{text_direction, text_measure_key, width_bucket};
pub(crate) mod anonymous_tables;
mod table_boxes;
pub(in crate::systems) use table_boxes::{collapsed_cells_to_repaint, order_table_layers};
mod tables;
mod viewport;
mod visual_order;

pub use viewport::{
    authoring_screen_camera_target, canvas_layout_size, canvas_screen_rect, canvas_window_placement,
    screen_camera_viewport_for_state, screen_camera_viewports_into, window_keyboard_insets_into,
    window_logical_sizes_into, window_physical_size_scales_into, window_safe_areas_into, window_scale_factors_into,
};
pub(crate) use viewport::{
    canvas_size, canvas_target_pixel_scale, canvas_uses_camera_viewport, resolved_window_canvas_rect,
    window_color_schemes_into,
};
#[cfg(test)]
pub use viewport::{canvas_viewport_size, screen_space_rect};

pub(crate) fn with_optional_resource<R: Resource, T>(
    world: &mut World,
    f: impl FnOnce(&mut World, Option<acacia_ecs::MutRef<'_, R>>) -> T,
) -> T {
    if world.resources().contains::<R>() {
        world
            .resource_scope::<R, _>(|world, res| f(world, Some(res)))
            .expect("resource presence checked before resource_scope")
    } else {
        f(world, None)
    }
}

pub fn ui_layout_system(world: &mut World) {
    let preferences = world
        .get_resource::<UIMediaPreferences>()
        .map_or_else(UIMediaPreferences::default, |preferences| *preferences);
    let (host, mut motion_batches) = super::style::begin_motion_batches(world, preferences);
    let frame_context = ui_frame_context(world).clone();
    let canvases = world
        .get_resource::<UIDocumentStore>()
        .map(|store| super::mount::layout_order(&store))
        .unwrap_or_default();

    for entity in canvases {
        let mut batch = motion_batches.iter_mut().find(|b| b.canvas == entity);
        super::mount::place_with_motion(world, entity, &frame_context, preferences, batch.as_deref_mut());
        UIDocumentStore::with_instance_mut(world, entity, |world, state| {
            replaced::sync_replaced_intrinsic_sizes(world, state, entity);
            state.target_pixel_scale = canvas_target_pixel_scale(state, &frame_context);
            let Some((canvas_w, canvas_h)) = canvas_size(state, &frame_context) else {
                return;
            };
            if layout_size_changed(state.last_layout_size, canvas_w, canvas_h) {
                mark_canvas_layout_dirty(world, state);
                state.last_layout_size = Some([canvas_w, canvas_h]);
            }
            sync_device_ratio(world, state, frame_context.window_scale(state.target_window));
            if !state.any_dirty(world, DirtyFlags::LAYOUT_DIRTY) {
                geometry::settle(world, state);
                return;
            }
            geometry::begin(world, state);
            super::scroll::invalidate_extents(world, state);

            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record_layout(world, state);

            let anchors = state
                .pending_scroll_anchors
                .take()
                .unwrap_or_else(|| super::scroll::anchor::capture(world, state));

            let media = media_for_canvas(state, &frame_context, preferences);
            let font_missing = with_optional_resource::<FontSystem, _>(world, |world, mut font_system| {
                let mut history = Vec::new();
                let mut anchor_history = Vec::new();
                loop {
                    super::inline_layout::prepare_inline_layout(world, state);
                    visual_order::refresh_visual_order(world, state);
                    collections::prepare(world, state);
                    compute_canvas_layout(world, state, font_system.as_deref_mut(), canvas_w, canvas_h);
                    super::inline_layout::install_inline_layout(world, state);
                    anonymous_tables::place(state);
                    if let Some(b) = batch.as_deref_mut() {
                        b.clock = state.clock;
                        b.reduced_motion = media.reduced_motion;
                    }
                    let split_changed = super::controls::split::settle(world, state);
                    let collection_changed = collections::settle(world, state);
                    if collection_changed {
                        if let Some(sync) = world.get_resource::<crate::mounted::UIPromptSync>().map(|sync| sync.0) {
                            sync(world, state);
                        }
                        super::style::resolve_styles_with_motion(world, state, media, batch.as_deref_mut(), true);
                        replaced::sync_replaced_intrinsic_sizes(world, state, entity);
                        continue;
                    }
                    if split_changed {
                        super::style::resolve_styles_with_motion(world, state, media, batch.as_deref_mut(), false);
                        continue;
                    }
                    if containers::settle_with_motion(world, state, media, &mut history, batch.as_deref_mut()) {
                        continue;
                    }
                    if !anchors::settle(world, state, &mut anchor_history) {
                        break;
                    }
                }

                if let Some(mut font_system) = font_system {
                    reshape_text_at_final_widths(world, state, &mut font_system);
                    reshape_control_display_text(world, state, &mut font_system);
                    reshape_generated_content(world, state, &mut font_system);
                    sweep_measure_cache(state);
                    false
                } else {
                    true
                }
            });

            super::scroll::sync_root_viewport_overflow(world, state, canvas_w, canvas_h);

            with_optional_resource::<acacia_events::EngineEventQueue, _>(world, |world, mut queue| {
                let mut stream = queue.as_deref_mut().map(crate::action_events::UIActionSink::new);
                super::scroll::anchor::restore(world, state, stream.as_mut(), entity, &anchors);
            });

            geometry::settle(world, state);
            let nodes = collect_pre_order(world, state.root());
            let clear_list: Vec<_> = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                nodes
                    .into_iter()
                    .filter(|&idx| {
                        let keep_dirty = font_missing
                            && (view.text(idx).is_some()
                                || crate::systems::controls::control_display_text(view, idx).is_some());
                        !keep_dirty && view.dirty(idx).intersects(DirtyFlags::LAYOUT_DIRTY)
                    })
                    .collect()
            };
            for idx in clear_list {
                state.clear_dirty(world, idx, DirtyFlags::LAYOUT_DIRTY);
            }
        });
    }

    super::style::flush_motion_batches(world, host, &motion_batches);
}

fn compute_canvas_layout(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut font_system: Option<&mut FontSystem>,
    canvas_w: f32,
    canvas_h: f32,
) {
    replaced::sync_control_intrinsic_sizes(world, state, font_system.as_deref_mut());
    super::scroll::invalidate_extents(world, state);
    let mut layout_tree = std::mem::take(&mut state.layout_tree);
    let mut delegate = super::inline_layout::CanvasInline {
        views: UIWorldViews::new(world),
        state: &mut *state,
        font_system,
    };
    layout_tree.compute_with_inline(canvas_w, canvas_h, &mut delegate);
    drop(delegate);
    state.layout_tree = layout_tree;
}

fn sync_device_ratio(world: &mut World, state: &mut MountedUIInstance, device_ratio: f32) {
    if state.device_ratio == device_ratio {
        return;
    }
    state.device_ratio = device_ratio;
    super::text::mark_text_dirty(world, state);
    mark_canvas_layout_dirty(world, state);
}

pub(super) fn layout_size_changed(last: Option<[f32; 2]>, width: f32, height: f32) -> bool {
    match last {
        Some([last_width, last_height]) => {
            (last_width - width).abs() > f32::EPSILON || (last_height - height).abs() > f32::EPSILON
        }
        None => true,
    }
}
