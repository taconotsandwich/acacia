use super::*;
// ---------------------------------------------------------------------------
// Paint: depth-first traversal with borders and overflow clipping
// ---------------------------------------------------------------------------

pub fn ui_paint_system(world: &mut World) {
    // Editor-only selection highlight. Read (and copy out) before any mutable
    // world borrow below; absent for shipped games, so this is a no-op for them.
    let selection_highlight = world
        .get_resource::<UIDebugHighlight>()
        .and_then(|highlight| highlight.rect.map(|rect| (rect, highlight.color, highlight.thickness)));
    // The image masks `hit-test-alpha` reads are asked for here and built by
    // the upload, so they outlive a frame.
    if !world.resources().contains::<acacia_ui_paint::UIImageCoverage>() {
        world.insert_resource(acacia_ui_paint::UIImageCoverage::default());
    }
    if !world.resources().contains::<UIDocumentStore>() {
        let resources = world.resources();
        if let Some(mut list) = resources.borrow_mut::<UIOverlayDrawList>() {
            list.entries.clear();
        }
        if let Some(mut list) = resources.borrow_mut::<UIScreenCameraDrawList>() {
            list.entries.clear();
        }
        if let Some(mut list) = resources.borrow_mut::<UIWorldSpaceDrawList>() {
            list.entries.clear();
        }
        return;
    }

    if world.resources().contains::<acacia_text::GlyphAtlas>() {
        world
            .resource_scope::<acacia_text::GlyphAtlas, _>(|world, atlas| {
                if world.resources().contains::<acacia_text::FontSystem>() {
                    world
                        .resource_scope::<acacia_text::FontSystem, _>(|world, fonts| {
                            super::draw::shape_draw_lists(world, fonts, atlas);
                            acacia_ui_mount::systems::text::refresh_document_glyph_uvs(world, fonts, atlas);
                        })
                        .expect("FontSystem presence checked");
                }
            })
            .expect("GlyphAtlas presence checked");
    }
    if world.resources().contains::<acacia_loader::AssetServer>() {
        world
            .resource_scope::<acacia_loader::AssetServer, _>(|world, server| {
                super::vector::resolve_vector_images(world, server);
            })
            .expect("AssetServer presence checked");
    }
    if world.resources().contains::<acacia_ui_paint::UIImageCoverage>() {
        world
            .resource_scope::<acacia_ui_paint::UIImageCoverage, _>(|world, coverage| {
                let resources = world.resources();
                if let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() {
                    acacia_ui_mount::systems::geometry::coverage::share_coverage(
                        world,
                        store.iter_mut().map(|(_, state)| state),
                        coverage,
                    );
                }
            })
            .expect("UIImageCoverage presence checked");
    }

    let painted_roots = {
        let frame_context = ui_frame_context(world);
        let resources = world.resources();
        let mut overlay_list = resources.borrow_mut::<UIOverlayDrawList>();
        let mut camera_list = resources.borrow_mut::<UIScreenCameraDrawList>();
        let mut world_list = resources.borrow_mut::<UIWorldSpaceDrawList>();
        if let Some(list) = overlay_list.as_deref_mut() {
            list.entries.clear();
        }
        if let Some(list) = camera_list.as_deref_mut() {
            list.entries.clear();
        }
        if let Some(list) = world_list.as_deref_mut() {
            list.entries.clear();
        }
        let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
            return;
        };
        let views = UIWorldViews::new(world);

        // A mounted canvas is never drawn as an entry of its own over a whole
        // window: it belongs inside its host's paint, at its element, and one that
        // has no place there is drawn nowhere. The walk of the canvases the
        // windows hold borrows the placed ones from the store beside them.
        let (mut mounts, windows) = super::mount::Mounts::split(&mut store);
        let mut overlay_builder = DrawListBuilder::new();
        // Every canvas is drawn through a view of its own, built from the size it
        // was measured against. Canvases on different windows are measured against
        // different surfaces, so none of them can share one.
        let mut next_view_index = 0u32;
        let mut painted_roots = Vec::with_capacity(windows.len());

        for (entity, state) in windows {
            painted_roots.push(state.root());
            overlay_builder.begin_canvas(acacia_ui_paint::UIDrawEntryId {
                entity,
                view_index: next_view_index,
            });
            let batch_start = overlay_builder.batch_len();
            let surface = state.render_mode != acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay;
            if surface {
                overlay_builder.push_layer(0.0, Vec::new());
            }

            super::mount::paint_canvas(
                &views,
                entity,
                state,
                &mut mounts,
                &mut overlay_builder,
                &mut painted_roots,
            );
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
            let layout_size = state.last_layout_size.unwrap_or_else(|| match state.render_mode {
                acacia_ui_mount::canvas::RenderMode::WorldSpace => [
                    (state.world_size[0] * state.pixels_per_unit).max(1.0),
                    (state.world_size[1] * state.pixels_per_unit).max(1.0),
                ],
                acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay
                | acacia_ui_mount::canvas::RenderMode::ScreenSpaceCamera => state.reference_resolution,
            });
            // A canvas whose batches ask to be drawn through a transform needs a
            // view matrix per transform, so a canvas owns a block of views rather
            // than one: its own, then one for each distinct transform it asked for.
            let view_count = overlay_builder.canvas_view_count();
            let view_index = next_view_index;
            next_view_index = next_view_index.saturating_add(view_count);

            let entry = UICanvasDrawEntry {
                entity,
                target_window: state.target_window,
                sort_layer: state.sort_layer,
                sort_order: state.sort_order,
                target_camera: state.target_camera,
                world_placement: state.world_placement,
                view_index,
                view_count,
                layout_size,
                screen_rect: canvas_screen_rect(state, &frame_context),
                pixels_per_unit: state.pixels_per_unit,
                world_size: state.world_size,
                depth_test: state.depth_test,
                face_camera: state.face_camera,
                batch_start,
                batch_count,
            };
            match state.render_mode {
                acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay => {
                    if let Some(list) = overlay_list.as_deref_mut() {
                        list.entries.push(entry);
                    }
                }
                acacia_ui_mount::canvas::RenderMode::ScreenSpaceCamera => {
                    if let Some(list) = camera_list.as_deref_mut() {
                        list.entries.push(entry);
                    }
                }
                acacia_ui_mount::canvas::RenderMode::WorldSpace => {
                    if let Some(list) = world_list.as_deref_mut() {
                        list.entries.push(UICanvasDrawEntry {
                            target_camera: None,
                            ..entry
                        });
                    }
                }
            }
        }

        let draw_list = overlay_builder.finish();
        if let Some(mut existing) = resources.borrow_mut::<UIDrawList>() {
            *existing = draw_list;
        }

        if let Some(list) = overlay_list.as_deref_mut() {
            list.entries.sort_by_key(|entry| (entry.sort_layer, entry.sort_order));
        }
        if let Some(list) = camera_list.as_deref_mut() {
            list.entries.sort_by_key(|entry| (entry.sort_layer, entry.sort_order));
        }
        if let Some(list) = world_list.as_deref_mut() {
            list.entries.sort_by_key(|entry| (entry.sort_layer, entry.sort_order));
        }
        painted_roots
    };

    let mut layouts = world.component_view_mut::<acacia_ui_mount::components::UILayoutState>();
    let children = world.component_view::<acacia_ecs::Children>();
    let mut stack = painted_roots;
    while let Some(node) = stack.pop() {
        if let Some(layout) = layouts.get_mut(node) {
            layout.dirty.remove(DirtyFlags::PAINT_DIRTY);
        }
        if let Some(kids) = children.get(node) {
            stack.extend(kids.0.iter().copied());
        }
    }
}
