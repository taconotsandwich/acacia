//! Shared helpers that turn `SpriteEmission` records into `ImportOutput`
//! entries.
//!
//! Used by:
//! - `ImageImporter` (PNG + `.spriteimport` sidecar) — sprites slice the
//!   imported `Image` and emit one `StoredSprite` per slice plus a single
//!   `StoredTextureAtlas` for the whole texture.
//! - `SpriteAtlasImporter` (`.spriteatlas`) — sprites are pre-packed; the
//!   helper still writes one `StoredSprite` per source plus the atlas.

use std::fs;
use std::path::Path;

use acacia_asset::{hash_bytes, ImportContext, ImportOutput};
use acacia_core::AssetId;
use acacia_render2d::sprite_asset::{
    ColorSpace, SpriteFilter, SpriteWrap, StoredAtlasEntry, StoredSprite, StoredSpriteMesh,
    StoredTextureAtlas,
};

use crate::sprite_settings::{SidecarColorSpace, SidecarFilter, SidecarWrap};
use crate::sprite_slicing::SpriteEmission;

/// Encode a `Stored*` cache record as a binary `AVAL` value payload — the
/// on-disk form the render2d loaders sniff and decode. Shared by every sprite
/// and atlas emit site so cache files are byte-identical across importers.
pub(crate) fn encode_stored<T: serde::Serialize>(
    stored: &T,
) -> Result<Vec<u8>, acacia_binary::ValueError> {
    Ok(acacia_binary::binary_value::encode(
        &acacia_binary::to_value(stored)?,
    ))
}

/// Map sidecar filter -> runtime/stored enum.
pub fn map_filter(filter: Option<SidecarFilter>) -> SpriteFilter {
    match filter {
        Some(SidecarFilter::Linear) => SpriteFilter::Linear,
        Some(SidecarFilter::Nearest) | None => SpriteFilter::Nearest,
    }
}

/// Map sidecar wrap -> runtime/stored enum.
pub fn map_wrap(wrap: Option<SidecarWrap>) -> SpriteWrap {
    match wrap {
        Some(SidecarWrap::Repeat) => SpriteWrap::Repeat,
        Some(SidecarWrap::Mirror) => SpriteWrap::Mirror,
        Some(SidecarWrap::Clamp) | None => SpriteWrap::Clamp,
    }
}

/// Map sidecar colour-space -> runtime/stored enum.
pub fn map_color_space(cs: Option<SidecarColorSpace>) -> ColorSpace {
    match cs {
        Some(SidecarColorSpace::Linear) => ColorSpace::Linear,
        Some(SidecarColorSpace::Srgb) | None => ColorSpace::Srgb,
    }
}

/// Where to write a subasset cache file. The pipeline overrides `.bin` with
/// the loader-registered extension (`sprite`, `atlas`).
fn cache_path_for_subasset(ctx: &ImportContext, id: AssetId, ext: &str) -> String {
    let bin = ctx.cache_path(id);
    let bin_path = Path::new(&bin);
    let parent = bin_path.parent().map(|p| p.to_path_buf());
    let file_name = format!("{id}.{ext}");
    match parent {
        Some(parent) => parent.join(file_name).to_string_lossy().to_string(),
        None => file_name,
    }
}

/// Common settings the importer feeds to every emitted `StoredSprite`. These
/// are the texture-level properties that apply identically to every slice.
/// The atlas id itself is derived from `ctx.subasset_id("atlas")` inside
/// [`emit_sprite_outputs`] so callers don't have to recompute it.
#[derive(Debug, Clone)]
pub struct StoredSpriteCommon {
    pub pixels_per_unit: f32,
    pub color_space: ColorSpace,
    pub premultiplied: bool,
    pub filter: SpriteFilter,
    pub wrap: SpriteWrap,
    pub normal_map: Option<AssetId>,
}

