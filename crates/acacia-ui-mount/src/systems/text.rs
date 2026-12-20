use acacia_core::Asset;
use acacia_core::AssetState;
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::{AssetServer, CatalogEntry};
use acacia_text::{Font, FontSystem, GlyphAtlas, ShapedText, populate_glyph_atlas, refresh_glyph_uvs};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::TextRendering;

use crate::canvas_state::{FontFaceLoad, FontFaceLoadKey, UIFontAssets};
use crate::mounted::{MountedUIInstance, UIDocumentStore};

// ---------------------------------------------------------------------------
// Text shaping
// ---------------------------------------------------------------------------

pub fn ui_font_asset_sync_system(world: &mut World) {
    let (loaded_fonts, loaded_faces, pending_fonts) = {
        let resources = world.resources();
        let Some(server) = resources.borrow::<AssetServer>() else {
            return;
        };
        let Some(mut font_assets) = resources.borrow_mut::<UIFontAssets>() else {
            return;
        };
        let font_assets = &mut *font_assets;

        if !font_assets.catalog_scanned {
            for asset_id in server.entry_ids_matching(is_font_entry) {
                font_assets
                    .handles
                    .entry(asset_id)
                    .or_insert_with(|| server.load::<Font>(asset_id));
            }
            font_assets.catalog_scanned = true;
        }

        if let Some(store) = resources.borrow::<UIDocumentStore>() {
            for (_entity, state) in store.iter() {
                for inline in state.inline_stylesheets() {
                    queue_font_faces(&server, font_assets, &inline.font_faces, None);
                }
                for (idx, sheet) in state.external_stylesheets.iter().enumerate() {
                    let Some(sheet) = sheet.as_ref() else {
                        continue;
                    };
                    let base = state.external_css_keys.get(idx).map(String::as_str);
                    queue_font_faces(&server, font_assets, &sheet.font_faces, base);
                }
            }
        }

        world.query_each::<&crate::text_renderer::TextRenderer, IncludeInactive, ()>(|(_, renderer)| {
            if renderer.font != acacia_core::AssetId::NIL {
                font_assets
                    .handles
                    .entry(renderer.font)
                    .or_insert_with(|| server.load::<Font>(renderer.font));
            }
        });

        let mut loaded = Vec::new();
        let mut pending = false;
        for (id, handle) in font_assets.handles.iter() {
            if font_assets.registered.contains_key(id) {
                continue;
            }
            match handle.state() {
                AssetState::NotLoaded | AssetState::Loading => {
                    pending = true;
                    continue;
                }
                AssetState::Failed | AssetState::Missing => continue,
                AssetState::Loaded => {}
            }
            let Some(asset) = handle.get() else {
                pending = true;
                continue;
            };
            font_assets.registered.insert(*id, true);
            loaded.push(asset.bytes.clone());
        }
        let mut faces = Vec::new();
        for (key, entry) in font_assets.font_faces.iter_mut() {
            if entry.registered {
                continue;
            }
            match entry.handle.state() {
                AssetState::NotLoaded | AssetState::Loading => {
                    pending = true;
                    continue;
                }
                AssetState::Failed | AssetState::Missing => continue,
                AssetState::Loaded => {}
            }
            let Some(asset) = entry.handle.get() else {
                pending = true;
                continue;
            };
            entry.registered = true;
            faces.push((key.family.clone(), key.weight, key.style, asset.bytes.clone()));
        }
        (loaded, faces, pending)
    };

    let Some(font_system) = world.get_resource_mut::<FontSystem>() else {
        return;
    };

    let mut changed = font_system.set_pending_fonts(pending_fonts);
    for bytes in loaded_fonts {
        changed |= font_system.register_font_data(bytes);
    }
    for (family, weight, style, bytes) in loaded_faces {
        changed |= font_system.register_font_face(&family, weight, style, bytes);
    }
    if !changed {
        return;
    }

    let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
        return;
    };
    mark_all_text_dirty(store);
}

fn queue_font_faces(
    server: &AssetServer,
    font_assets: &mut UIFontAssets,
    faces: &[acacia_ui_style::FontFaceRule],
    stylesheet_key: Option<&str>,
) {
    for face in faces {
        let resolved_src = stylesheet_key
            .and_then(|key| crate::systems::canvas_sync::resolve_css_href(key, &face.src))
            .unwrap_or_else(|| face.src.clone());
        if resolved_src.is_empty() {
            continue;
        }
        let key = FontFaceLoadKey {
            family: face.family.clone(),
            src: resolved_src,
            weight: face.weight,
            style: face.style,
        };
        if font_assets.font_faces.contains_key(&key) {
            continue;
        }
        let handle = if let Some((scheme, rest)) = key.src.split_once(':')
            && scheme.eq_ignore_ascii_case("asset")
        {
            let Ok(id) = rest.parse::<acacia_core::AssetId>() else {
                continue;
            };
            server.load::<Font>(id)
        } else if let Ok(handle) = server.load_key::<Font>(&key.src) {
            handle
        } else {
            continue;
        };
        font_assets.font_faces.insert(
            key,
            FontFaceLoad {
                handle,
                registered: false,
            },
        );
    }
}

