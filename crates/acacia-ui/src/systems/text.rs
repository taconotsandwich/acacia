use acacia_ecs::World;
use acacia_loader::{AssetServer, BinaryAsset, CatalogEntry, HandleState};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_text::{FontSystem, GlyphAtlas, GlyphKey, ShapedText};

use crate::canvas_state::{UiDocumentStore, UiFontAssets};

// ---------------------------------------------------------------------------
// Text shaping
// ---------------------------------------------------------------------------

pub fn ui_font_asset_sync_system(world: &mut World) {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return;
    };
    let server_ptr: *const AssetServer = server;

    let loaded_fonts = {
        let Some(font_assets) = world.get_resource_mut::<UiFontAssets>() else {
            return;
        };
        let server = unsafe { &*server_ptr };

        if !font_assets.catalog_scanned {
            for asset_id in server.entry_ids_matching(is_font_entry) {
                font_assets
                    .handles
                    .entry(asset_id)
                    .or_insert_with(|| server.load::<BinaryAsset>(asset_id));
            }
            font_assets.catalog_scanned = true;
        }

        let mut loaded = Vec::new();
        for (id, handle) in font_assets.handles.iter() {
            if font_assets.registered.contains_key(id) || handle.state() != HandleState::Loaded {
                continue;
            }
            let Some(asset) = handle.get() else {
                continue;
            };
            font_assets.registered.insert(*id, true);
            loaded.push(asset.bytes.clone());
        }
        loaded
    };

    if loaded_fonts.is_empty() {
        return;
    }

    let Some(font_system) = world.get_resource_mut::<FontSystem>() else {
        return;
    };

    let mut changed = false;
    for bytes in loaded_fonts {
        changed |= font_system.register_font_data(bytes);
    }
    if !changed {
        return;
    }

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };
    mark_all_text_dirty(store);
}

fn is_font_entry(entry: &CatalogEntry) -> bool {
    entry.type_name == "BinaryAsset"
        && entry
            .keys
            .iter()
            .any(|key| matches!(asset_extension(key), Some("ttf" | "otf")))
}

fn asset_extension(key: &str) -> Option<&str> {
    key.split_once('#')
        .map_or(key, |(path, _)| path)
        .rsplit_once('.')
        .map(|(_, extension)| extension)
}

fn mark_all_text_dirty(store: &mut UiDocumentStore) {
    for (_entity, state) in store.iter_mut() {
        state.shaped_text.clear();
        state.shaped_text_keys.clear();
        state.shaped_text_atlas_keys.clear();
        state.geometry_cache.clear();
        for node in &mut state.dom.nodes {
            if node.text_content.is_some() {
                node.dirty.insert(DirtyFlags::PAINT_DIRTY);
                node.dirty.insert(DirtyFlags::LAYOUT_DIRTY);
            }
        }
    }
}

/// Glyph atlas population. Text wrapping/shaping is decided during layout (see
/// [`ui_layout_system`]); this system only guarantees that every glyph of every
/// currently-shaped text node has a region in the [`GlyphAtlas`] and up-to-date
/// UVs. It runs after layout so the shapes it consumes are at final widths.
pub fn ui_text_shaping_system(world: &mut World) {
    let Some(font_system) = world.get_resource_mut::<FontSystem>() else {
        return;
    };
    let font_system_ptr: *mut FontSystem = font_system;

    let Some(atlas) = world.get_resource_mut::<GlyphAtlas>() else {
        return;
    };
    let atlas_ptr: *mut GlyphAtlas = atlas;

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };

    for (_entity, state) in store.iter_mut() {
        let node_count = state.dom.nodes.len();
        for i in 0..node_count {
            let idx = i as u32;
            let node = &state.dom.nodes[i];
            if node.text_content.is_none() || !node.dirty.intersects(DirtyFlags::PAINT_DIRTY) {
                continue;
            }
            let font_size = node.computed_style.font_size;
            if let Some(shape_key) = state.shaped_text_keys.get(&idx) {
                if state.shaped_text_atlas_keys.get(&idx) == Some(shape_key) {
                    continue;
                }
            }
            let Some(shaped) = state.shaped_text.get_mut(&idx) else {
                continue;
            };
            // SAFETY: FontSystem, GlyphAtlas, and UiDocumentStore are disjoint
            // resources; nothing else borrows them for the body of this loop.
            let fs = unsafe { &mut *font_system_ptr };
            let atlas = unsafe { &mut *atlas_ptr };
            populate_glyph_uvs(shaped, fs, atlas, font_size);
            if let Some(shape_key) = state.shaped_text_keys.get(&idx) {
                state.shaped_text_atlas_keys.insert(idx, shape_key.clone());
            }
        }
    }
}

fn populate_glyph_uvs(
    shaped: &mut ShapedText,
    font_system: &mut FontSystem,
    atlas: &mut GlyphAtlas,
    font_size: f32,
) {
    for line in &shaped.lines {
        for glyph in &line.glyphs {
            let key = GlyphKey::new(glyph.font_id, glyph.glyph_id, font_size);
            let _ = atlas.get_or_insert(font_system, key, glyph.cache_key);
        }
    }

    let atlas_width = atlas.width().max(1) as f32;
    let atlas_height = atlas.height().max(1) as f32;
    for line in &mut shaped.lines {
        for glyph in &mut line.glyphs {
            let key = GlyphKey::new(glyph.font_id, glyph.glyph_id, font_size);
            let Some(region) = atlas.lookup(&key).copied() else {
                continue;
            };
            if region.width == 0 || region.height == 0 {
                continue;
            }
            glyph.uv_min = [
                region.x as f32 / atlas_width,
                region.y as f32 / atlas_height,
            ];
            glyph.uv_max = [
                (region.x as f32 + region.width as f32) / atlas_width,
                (region.y as f32 + region.height as f32) / atlas_height,
            ];
            glyph.x += region.left as f32;
            glyph.y -= region.top as f32;
            glyph.width = region.width as f32;
            glyph.height = region.height as f32;
        }
    }
}
