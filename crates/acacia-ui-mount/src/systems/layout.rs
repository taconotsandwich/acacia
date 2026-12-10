use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiEventId, UiEventPhase};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_text::FontSystem;

use crate::action_events::{UiActionSink, UiActionSource};
use crate::containers;
use crate::mounted::{MountedDom, MountedUiInstance, UiDocumentStore};

use super::style::{UiMediaPreferences, media_for_canvas};
use super::{mark_canvas_layout_dirty, ui_frame_context};

mod collections;
pub mod geometry;
pub(crate) mod replaced;
mod text;
pub(in crate::systems) use text::{font_style, line_overflow, resolve_text_indent, resolve_underline_offset};
use text::{measure_text_node, reshape_control_display_text, reshape_generated_content, reshape_text_at_final_widths};
pub use text::{text_direction, text_measure_key, width_bucket};
mod static_tables;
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
        .get_resource::<UiMediaPreferences>()
        .map_or_else(UiMediaPreferences::default, |preferences| *preferences);

    // Text leaves shape themselves during layout via taffy's measure hook, so
    // the layout system borrows the FontSystem. It may be absent (e.g. before
    // the text subsystem is installed), in the case the measure closure
    // falls back to a font-less placeholder size.
    let (host, mut motion_batches) = super::style::begin_motion_batches(world, preferences);
    {
        let frame_context = ui_frame_context(world);
        let resources = world.resources();
        let asset_server = resources.borrow::<acacia_loader::AssetServer>();
        let image_metrics = resources.borrow::<acacia_ui_paint::UiImageMetrics>();
        let element_images = resources.borrow::<crate::element_image::UiElementImages>();
        let render_targets = resources.borrow::<acacia_gpu::RenderTextureRegistry>();
        let textures = resources.borrow::<acacia_gpu::Tex2DRegistry>();
        let mut font_system = resources.borrow_mut::<FontSystem>();
        let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
        let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UiActionSink::new);
        let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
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
            // it out again until a pass changes no answer.
            let media = media_for_canvas(state, &frame_context, preferences);
            let mut history = Vec::new();
            loop {
                super::inline_layout::prepare_inline_layout_styles(state, font_system.as_deref_mut(), canvas_w);
                visual_order::refresh_visual_order(state);
                collections::prepare(state);
                compute_canvas_layout(state, font_system.as_deref_mut(), canvas_w, canvas_h);
                if let Some(font_system) = font_system.as_deref_mut() {
                    let max_passes = state.inline_layout.contexts.len() + 1;
                    for _ in 0..max_passes {
                        let changed = super::inline_layout::format_inline_layout(state, font_system, canvas_w);
                        if !changed {
                            break;
                        }
                        compute_canvas_layout(state, Some(font_system), canvas_w, canvas_h);
                    }
                }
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
                if !containers::settle_with_motion(state, media, &mut history, batch.as_deref_mut()) {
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

            tables::sync_wrappers(state);
            geometry::settle(state);
            // When the font system was unavailable, text leaves only got a
            // fallback size and controls derived no display shape at all. Keep
            // those nodes LAYOUT_DIRTY so layout + measure rerun once the font
            // resource arrives; everything else clears.
            let font_missing = font_system.is_none();
            for i in 0..state.node_count() {
                let keep_dirty = font_missing
                    && (state.text_at(i as u32).is_some()
                        || crate::systems::controls::control_display_text(state, i as u32).is_some());
                let node = &mut state.nodes[i];
                if node.dirty.intersects(DirtyFlags::LAYOUT_DIRTY) && !keep_dirty {
                    node.dirty.remove(DirtyFlags::LAYOUT_DIRTY);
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
fn publish_layout_end(state: &MountedUiInstance, mut stream: Option<&mut UiActionSink<'_>>, canvas: Entity) {
    if stream.is_none() {
        return;
    }
    let bit = UiEventId::Layout.bit();
    for (node, authored) in state.dom.nodes.iter().enumerate() {
        if authored.on_events & bit == 0 {
            continue;
        }
        super::push_ui_event(
            stream.as_deref_mut(),
            canvas,
            UiActionSource::addressed(state, node as u32),
            state.target_window,
            UiEventId::Layout.at(UiEventPhase::End),
            UiActionModifiers::EMPTY,
            UiActionPayloadData::None,
        );
    }
}

fn compute_canvas_layout(
    state: &mut MountedUiInstance,
    mut font_system: Option<&mut FontSystem>,
    canvas_w: f32,
    canvas_h: f32,
) {
    super::scroll::invalidate_extents(state);
    let MountedUiInstance {
        dom,
        nodes,
        layout_tree,
        measure_cache,
        visual_order,
        generated,
        parts,
        popups,
        text_fields,
        ..
    } = state;
    let view = MountedDom {
        dom,
        nodes: &nodes[..],
        visual_order,
        popups,
        text_fields,
        parts,
    };
    layout_tree.compute_with_measure(canvas_w, canvas_h, |known, available, id, ctx, _style| {
        measure_text_node(
            view,
            generated,
            measure_cache,
            font_system.as_deref_mut(),
            known,
            available,
            id,
            ctx,
        )
    });
}

pub(super) fn layout_size_changed(last: Option<[f32; 2]>, width: f32, height: f32) -> bool {
    match last {
        Some([last_width, last_height]) => {
            (last_width - width).abs() > f32::EPSILON || (last_height - height).abs() > f32::EPSILON
        }
        None => true,
    }
}
