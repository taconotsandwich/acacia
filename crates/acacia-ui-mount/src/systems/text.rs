use acacia_core::{Asset, AssetState, Entity};
use acacia_ecs::World;
use acacia_loader::{AssetServer, CatalogEntry};
use acacia_text::{Font, FontSystem, GlyphAtlas, GlyphRasterMode, ShapedText, populate_glyph_atlas, refresh_glyph_uvs};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{FontSmoothing, TextRendering};

use crate::canvas_state::{FontFaceLoad, FontFaceLoadKey, UIFontAssets};
use crate::components::UITextState;
use crate::ecs_dom::{UIWorldViews, collect_pre_order};
use crate::mounted::{MountedUIInstance, UIDocumentStore};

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
            loaded.push(acacia_text::engine::FontState::of(&asset).bytes.clone());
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
            faces.push((
                key.family.clone(),
                key.weight,
                key.style,
                acacia_text::engine::FontState::of(&asset).bytes.clone(),
            ));
        }
        (loaded, faces, pending)
    };

    let (mut changed, current_revision) = {
        let Some(mut font_system) = world.get_resource_mut::<FontSystem>() else {
            return;
        };

        let mut changed = font_system.set_pending_fonts(pending_fonts);
        for bytes in loaded_fonts {
            changed |= font_system.register_font_data(bytes);
        }
        for (family, weight, style, bytes) in loaded_faces {
            changed |= font_system.register_font_face(&family, weight, style, bytes);
        }
        (changed, font_system.revision())
    };
    if let Some(mut font_assets) = world.get_resource_mut::<UIFontAssets>()
        && font_assets.last_font_revision != current_revision
    {
        font_assets.last_font_revision = current_revision;
        changed = true;
    }
    if !changed {
        return;
    }

    UIDocumentStore::for_each_instance_mut(world, |world, _entity, state| {
        mark_text_dirty(world, state);
    });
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

pub(super) fn mark_text_dirty(world: &mut World, state: &mut MountedUIInstance) {
    let nodes = collect_pre_order(world, state.root());
    {
        let mut text_states = world.component_view_mut::<UITextState>();
        for &entity in &nodes {
            if let Some(mut text_state) = text_states.get_mut(entity) {
                text_state.shaped = None;
                text_state.measure_key = None;
                text_state.atlas_key = None;
            }
        }
    }
    state.measure_cache.clear();
    state.inline_layout.formatted.clear();
    state
        .inline_layout
        .relayout
        .extend(state.inline_layout.contexts.keys().copied());
    for (_slot, derived) in state.generated.iter_mut() {
        derived.shaped = None;
        derived.shape_key = None;
    }
    mark_text_nodes_dirty(world, state, DirtyFlags::PAINT_DIRTY | DirtyFlags::LAYOUT_DIRTY);
}

fn mark_text_nodes_dirty(world: &mut World, state: &mut MountedUIInstance, flags: DirtyFlags) {
    let nodes = collect_pre_order(world, state.root());
    let to_mark: Vec<Entity> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        nodes
            .into_iter()
            .filter(|&idx| {
                view.text(idx).is_some() || crate::systems::controls::control_display_text(view, idx).is_some()
            })
            .collect()
    };
    for idx in to_mark {
        state.mark_local(world, idx, flags);
    }
    let mut owners: Vec<Entity> = Vec::new();
    for (&(owner, _slot), derived) in state.generated.iter_mut() {
        derived.atlas_key = None;
        owners.push(owner);
    }
    for owner in owners {
        state.mark_local(world, owner, flags);
    }
}

pub fn resolve_glyph_raster_mode(
    render_mode: crate::canvas::RenderMode,
    text_rendering: TextRendering,
    font_smoothing: FontSmoothing,
) -> GlyphRasterMode {
    if font_smoothing == FontSmoothing::None {
        return GlyphRasterMode::Pixel;
    }
    match text_rendering {
        TextRendering::GeometricPrecision => GlyphRasterMode::Sdf,
        TextRendering::Auto if render_mode == crate::canvas::RenderMode::WorldSpace => GlyphRasterMode::Sdf,
        TextRendering::Auto | TextRendering::OptimizeSpeed | TextRendering::OptimizeLegibility => {
            GlyphRasterMode::Smooth
        }
    }
}

