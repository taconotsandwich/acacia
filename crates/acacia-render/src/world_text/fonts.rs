use std::collections::{HashMap, HashSet};

use acacia_core::{Asset, AssetId, AssetState};
use acacia_ecs::{IncludeInactive, Resource, World};
use acacia_loader::{AssetServer, CatalogEntry, Handle};
use acacia_text::{Font, FontSystem};

use super::TextRenderer;

/// Tracks catalog and `TextRenderer` font asset handles synced into [`FontSystem`].
#[derive(Default)]
pub struct FontAssets {
    pub handles: HashMap<AssetId, Handle<Font>>,
    pub registered: HashSet<AssetId>,
    pub catalog_scanned: bool,
}

impl Resource for FontAssets {}

fn is_font_entry(entry: &CatalogEntry) -> bool {
    entry.type_name == Font::TYPE_NAME
}

/// Loads project catalog fonts and `TextRenderer.font` handles into [`FontSystem`].
pub fn font_asset_sync_system(world: &mut World) {
    let (loaded_fonts, pending_fonts) = {
        let resources = world.resources();
        let Some(server) = resources.borrow::<AssetServer>() else {
            return;
        };
        let Some(mut font_assets) = resources.borrow_mut::<FontAssets>() else {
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

        world.query_each::<&TextRenderer, IncludeInactive, ()>(|(_, renderer)| {
            if renderer.font != AssetId::NIL {
                font_assets
                    .handles
                    .entry(renderer.font)
                    .or_insert_with(|| server.load::<Font>(renderer.font));
            }
        });

        let mut loaded_fonts = Vec::new();
        let mut pending = false;
        for (&asset_id, handle) in &font_assets.handles {
            if font_assets.registered.contains(&asset_id) {
                continue;
            }
            match handle.state() {
                AssetState::Loaded => {
                    if let Some(font) = handle.get() {
                        loaded_fonts.push((asset_id, acacia_text::engine::FontState::of(&font).bytes.clone()));
                    } else {
                        pending = true;
                    }
                }
                AssetState::Loading | AssetState::NotLoaded => {
                    pending = true;
                }
                AssetState::Failed | AssetState::Missing => {}
            }
        }
        (loaded_fonts, pending)
    };

    let mut registered_ids = Vec::with_capacity(loaded_fonts.len());
    if let Some(mut font_system) = world.resources().borrow_mut::<FontSystem>() {
        for (asset_id, bytes) in loaded_fonts {
            font_system.register_font_data(bytes);
            registered_ids.push(asset_id);
        }
        font_system.set_pending_fonts(pending_fonts);
    }

    if let Some(mut font_assets) = world.resources().borrow_mut::<FontAssets>() {
        for asset_id in registered_ids {
            font_assets.registered.insert(asset_id);
        }
    }
}