fn is_font_entry(entry: &CatalogEntry) -> bool {
    entry.type_name == Font::TYPE_NAME
}

/// Invalidate every shaped result after the font database gained faces.
///
/// The measure cache is keyed by text and font *style*, not by which faces are
/// registered, so it has to be dropped too: otherwise the shapes produced
/// before the font arrived -- empty ones, when no face was available at all --
/// would be reused for the rest of the process.
///
/// Controls whose display text is derived rather than stored as a text child
/// (an IME preedit, or an empty field's placeholder) are marked alongside the
/// document's text nodes, so their shape is rebuilt instead of lost.
fn mark_all_text_dirty(store: &mut UIDocumentStore) {
    for (_entity, state) in store.iter_mut() {
        mark_text_dirty(state);
    }
}

/// Drop every shape and formatted line of `state`, and mark what shaped them
/// to be laid out and painted again.
pub(super) fn mark_text_dirty(state: &mut MountedUIInstance) {
    state.shaped_text.clear();
    state.shaped_text_keys.clear();
    state.shaped_text_atlas_keys.clear();
    state.measure_cache.clear();
    state.inline_layout.formatted.clear();
    state
        .inline_layout
        .relayout
        .extend(state.inline_layout.contexts.keys().copied());
    // A derived box holds its own shape rather than an entry in the table
    // just cleared, so the shape and the key that would have let it be
    // kept are dropped here instead.
    for (_slot, derived) in state.generated.iter_mut() {
        derived.shaped = None;
        derived.shape_key = None;
    }
    mark_text_nodes_dirty(state, DirtyFlags::PAINT_DIRTY | DirtyFlags::LAYOUT_DIRTY);
}

/// Apply `flags` to every node whose display text is shaped: the document's own
/// text nodes plus the controls that derive their display text (a placeholder
/// or an IME preedit) instead of storing it as a text child.
fn mark_text_nodes_dirty(state: &mut MountedUIInstance, flags: DirtyFlags) {
    let mut cursor = 0u32;
    while let Some(idx) = state.next_live_index(cursor) {
        cursor = idx + 1;
        let is_text = state.text_at(idx).is_some();
        let derives_text = !is_text && crate::systems::controls::control_display_text(state, idx).is_some();
        if (is_text || derives_text)
            && let Some(mut live) = state.live_node_mut(idx)
        {
            live.mark_local(flags);
        }
    }
    // A derived box is drawn when its owner is, and its glyphs need placing in
    // the atlas again for the same reason a node's do, so the owner carries
    // the flags and the box gives up the placement it had.
    let mut owners: Vec<u32> = Vec::new();
    for (&(owner, _slot), derived) in state.generated.iter_mut() {
        derived.atlas_key = None;
        owners.push(owner);
    }
    for owner in owners {
        if let Some(mut live) = state.live_node_mut(owner) {
            live.mark_local(flags);
        }
    }
}

/// Whether text rendered in `render_mode` under CSS `text_rendering` uses the
/// single-channel SDF atlas path rather than pixel-grid bitmap glyphs.
pub fn use_sdf_text(render_mode: crate::canvas::RenderMode, text_rendering: TextRendering) -> bool {
    match text_rendering {
        TextRendering::GeometricPrecision => true,
        TextRendering::Auto => render_mode == crate::canvas::RenderMode::WorldSpace,
        TextRendering::OptimizeSpeed | TextRendering::OptimizeLegibility => false,
    }
}

