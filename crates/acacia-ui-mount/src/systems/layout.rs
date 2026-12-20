use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIActionModifiers, UIActionPayloadData, UIEventId, UIEventPhase};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_text::FontSystem;

use crate::action_events::UIActionSink;
use crate::containers;
use crate::mounted::{MountedUIInstance, UIDocumentStore};

use super::style::{UIMediaPreferences, media_for_canvas};
use super::{mark_canvas_layout_dirty, ui_frame_context};

mod anchors;
mod collections;
pub mod geometry;
pub(crate) mod replaced;
mod text;
pub(in crate::systems) use text::{
    font_style, line_overflow, measure_text_node, resolve_text_indent, resolve_underline_offset,
};
use text::{reshape_control_display_text, reshape_generated_content, reshape_text_at_final_widths};
pub use text::{text_direction, text_measure_key, width_bucket};
pub(crate) mod anonymous_tables;
mod table_boxes;
pub(in crate::systems) use table_boxes::{order_table_layers, repaint_collapsed_cells};
mod tables;
mod viewport;
mod visual_order;

pub use viewport::{
    authoring_screen_camera_target, canvas_layout_size, canvas_screen_rect, canvas_window_placement,
    screen_camera_viewport_for_state, screen_camera_viewports_into, window_keyboard_insets_into,
    window_logical_sizes_into, window_physical_size_scales_into, window_safe_areas_into, window_scale_factors_into,
};
pub(crate) use viewport::{canvas_size, window_color_schemes_into};
// The layout size is what this crate asks for; the viewport the canvas sits in
// is a step on the way to it, and only the tests read that step, or the screen
// rectangle one is drawn at, on its own.
#[cfg(test)]
pub use viewport::{canvas_viewport_size, screen_space_rect};

// ---------------------------------------------------------------------------
// Layout: run Taffy at the current viewport size
// ---------------------------------------------------------------------------

pub fn ui_layout_system(world: &mut World) {
    let preferences = world
        .get_resource::<UIMediaPreferences>()
        .map_or_else(UIMediaPreferences::default, |preferences| *preferences);

    // Text leaves shape themselves during layout via taffy's measure hook, so
    // the layout system borrows the FontSystem. It may be absent (e.g. before
    // the text subsystem is installed), in the case the measure closure
    // falls back to a font-less placeholder size.
    let (host, mut motion_batches) = super::style::begin_motion_batches(world, preferences);
    {
        let frame_context = ui_frame_context(world);
        let resources = world.resources();
        let asset_server = resources.borrow::<acacia_loader::AssetServer>();
        let image_metrics = resources.borrow::<acacia_ui_paint::UIImageMetrics>();
        let element_images = resources.borrow::<crate::element_image::UIElementImages>();
        let render_targets = resources.borrow::<acacia_gpu::RenderTextureRegistry>();
        let textures = resources.borrow::<acacia_gpu::RuntimeTextureRegistry>();
        let mut font_system = resources.borrow_mut::<FontSystem>();
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UIActionSink::new);
        let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
            return;
        };
        // A mounted canvas is laid out in a box its host lays out, so hosts go
        // first and each mounted canvas is placed just before it is laid out.
        for entity in super::mount::layout_order(&store) {
            let mut batch = motion_batches.iter_mut().find(|b| b.canvas == entity);
            super::mount::place_with_motion(&mut store, entity, &frame_context, preferences, batch.as_deref_mut());
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            replaced::sync_replaced_intrinsic_sizes(
                state,
                entity,
                asset_server.as_deref(),
                image_metrics.as_deref(),
                element_images.as_deref(),
                render_targets.as_deref(),
                textures.as_deref(),
            );
            let Some((canvas_w, canvas_h)) = canvas_size(state, &frame_context) else {
                continue;
            };
            if layout_size_changed(state.last_layout_size, canvas_w, canvas_h) {
                mark_canvas_layout_dirty(state);
                state.last_layout_size = Some([canvas_w, canvas_h]);
            }
            sync_device_ratio(state, frame_context.window_scale(state.target_window));
            if !state.any_dirty(DirtyFlags::LAYOUT_DIRTY) {
                geometry::settle(state);
                continue;
            }
            geometry::begin(state);
            super::scroll::invalidate_extents(state);

            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record_layout(state);

            // What each box that has scrolled is showing, measured against the
            // layout about to be replaced. Taken before the passes below move
            // anything, put back once they have stopped moving it.
            let anchors = state
                .pending_scroll_anchors
                .take()
                .unwrap_or_else(|| super::scroll::anchor::capture(state));

            // A `@container` rule reads a box this layout produces, so the two
            // settle against each other: lay the document out, let the boxes that
            // came out say which rules flipped, restyle what they reach, and lay
            // it out again until a pass changes no answer. An `anchor()` inset
            // reads a box the same way, once the rules have settled.
            let media = media_for_canvas(state, &frame_context, preferences);
            let mut history = Vec::new();
            let mut anchor_history = Vec::new();
            loop {
                super::inline_layout::prepare_inline_layout(state);
                visual_order::refresh_visual_order(state);
                collections::prepare(state);
                compute_canvas_layout(state, font_system.as_deref_mut(), canvas_w, canvas_h);
                super::inline_layout::install_inline_layout(state);
                anonymous_tables::place(state);
                if let Some(b) = batch.as_deref_mut() {
                    b.clock = state.clock;
                    b.reduced_motion = media.reduced_motion;
                }
                let split_changed = super::controls::split::settle(state);
                let collection_changed = collections::settle(state);
                if split_changed || collection_changed {
                    super::style::resolve_styles_with_motion(state, media, batch.as_deref_mut());
                    continue;
                }
                if containers::settle_with_motion(state, media, &mut history, batch.as_deref_mut()) {
                    continue;
                }
                if !anchors::settle(state, &mut anchor_history) {
                    break;
                }
            }

            // Once the document has stopped moving, every text node gets a shaped
            // result at its FINAL layout width (taffy may have probed a different
            // candidate width than the width the node ended up with).
            if let Some(font_system) = font_system.as_deref_mut() {
                reshape_text_at_final_widths(state, font_system);
                reshape_control_display_text(state, font_system);
                reshape_generated_content(state, font_system);
            }

            super::scroll::sync_root_viewport_overflow(state, canvas_w, canvas_h);

            // Every box that had scrolled now holds the offset that keeps what it
            // was showing where it was, which is a different number whenever the
            // content above it changed size.
            super::scroll::anchor::restore(state, stream.as_mut(), entity, &anchors);

            geometry::settle(state);
            // When the font system was unavailable, text leaves only got a
            // fallback size and controls derived no display shape at all. Keep
            // those nodes LAYOUT_DIRTY so layout + measure rerun once the font
            // resource arrives; everything else clears.
            let font_missing = font_system.is_none();
            let mut cursor = 0u32;
            while let Some(idx) = state.next_live_index(cursor) {
                cursor = idx + 1;
                let keep_dirty = font_missing
                    && (state.text_at(idx).is_some()
                        || crate::systems::controls::control_display_text(state, idx).is_some());
                if !keep_dirty
                    && let Some(mut live) = state.live_node_mut(idx)
                    && live.state().dirty.intersects(DirtyFlags::LAYOUT_DIRTY)
                {
                    live.clear_dirty(DirtyFlags::LAYOUT_DIRTY);
                }
            }
            publish_layout_end(state, stream.as_mut(), entity);
        }
    }
    super::style::flush_motion_batches(world, host, &motion_batches);
}

