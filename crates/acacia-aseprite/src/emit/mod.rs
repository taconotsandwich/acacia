mod assets;
mod node;
mod packing;

use acacia_asset::{ImportContext, ImportResult};

use crate::composite::composite_document;
use crate::{AsepriteDocument, AsepriteError, AsepriteImportSettings};

pub(crate) fn emit_import(
    ctx: &ImportContext,
    document: &AsepriteDocument,
    settings: &AsepriteImportSettings,
) -> Result<ImportResult, AsepriteError> {
    let frames = composite_document(document)?;
    let items = packing::sprite_items(document, &frames)?;
    let pages = packing::pack_items(
        &items,
        ctx.active_profile.max_texture_size,
        settings.atlas_padding,
    )?;
    let assets = assets::emit_assets(ctx, document, &frames, &items, &pages, settings)?;
    let primary = node::emit_primary(ctx, document, settings, &assets)?;
    let mut outputs = Vec::with_capacity(assets.outputs.len() + 1);
    outputs.push(primary);
    outputs.extend(assets.outputs);
    Ok(ImportResult { outputs })
}
