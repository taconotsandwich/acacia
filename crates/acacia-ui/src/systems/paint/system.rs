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
    let frame_context = ui_frame_context(world);
    let resources = world.resources();
    let mut overlay_list = resources.borrow_mut::<UiOverlayDrawList>();
    let mut camera_list = resources.borrow_mut::<UiScreenCameraDrawList>();
    let mut world_list = resources.borrow_mut::<UiWorldSpaceDrawList>();
    if let Some(list) = overlay_list.as_deref_mut() {
        list.entries.clear();
    }
    if let Some(list) = camera_list.as_deref_mut() {
        list.entries.clear();
    }
    if let Some(list) = world_list.as_deref_mut() {
        list.entries.clear();
    }
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };

    let mut overlay_builder = DrawListBuilder::new();
    let mut next_view_index = 1u32;

    for (entity, state) in store.iter_mut() {
        overlay_builder.flush();
        let batch_start = overlay_builder.batch_len();

        let mut painter = UiPainter::new();
        let root = state.root();
        let focused_node = state.focused_node;
        let selection = state.selection;
        paint_node_cached(
            MountedDom {
                dom: &state.document.dom,
                nodes: &state.nodes,
                visual_order: &state.visual_order,
                composition: state.text_composition.as_ref(),
            },
            &state.layout_tree,
            &state.inline_layout,
            &state.shaped_text,
            &state.shaped_text_keys,
            &mut state.geometry_cache,
            &state.compositor_opacity,
            state.text_composition.as_ref(),
            focused_node,
            selection,
            &state.generated,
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
                    let scale_factor = frame_context.window_scale(state.target_window);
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
                if let Some(list) = overlay_list.as_deref_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::ScreenSpaceCamera => {
                if let Some(list) = camera_list.as_deref_mut() {
                    list.entries.push(entry);
                }
            }
            crate::canvas::RenderMode::WorldSpace => {
                if let Some(list) = world_list.as_deref_mut() {
                    list.entries.push(UiCanvasDrawEntry {
                        target_camera: None,
                        ..entry
                    });
                }
            }
        }

        for node in &mut state.nodes {
            node.dirty.remove(DirtyFlags::PAINT_DIRTY);
        }
    }

    let mut draw_list = overlay_builder.finish();
    // The window screen-space UI is measured against. Upload sees only the
    // draw list, so the size it builds the default view matrix from travels
    // on the list rather than being read from the window resources again.
    draw_list.primary_window_size = frame_context
        .window_sizes
        .get(&PRIMARY_WINDOW_ID)
        .map(|&(width, height)| [width, height])
        .unwrap_or(DEFAULT_PRIMARY_WINDOW_SIZE);

    if let Some(mut existing) = resources.borrow_mut::<UiDrawList>() {
        *existing = draw_list;
    }

    if let Some(list) = overlay_list.as_deref_mut() {
        list.entries.sort_by_key(|entry| entry.sort_order);
    }
    if let Some(list) = camera_list.as_deref_mut() {
        list.entries.sort_by_key(|entry| entry.sort_order);
    }
    if let Some(list) = world_list.as_deref_mut() {
        list.entries.sort_by_key(|entry| entry.sort_order);
    }
}
