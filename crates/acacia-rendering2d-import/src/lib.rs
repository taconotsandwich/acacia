#![forbid(unsafe_code)]

mod aseprite;
mod aseprite_importer;
mod atlas_pack;
mod sprite_atlas_importer;
mod sprite_sheet_importer;

use acacia_import_core::ImporterRegistry;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(aseprite_importer::AsepriteImporter);
    registry.register_builtin(sprite_atlas_importer::SpriteAtlasImporter);
    registry.register_builtin(sprite_sheet_importer::SpriteSheetImporter);
}
