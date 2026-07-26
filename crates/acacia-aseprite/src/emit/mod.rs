mod assets;
mod node;
mod packing;

use acacia_asset::{ImportExecuteRequest, ImportResult};
use acacia_core::AssetId;

use crate::composite::composite_document;
use crate::{AsepriteDocument, AsepriteError, AsepriteImportSettings};

fn derived_asset_id(ctx: &ImportExecuteRequest, fragment: &str) -> Result<AssetId, AsepriteError> {
    ctx.subasset_id(fragment)
        .map_err(|error| AsepriteError::Import(error.to_string()))
}

pub(crate) fn emit_import(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    settings: &AsepriteImportSettings,
) -> Result<ImportResult, AsepriteError> {
    let frames = composite_document(document)?;
    let items = packing::sprite_items(document, &frames)?;
    let pages = packing::pack_items(
        &items,
        ctx.target().max_texture_size(),
        settings.atlas_padding,
    )?;
    let assets = assets::emit_assets(ctx, document, &frames, &items, &pages, settings)?;
    let primary = node::emit_primary(ctx, document, settings, &assets)?;
    let mut outputs = Vec::with_capacity(assets.outputs.len() + 1);
    outputs.push(primary);
    outputs.extend(assets.outputs);
    Ok(ImportResult { outputs })
}