/// Write the sprites + atlas to per-profile cache files and return the
/// `ImportOutput` records (sprites first, then the atlas). The image
/// referenced by the atlas is the primary `Image` for the importer, which
/// owns the slicing texture; the caller passes its `AssetId` in
/// `texture_id`.
pub fn emit_sprite_outputs(
    ctx: &ImportContext,
    texture_id: AssetId,
    width: u32,
    height: u32,
    emissions: &[SpriteEmission],
    common: &StoredSpriteCommon,
) -> Result<Vec<ImportOutput>, acacia_asset::AssetRegistryError> {
    let mut outputs = Vec::with_capacity(emissions.len() + 1);

    // Compute atlas id up-front so each StoredSprite can reference it.
    let atlas_subasset_id = ctx.subasset_id("atlas");

    let mut atlas_entries: Vec<StoredAtlasEntry> = Vec::with_capacity(emissions.len());

    for emission in emissions {
        let fragment = sprite_fragment(&emission.id_basis);
        let sprite_id = ctx.subasset_id(&fragment);
        let stored = StoredSprite {
            atlas: atlas_subasset_id,
            rect: emission.rect,
            trim_rect: emission.trim_rect,
            pivot: [emission.pivot.x, emission.pivot.y],
            pixels_per_unit: common.pixels_per_unit,
            border: emission.border,
            mesh: emission.mesh.as_ref().map(|m| StoredSpriteMesh {
                vertices: m.vertices.clone(),
                uvs: m.uvs.clone(),
                indices: m.indices.clone(),
            }),
            physics_shape: emission.physics.clone(),
            normal_map: common.normal_map,
            color_space: common.color_space,
            premultiplied: common.premultiplied,
            filter: common.filter,
            wrap: common.wrap,
        };
        let bytes = encode_stored(&stored).map_err(|err| {
            acacia_asset::AssetRegistryError::Import(format!(
                "failed to serialize sprite '{}': {err}",
                emission.name
            ))
        })?;
        let path = cache_path_for_subasset(ctx, sprite_id, "sprite");
        if let Some(parent) = Path::new(&path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, &bytes)?;
        let hash = hash_bytes(&bytes);
        let mut sprite_deps = vec![atlas_subasset_id];
        if let Some(nm) = common.normal_map {
            sprite_deps.push(nm);
        }
        outputs.push(ImportOutput {
            asset_id: sprite_id,
            subasset: Some(fragment.clone()),
            type_name: "Sprite".to_string(),
            output_path: path,
            output_hash: hash,
            dependencies: sprite_deps,
        });
        atlas_entries.push(StoredAtlasEntry {
            name: emission.name.clone(),
            sprite_id,
            rect: emission.rect,
            pivot: [emission.pivot.x, emission.pivot.y],
        });
    }

    // Atlas TOML. The importer currently bakes per-atlas defaults: the
    // renderer reads `filter_mode` / `alpha_mode` per atlas, while the
    // pipeline tracks per-sprite filter/wrap/premultiplied. Keeping atlas-
    // wide defaults here means atlases composited from sprites with mixed
    // sampler settings still render coherently; per-sprite overrides ride
    // the `Sprite` shape and are applied where the renderer reads them.
    let atlas = StoredTextureAtlas {
        texture: texture_id,
        width,
        height,
        key: String::new(),
        sprites: atlas_entries,
        filter_mode: Default::default(),
        alpha_mode: Default::default(),
    };
    let atlas_bytes = encode_stored(&atlas).map_err(|err| {
        acacia_asset::AssetRegistryError::Import(format!("failed to serialize atlas: {err}"))
    })?;
    let atlas_path = cache_path_for_subasset(ctx, atlas_subasset_id, "atlas");
    if let Some(parent) = Path::new(&atlas_path).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&atlas_path, &atlas_bytes)?;
    let atlas_hash = hash_bytes(&atlas_bytes);
    outputs.push(ImportOutput {
        asset_id: atlas_subasset_id,
        subasset: Some("atlas".to_string()),
        type_name: "TextureAtlas".to_string(),
        output_path: atlas_path,
        output_hash: atlas_hash,
        dependencies: vec![texture_id],
    });

    Ok(outputs)
}

/// Compose the slash-form subasset fragment a sprite uses (`sprite/<basis>`).
pub fn sprite_fragment(basis: &str) -> String {
    format!("sprite/{basis}")
}