pub fn ui_text_shaping_system(world: &mut World) {
    if !world.resources().contains::<FontSystem>()
        || !world.resources().contains::<GlyphAtlas>()
        || !world.resources().contains::<UIDocumentStore>()
    {
        return;
    }
    let frame_context = crate::systems::ui_frame_context(world).clone();
    world.resource_scope::<FontSystem, _>(|world, mut font_system| {
        world.resource_scope::<GlyphAtlas, _>(|world, mut atlas| {
            UIDocumentStore::for_each_instance_mut(world, |world, _entity, state| {
                let render_mode = state.render_mode;
                let target_scale = frame_context.window_scale(state.target_window);
                let pixel_scale = state.glyph_raster_scale_at(GlyphRasterMode::Pixel, target_scale);
                let nodes = collect_pre_order(world, state.root());
                if state.atlas_scale != target_scale || state.pixel_atlas_scale != pixel_scale {
                    state.atlas_scale = target_scale;
                    state.pixel_atlas_scale = pixel_scale;
                    {
                        let mut text_states = world.component_view_mut::<UITextState>();
                        for &idx in &nodes {
                            if let Some(mut text_state) = text_states.get_mut(idx) {
                                text_state.atlas_key = None;
                            }
                        }
                    }
                    mark_text_nodes_dirty(world, state, DirtyFlags::PAINT_DIRTY);
                }
                let scale_for = |mode: GlyphRasterMode| {
                    if mode == GlyphRasterMode::Pixel {
                        pixel_scale
                    } else {
                        target_scale
                    }
                };
                let candidates: Vec<(Entity, f32, GlyphRasterMode)> = {
                    let views = UIWorldViews::new(world);
                    let view = views.tree(state);
                    nodes
                        .iter()
                        .copied()
                        .filter_map(|idx| {
                            let derived_shape = view.shaped_text(idx).is_some();
                            if (!view.is_text(idx) && !derived_shape)
                                || !view.dirty(idx).intersects(DirtyFlags::PAINT_DIRTY)
                            {
                                return None;
                            }
                            let style = view.style(idx);
                            Some((
                                idx,
                                style.text_stroke_width,
                                resolve_glyph_raster_mode(render_mode, style.text_rendering, style.font_smoothing),
                            ))
                        })
                        .collect()
                };
                {
                    let mut text_states = world.component_view_mut::<UITextState>();
                    for (idx, stroke_width, raster_mode) in candidates {
                        let Some(mut text_state) = text_states.get_mut(idx) else {
                            continue;
                        };
                        let placed = text_state.measure_key.is_some() && text_state.atlas_key == text_state.measure_key;
                        if text_state.shaped.as_ref().is_none_or(|shaped| {
                            placed && shaped.stroke_width == stroke_width && shaped.raster_mode == raster_mode
                        }) {
                            continue;
                        }
                        let text_state = &mut *text_state;
                        let Some(shaped) = text_state.shaped.as_mut() else {
                            continue;
                        };
                        shaped.stroke_width = stroke_width;
                        shaped.raster_mode = raster_mode;
                        populate_glyph_uvs(shaped, &mut font_system, &mut atlas, scale_for(raster_mode));
                        text_state.atlas_key.clone_from(&text_state.measure_key);
                    }
                }
                for (_slot, derived) in state.generated.iter_mut() {
                    let stroke_width = derived.computed_style.text_stroke_width;
                    let raster_mode = resolve_glyph_raster_mode(
                        render_mode,
                        derived.computed_style.text_rendering,
                        derived.computed_style.font_smoothing,
                    );
                    let Some(shaped) = derived.shaped.as_mut() else {
                        continue;
                    };
                    if derived.shape_key.is_none()
                        || (derived.atlas_key == derived.shape_key
                            && shaped.stroke_width == stroke_width
                            && shaped.raster_mode == raster_mode)
                    {
                        continue;
                    }
                    shaped.stroke_width = stroke_width;
                    shaped.raster_mode = raster_mode;
                    populate_glyph_uvs(shaped, &mut font_system, &mut atlas, scale_for(raster_mode));
                    derived.atlas_key.clone_from(&derived.shape_key);
                }
            });
            refresh_document_glyph_uvs(world, &mut font_system, &mut atlas);
        });
    });
}

/// Places the text of every document whose glyphs the atlas moved again, and
/// points its glyphs at where they are now. Placed text asks the atlas for
/// nothing while it stays on screen, so after the atlas empties at a frame end
/// this is what puts it back.
///
/// The revision is read before the text is placed: if placing it moves glyphs
/// again, the next call places the document once more.
pub fn refresh_document_glyph_uvs(world: &mut World, font_system: &mut FontSystem, atlas: &mut GlyphAtlas) {
    UIDocumentStore::for_each_instance_mut(world, |world, _entity, state| {
        let revision = atlas.placement_revision();
        if state.atlas_placement_revision == revision {
            return;
        }
        let smooth_scale = state.atlas_scale;
        let pixel_scale = state.glyph_raster_scale(GlyphRasterMode::Pixel);
        let scale_for = |mode: GlyphRasterMode| {
            if mode == GlyphRasterMode::Pixel {
                pixel_scale
            } else {
                smooth_scale
            }
        };
        let nodes = collect_pre_order(world, state.root());
        let mut dirty_nodes = Vec::new();
        {
            let mut text_states = world.component_view_mut::<UITextState>();
            for entity in nodes {
                if let Some(mut text_state) = text_states.get_mut(entity)
                    && let Some(shaped) = text_state.shaped.as_mut()
                {
                    populate_glyph_uvs(shaped, font_system, atlas, scale_for(shaped.raster_mode));
                    state.geometry_cache.remove(entity);
                    dirty_nodes.push(entity);
                }
            }
        }
        for (&(owner, _), derived) in state.generated.iter_mut() {
            if let Some(shaped) = &mut derived.shaped {
                populate_glyph_uvs(shaped, font_system, atlas, scale_for(shaped.raster_mode));
                state.geometry_cache.remove(owner);
                dirty_nodes.push(owner);
            }
        }
        for node in dirty_nodes {
            state.mark_local(world, node, DirtyFlags::PAINT_DIRTY);
        }
        state.atlas_placement_revision = revision;
    });
}

pub(super) fn populate_glyph_uvs(
    shaped: &mut ShapedText,
    font_system: &mut FontSystem,
    atlas: &mut GlyphAtlas,
    target_scale: f32,
) {
    populate_glyph_atlas(shaped, font_system, atlas, target_scale);
    refresh_glyph_uvs(shaped, atlas, target_scale);
}
