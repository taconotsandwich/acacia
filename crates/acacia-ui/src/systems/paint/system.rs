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
    // The rasterized ramps outlive the frame that filled them: a row a gradient
    // was given is still its row next frame, so the store is a resource rather
    // than something the draw list carries. Paint is the first to want one, so
    // paint is where it starts existing.
    if !world.resources().contains::<UiGradientRamps>() {
        world.insert_resource(UiGradientRamps::new());
    }
    let frame_context = ui_frame_context(world);
    let prepared_world_text = super::world_text::prepare_world_text(world);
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
    if let Some(atlas) = resources.borrow::<acacia_ui_text::GlyphAtlas>() {
        super::super::text::refresh_document_glyph_uvs(&mut store, &atlas);
    }

    let mut overlay_builder = DrawListBuilder::new();
    // Every canvas is drawn through a view of its own, built from the size it
    // was measured against. Canvases on different windows are measured against
    // different surfaces, so none of them can share one.
    let mut next_view_index = 0u32;

    for (entity, state) in store.iter_mut() {
        // A mounted canvas is never drawn as an entry of its own over a whole
        // window: it belongs inside its host's paint, at its element.
        if state.mount.is_some() {
            continue;
        }
        overlay_builder.begin_canvas(acacia_ui_paint::UiDrawEntryId {
            entity: *entity,
            view_index: next_view_index,
        });
        let batch_start = overlay_builder.batch_len();
        let surface = state.render_mode != crate::canvas::RenderMode::ScreenSpaceOverlay;
        if surface {
            overlay_builder.push_layer(0.0, acacia_ui_paint::UiLayerEffect::None);
        }

        let root = state.root();
        let focused_node = state.focused_node;
        // What the focused field is doing is what a caret, a highlight and a
        // preedit are drawn from; no other field has any of the three on
        // screen.
        let focused_field = focused_node.and_then(|node| state.text_fields.get(&node));
        let caret_shown = focused_node.is_none_or(|node| state.caret_blink.shown(node));
        paint_node_cached(
            MountedDom {
                dom: &state.dom,
                nodes: &state.nodes,
                visual_order: &state.visual_order,
                popups: &state.popups,
                text_fields: &state.text_fields,
            },
            &state.layout_tree,
            &state.inline_layout,
            &state.shaped_text,
            &state.shaped_text_keys,
            &mut state.geometry_cache,
            &state.compositor_opacity,
            focused_node,
            focused_field,
            caret_shown,
            &state.generated,
            root,
            ChildSpace::root(),
            &mut overlay_builder,
        );
        // The open popups, over the document and over each other in the order
        // they opened. Each is drawn from a clean clip and a canvas-space
        // origin: the layer decided where the box is, and a popup is not
        // confined by the boxes it was written among.
        for popup in state.popups.iter() {
            let view = MountedDom {
                dom: &state.dom,
                nodes: &state.nodes,
                visual_order: &state.visual_order,
                text_fields: &state.text_fields,
                popups: &state.popups,
            };
            if !view.is_displayed(popup.node) {
                continue;
            }
            overlay_builder.clip_to_root();
            paint_node_cached(
                view,
                &state.layout_tree,
                &state.inline_layout,
                &state.shaped_text,
                &state.shaped_text_keys,
                &mut state.geometry_cache,
                &state.compositor_opacity,
                focused_node,
                focused_field,
                caret_shown,
                &state.generated,
                popup.node,
                ChildSpace::root(),
                &mut overlay_builder,
            );
        }
        overlay_builder.flush();
        // Editor-only: append the selection outline into this canvas's batch
        // range so the GPU renderer replays it under the same per-mode transform
        // as the canvas content. A preview world mounts exactly one canvas, and
        // shipped games never carry the resource, so this stays a no-op for them.
        if let Some((rect, color, thickness)) = selection_highlight {
            overlay_builder.clip_to_root();
            overlay_builder.set_transform(None);
            push_selection_highlight(&mut overlay_builder, rect, color, thickness);
            overlay_builder.flush();
        }
        if surface {
            overlay_builder.pop_layer();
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
        // A canvas whose batches ask to be drawn through a transform needs a
        // view matrix per transform, so a canvas owns a block of views rather
        // than one: its own, then one for each distinct transform it asked for.
        let view_count = overlay_builder.canvas_view_count();
        let view_index = next_view_index;
        next_view_index = next_view_index.saturating_add(view_count);

        let entry = UiCanvasDrawEntry {
            entity: *entity,
            target_window: state.target_window,
            sort_order: state.sort_order,
            target_camera: state.target_camera,
            world_placement: state.world_placement,
            view_index,
            view_count,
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

    if let Some(list) = world_list.as_deref_mut() {
        super::world_text::append_world_text(
            prepared_world_text,
            &mut overlay_builder,
            list,
            &mut next_view_index,
        );
    }

    let Some(mut gradient_ramps) = resources.borrow_mut::<UiGradientRamps>() else {
        return;
    };
    let draw_list = overlay_builder.finish(&mut gradient_ramps);
    drop(gradient_ramps);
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
