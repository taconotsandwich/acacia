use super::*;

// ---------------------------------------------------------------------------
// Paint: depth-first traversal with borders and overflow clipping
// ---------------------------------------------------------------------------

pub fn ui_paint_system(world: &mut World) {
    // Editor-only selection highlight. Read (and copy out) before any mutable
    // world borrow below; absent for shipped games, so this is a no-op for them.
    let selection_highlight = world
        .get_resource::<UiDebugHighlight>()
        .and_then(|highlight| {
            highlight
                .rect
                .map(|rect| (rect, highlight.color, highlight.thickness))
        });
    let mut fallback_context = None;
    let frame_context_ptr = ui_frame_context_ptr(world, &mut fallback_context);
    let mut overlay_list = world.remove_resource::<UiOverlayDrawList>();
    let mut camera_list = world.remove_resource::<UiScreenCameraDrawList>();
    let mut world_list = world.remove_resource::<UiWorldSpaceDrawList>();
    if let Some(list) = overlay_list.as_mut() {
        list.entries.clear();
    }
    if let Some(list) = camera_list.as_mut() {
        list.entries.clear();
    }
    if let Some(list) = world_list.as_mut() {
        list.entries.clear();
    }
    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        if let Some(list) = overlay_list {
            world.insert_resource(list);
        }
        if let Some(list) = camera_list {
            world.insert_resource(list);
        }
        if let Some(list) = world_list {
            world.insert_resource(list);
        }
        return;
    };
    let frame_context = unsafe { &*frame_context_ptr };

    let mut overlay_builder = DrawListBuilder::new();
    let mut next_view_index = 1u32;

    for (entity, state) in store.iter_mut() {
        overlay_builder.flush();
        let batch_start = overlay_builder.batch_len();

        let mut painter = UiPainter::new();
        let root = state.dom.root;
        let focused_node = state.focused_node;
        let caret = state.caret;
        paint_node_cached(
            &state.dom,
            &state.layout_tree,
            &state.shaped_text,
            &mut state.geometry_cache,
            &state.compositor_opacity,
            focused_node,
            caret,
            root,
            0.0,
            0.0,
            &mut painter,
            &mut overlay_builder,
        );
        overlay_builder.flush();
        // Editor-only: append the selection outline into this canvas's batch
        // range so the GPU renderer replays it under the same per-mode transform
        // as the canvas content. A preview world mounts exactly one canvas, and
        // shipped games never carry the resource, so this stays a no-op for them.
        if let Some((rect, color, thickness)) = selection_highlight {
            overlay_builder.set_scissor(None);
            push_selection_highlight(&mut overlay_builder, rect, color, thickness);
            overlay_builder.flush();
        }
        let batch_count = overlay_builder.batch_len() - batch_start;
        let layout_size = state
            .last_layout_size
            .unwrap_or_else(|| match state.render_mode {
                crate::canvas::RenderMode::WorldSpace => [
                    (state.world_size[0] * state.pixels_per_unit).max(1.0),
                    (state.world_size[1] * state.pixels_per_unit).max(1.0),
                ],
                crate::canvas::RenderMode::ScreenSpaceOverlay
                | crate::canvas::RenderMode::ScreenSpaceCamera => state.reference_resolution,
            });
        let needs_dedicated_view = state.render_mode == crate::canvas::RenderMode::WorldSpace
            || state.scale_mode == CanvasScaleMode::ScaleWithScreenSize;
        let view_index = if needs_dedicated_view {
            let index = next_view_index;
            next_view_index = next_view_index.saturating_add(1);
            index
        } else {
            0
        };

        let entry = UiCanvasDrawEntry {
            entity: *entity,
            target_window: state.target_window,
            sort_order: state.sort_order,
            target_camera: state.target_camera,
            world_placement: state.world_placement,
            view_index,
            layout_size,
            screen_rect: frame_context
                .window_sizes
                .get(&state.target_window)
                .copied()
                .and_then(|(vp_w, vp_h)| {
                    let scale_factor = frame_context
                        .window_scales
                        .get(&state.target_window)
                        .copied()
                        .unwrap_or(1.0);
                    let authoring_rect = authoring_screen_camera_target(
                        state,
                        frame_context.authoring_preview.as_ref(),
                    )
                    .map(|target| target.rect);
                    let runtime_viewport =
                        screen_camera_viewport_for_state(state, &frame_context.camera_viewports);
                    screen_space_rect(
                        state,
                        vp_w,
                        vp_h,
                        scale_factor,
                        authoring_rect,
                        runtime_viewport,
                    )
                }),
            pixels_per_unit: state.pixels_per_unit,
            world_size: state.world_size,
            depth_test: state.depth_test,
            face_camera: state.face_camera,
            batch_start,
            batch_count,
        };
        match state.render_mode {
            crate::canvas::RenderMode::ScreenSpaceOverlay => {
                if let Some(list) = overlay_list.as_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::ScreenSpaceCamera => {
                if let Some(list) = camera_list.as_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::WorldSpace => {
                if let Some(list) = world_list.as_mut() {
                    list.entries.push(UiCanvasDrawEntry {
                        target_camera: None,
                        ..entry
                    });
                }
            }
        }

        for node in &mut state.dom.nodes {
            node.dirty.remove(DirtyFlags::PAINT_DIRTY);
        }
    }

    let draw_list = overlay_builder.finish();

    if let Some(existing) = world.get_resource_mut::<UiDrawList>() {
        *existing = draw_list;
    }

    if let Some(mut list) = overlay_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
    if let Some(mut list) = camera_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
    if let Some(mut list) = world_list {
        list.entries.sort_by_key(|entry| entry.sort_order);
        world.insert_resource(list);
    }
}