/// Tell every element that listens for layout that its canvas has been laid
/// out again.
///
/// The record is addressed to the listener alone: it reports that the
/// listener's own layout was resolved, so it neither bubbles nor reaches an
/// element that did not ask. A canvas no element listens on publishes nothing.
fn publish_layout_end(state: &MountedUIInstance, mut stream: Option<&mut UIActionSink<'_>>, canvas: Entity) {
    if stream.is_none() {
        return;
    }
    for live in state.live_nodes() {
        if !live.node().on_events.contains(UIEventId::Layout, UIEventPhase::End) {
            continue;
        }
        super::push_node_event(
            stream.as_deref_mut(),
            state,
            canvas,
            live.index(),
            state.target_window,
            UIEventId::Layout.at(UIEventPhase::End),
            UIActionModifiers::EMPTY,
            UIActionPayloadData::None,
        );
    }
}

/// Lay the canvas's boxes out in one pass, its text and the lines of its
/// inline formatting contexts with them.
///
/// The layout holds the box tree while the delegate holds the rest of the
/// canvas, so the tree is taken out of `state` for the pass and put back.
fn compute_canvas_layout(
    state: &mut MountedUIInstance,
    mut font_system: Option<&mut FontSystem>,
    canvas_w: f32,
    canvas_h: f32,
) {
    replaced::sync_control_intrinsic_sizes(state, font_system.as_deref_mut());
    super::scroll::invalidate_extents(state);
    let mut layout_tree = std::mem::take(&mut state.layout_tree);
    let mut delegate = super::inline_layout::CanvasInline {
        state: &mut *state,
        font_system,
    };
    layout_tree.compute_with_inline(canvas_w, canvas_h, &mut delegate);
    state.layout_tree = layout_tree;
}

/// Take `device_ratio`, the device pixels per layout pixel of the window
/// `state` is drawn on, and lay the canvas out again when it changed: its
/// lines are built from font metrics on whole device pixels, so every shape
/// and line placed at the old ratio is dropped.
fn sync_device_ratio(state: &mut MountedUIInstance, device_ratio: f32) {
    if state.device_ratio == device_ratio {
        return;
    }
    state.device_ratio = device_ratio;
    super::text::mark_text_dirty(state);
    mark_canvas_layout_dirty(state);
}

pub(super) fn layout_size_changed(last: Option<[f32; 2]>, width: f32, height: f32) -> bool {
    match last {
        Some([last_width, last_height]) => {
            (last_width - width).abs() > f32::EPSILON || (last_height - height).abs() > f32::EPSILON
        }
        None => true,
    }
}