/// Glyph atlas population. Text wrapping/shaping is decided during layout (see
/// [`ui_layout_system`]); this system only guarantees that every glyph of every
/// currently-shaped text node has a region in the [`GlyphAtlas`] and up-to-date
/// UVs. It runs after layout so the shapes it consumes are at final widths.
pub fn ui_text_shaping_system(world: &mut World) {
    let frame_context = crate::systems::ui_frame_context(world);
    let resources = world.resources();
    let Some(mut font_system) = resources.borrow_mut::<FontSystem>() else {
        return;
    };
    let Some(mut atlas) = resources.borrow_mut::<GlyphAtlas>() else {
        return;
    };
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };

    for (_entity, state) in store.iter_mut() {
        let render_mode = state.render_mode;
        let target_scale = frame_context.window_scale(state.target_window);
        if state.atlas_scale != target_scale {
            // The target window changed display scale, so every glyph needs a
            // bitmap at the new physical size and a fresh placement. Layout
            // has already built the lines on the new device pixels, so this
            // invalidates atlas placement and paint.
            state.atlas_scale = target_scale;
            state.shaped_text_atlas_keys.clear();
            mark_text_nodes_dirty(state, DirtyFlags::PAINT_DIRTY);
        }
        let mut cursor = 0u32;
        while let Some(idx) = state.next_live_index(cursor) {
            cursor = idx + 1;
            // An element carries a shape only when it derived its own display
            // text (a control's IME preedit or placeholder); those glyphs need
            // atlas regions exactly like a document text node's do.
            let (stroke_width, use_sdf) = {
                let Some(live) = state.view().live_node(idx) else {
                    continue;
                };
                let derived_shape = state.shaped_text.contains_key(&idx);
                if (!live.node().is_text() && !derived_shape) || !live.state().dirty.intersects(DirtyFlags::PAINT_DIRTY)
                {
                    continue;
                }
                // A stroke or rendering mode change places glyphs again from the
                // shape without reshaping.
                (
                    live.style().text_stroke_width,
                    use_sdf_text(render_mode, live.style().text_rendering),
                )
            };
            let placed = state
                .shaped_text_keys
                .get(&idx)
                .is_some_and(|key| state.shaped_text_atlas_keys.get(&idx) == Some(key));
            let Some(shaped) = state.shaped_text.get_mut(&idx) else {
                continue;
            };
            if placed && shaped.stroke_width == stroke_width && shaped.sdf == use_sdf {
                continue;
            }
            shaped.stroke_width = stroke_width;
            shaped.sdf = use_sdf;
            populate_glyph_uvs(shaped, &mut font_system, &mut atlas, target_scale);
            if let Some(shape_key) = state.shaped_text_keys.get(&idx) {
                state.shaped_text_atlas_keys.insert(idx, shape_key.clone());
            }
        }
        // A derived box has no node index to be looked up under, so its own
        // shape key is what says whether its glyphs are already placed.
        for (_slot, derived) in state.generated.iter_mut() {
            let stroke_width = derived.computed_style.text_stroke_width;
            let use_sdf = use_sdf_text(render_mode, derived.computed_style.text_rendering);
            let Some(shaped) = derived.shaped.as_mut() else {
                continue;
            };
            if derived.shape_key.is_none()
                || (derived.atlas_key == derived.shape_key
                    && shaped.stroke_width == stroke_width
                    && shaped.sdf == use_sdf)
            {
                continue;
            }
            shaped.stroke_width = stroke_width;
            shaped.sdf = use_sdf;
            populate_glyph_uvs(shaped, &mut font_system, &mut atlas, target_scale);
            derived.atlas_key.clone_from(&derived.shape_key);
        }
    }
    refresh_document_glyph_uvs(&mut store, &atlas);
}

/// Growth can relocate glyphs populated by an earlier node or canvas. Keep
/// layout and shaping caches, but replace UVs and text geometry before paint.
pub fn refresh_document_glyph_uvs(store: &mut UIDocumentStore, atlas: &GlyphAtlas) {
    for (_, state) in store.iter_mut() {
        if state.atlas_placement_revision == atlas.placement_revision() {
            continue;
        }
        let mut dirty_nodes = Vec::new();
        for (&node, shaped) in &mut state.shaped_text {
            refresh_glyph_uvs(shaped, atlas, state.atlas_scale);
            state.geometry_cache.remove(node);
            dirty_nodes.push(node);
        }
        for (&(owner, _), derived) in state.generated.iter_mut() {
            if let Some(shaped) = &mut derived.shaped {
                refresh_glyph_uvs(shaped, atlas, state.atlas_scale);
                state.geometry_cache.remove(owner);
                dirty_nodes.push(owner);
            }
        }
        for node in dirty_nodes {
            if let Some(mut live) = state.live_node_mut(node) {
                live.mark_local(DirtyFlags::PAINT_DIRTY);
            }
        }
        state.atlas_placement_revision = atlas.placement_revision();
    }
}

/// Give every glyph of `shaped` an atlas region rasterized at `target_scale`
/// and the placement that region implies, and a second region for the stroke
/// along its outline when `shaped` asks for one.
///
/// The atlas holds physical pixels: a glyph on a 2x window is rasterized at
/// twice its logical font size, so its bearings and bounds come back in
/// physical pixels and are divided by the scale again here. Shaped advances,
/// pen positions, and line heights are logical throughout and are never
/// touched. Placement is written, not accumulated, so re-running this after a
/// scale change replaces the previous scale's placement.
pub(super) fn populate_glyph_uvs(
    shaped: &mut ShapedText,
    font_system: &mut FontSystem,
    atlas: &mut GlyphAtlas,
    target_scale: f32,
) {
    populate_glyph_atlas(shaped, font_system, atlas, target_scale);
    refresh_glyph_uvs(shaped, atlas, target_scale);
}
