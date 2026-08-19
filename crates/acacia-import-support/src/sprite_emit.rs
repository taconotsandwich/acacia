//! Shared helpers that turn `SpriteEmission` records into `ImportOutput`
//! entries.
//!
//! Used by:
//! - `ImageImporter` — sprites slice the
//!   imported `Texture` and emit one `StoredSprite` per slice plus a single
//!   `StoredTextureAtlas` for the whole texture.
//! - `SpriteAtlasImporter` (`.spriteatlas`) — sprites are pre-packed; the
//!   helper still writes one `StoredSprite` per source plus the atlas.

use std::fs;
use std::path::Path;

use acacia_asset::{ImportExecuteRequest, ImportOutput};
use acacia_core::AssetId;
use acacia_render2d::sprite_asset::{
    AlphaMode, ColorSpace, FilterMode, SpriteFilter, SpriteWrap, StoredAtlasEntry, StoredSprite,
    StoredSpriteMesh, StoredTextureAtlas,
};

use crate::sprite_settings::{TextureColorSpace, TextureFilter, TextureWrap};
use crate::sprite_slicing::SpriteEmission;

/// Encode a `Stored*` cache record as the binary `AVAL` value payload consumed
/// by the render2d loaders. Shared by every sprite and atlas emit site so cache
/// files are byte-identical across importers.
pub fn encode_stored<T: serde::Serialize>(
    stored: &T,
) -> Result<Vec<u8>, acacia_binary::ValueError> {
    Ok(acacia_binary::binary_value::encode(
        &acacia_binary::to_value(stored)?,
    ))
}

pub fn map_filter(filter: TextureFilter) -> SpriteFilter {
    match filter {
        TextureFilter::Linear => SpriteFilter::Linear,
        TextureFilter::Nearest => SpriteFilter::Nearest,
    }
}

pub fn map_wrap(wrap: TextureWrap) -> SpriteWrap {
    match wrap {
        TextureWrap::Repeat => SpriteWrap::Repeat,
        TextureWrap::Mirror => SpriteWrap::Mirror,
        TextureWrap::Clamp => SpriteWrap::Clamp,
    }
}

pub fn map_color_space(cs: TextureColorSpace) -> ColorSpace {
    match cs {
        TextureColorSpace::Linear => ColorSpace::Linear,
        TextureColorSpace::Srgb => ColorSpace::Srgb,
    }
}

/// Where to write a subasset cache file. The pipeline replaces `.bin` with
/// the supplied loader-registered extension.
pub fn cache_path_for_subasset(ctx: &ImportExecuteRequest, id: AssetId, ext: &str) -> String {
    let bin = ctx.output_path(id);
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
/// The atlas id itself is derived from the fragment passed to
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

/// Write the sprites and atlas to exact-target cache files and return the
/// `ImportOutput` records (sprites first, then the atlas). The atlas references
/// the caller-supplied `texture_id`, which may be a primary texture or a page
/// subasset.
pub fn emit_sprite_outputs(
    ctx: &ImportExecuteRequest,
    texture_id: AssetId,
    atlas_fragment: &str,
    width: u32,
    height: u32,
    emissions: &[SpriteEmission],
    common: &StoredSpriteCommon,
) -> Result<Vec<ImportOutput>, acacia_asset::AssetRegistryError> {
    if Path::new(atlas_fragment)
        .extension()
        .and_then(|extension| extension.to_str())
        != Some("acaciadata")
    {
        return Err(acacia_asset::AssetRegistryError::Import(format!(
            "texture-atlas subasset fragment '{atlas_fragment}' must end in .acaciadata"
        )));
    }
    let mut outputs = Vec::with_capacity(emissions.len() + 1);

    // Compute atlas id up-front so each StoredSprite can reference it.
    let atlas_subasset_id = ctx.subasset_id(atlas_fragment)?;

    let mut atlas_entries: Vec<StoredAtlasEntry> = Vec::with_capacity(emissions.len());

    for emission in emissions {
        let fragment = sprite_fragment(&emission.id_basis);
        let sprite_id = ctx.subasset_id(&fragment)?;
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
        let path = cache_path_for_subasset(ctx, sprite_id, "acaciadata");
        if let Some(parent) = Path::new(&path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, &bytes)?;
        let mut sprite_deps = vec![atlas_subasset_id];
        if let Some(nm) = common.normal_map {
            sprite_deps.push(nm);
        }
        outputs.push(ImportOutput {
            asset_id: sprite_id,
            subasset: Some(fragment.clone()),
            type_name: "acacia.render2d.sprite".to_string(),
            output_path: path,
            dependencies: sprite_deps,
        });
        atlas_entries.push(StoredAtlasEntry {
            name: emission.name.clone(),
            sprite_id,
            rect: emission.rect,
            pivot: [emission.pivot.x, emission.pivot.y],
        });
    }

    let filter_mode = match common.filter {
        SpriteFilter::Linear => FilterMode::Linear,
        SpriteFilter::Nearest => FilterMode::Nearest,
    };
    let alpha_mode = if common.premultiplied {
        AlphaMode::Premultiplied
    } else {
        AlphaMode::Straight
    };
    let atlas = StoredTextureAtlas {
        texture: texture_id,
        width,
        height,
        key: String::new(),
        sprites: atlas_entries,
        filter_mode,
        alpha_mode,
    };
    let atlas_bytes = encode_stored(&atlas).map_err(|err| {
        acacia_asset::AssetRegistryError::Import(format!("failed to serialize atlas: {err}"))
    })?;
    let atlas_path = cache_path_for_subasset(ctx, atlas_subasset_id, "acaciadata");
    if let Some(parent) = Path::new(&atlas_path).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&atlas_path, &atlas_bytes)?;
    outputs.push(ImportOutput {
        asset_id: atlas_subasset_id,
        subasset: Some(atlas_fragment.to_string()),
        type_name: "acacia.render2d.textureatlas".to_string(),
        output_path: atlas_path,
        dependencies: vec![texture_id],
    });

    Ok(outputs)
}

/// Compose the canonical subasset fragment a sprite uses
/// (`sprite/<basis>.acaciadata`).
pub fn sprite_fragment(basis: &str) -> String {
    format!("sprite/{basis}.acaciadata")
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render2d::rect2::Rect2;
    use glam::Vec2;

    #[test]
    fn emitter_uses_the_explicit_atlas_fragment() {
        let temp = tempfile::tempdir().expect("create cache directory");
        let texture_id = AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/sprites/hero.png").unwrap();
        let source_path = temp.path().join("sprites/hero.png");
        let analyze_request = acacia_asset::ImportAnalyzeRequest::new(
            texture_id,
            source_key.clone(),
            source_path.to_string_lossy(),
            temp.path().to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            [(source_key, texture_id)].into_iter().collect(),
        )
        .unwrap();
        let action = acacia_asset::ImportActionIdentity::new(
            acacia_asset::ImportPrimaryInput::new(
                analyze_request.asset_id(),
                analyze_request.source_key().clone(),
                acacia_asset::hash_bytes(b"test sprite"),
            )
            .unwrap(),
            Vec::new(),
            Vec::new(),
            analyze_request.settings().clone(),
            analyze_request.target().clone(),
            acacia_asset::ImporterActionIdentity::new(
                "sprite-test",
                "test",
                "test",
                "acacia-import-support",
                "acacia-test-engine",
                acacia_asset::ImporterImplementation::BuiltIn,
            )
            .unwrap(),
        )
        .unwrap();
        let ctx = ImportExecuteRequest::new(
            action,
            analyze_request.source_path(),
            temp.path().to_string_lossy(),
            analyze_request.asset_root(),
        )
        .unwrap();
        let emissions = [SpriteEmission {
            id_basis: "idle/0".to_string(),
            name: "idle/0".to_string(),
            rect: Rect2::new(Vec2::ZERO, Vec2::new(16.0, 16.0)),
            trim_rect: None,
            pivot: Vec2::new(0.5, 0.5),
            border: None,
            mesh: None,
            physics: None,
        }];
        let common = StoredSpriteCommon {
            pixels_per_unit: 100.0,
            color_space: ColorSpace::Srgb,
            premultiplied: true,
            filter: SpriteFilter::Nearest,
            wrap: SpriteWrap::Clamp,
            normal_map: None,
        };

        let error = emit_sprite_outputs(
            &ctx,
            texture_id,
            "atlas/page_0",
            16,
            16,
            &emissions,
            &common,
        )
        .expect_err("extensionless atlas fragment must be rejected");
        assert!(error.to_string().contains("must end in .acaciadata"));

        let outputs = emit_sprite_outputs(
            &ctx,
            texture_id,
            "atlas/page_0.acaciadata",
            16,
            16,
            &emissions,
            &common,
        )
        .expect("emit sprite assets");

        let atlas_id = ctx.subasset_id("atlas/page_0.acaciadata").unwrap();
        assert_eq!(outputs.len(), 2);
        assert_eq!(
            outputs[0].subasset.as_deref(),
            Some("sprite/idle/0.acaciadata")
        );
        assert_eq!(outputs[0].dependencies, vec![atlas_id]);
        assert_eq!(outputs[1].asset_id, atlas_id);
        assert_eq!(
            outputs[1].subasset.as_deref(),
            Some("atlas/page_0.acaciadata")
        );
        assert!(outputs
            .iter()
            .all(|output| Path::new(&output.output_path).is_file()));
        let atlas_bytes = fs::read(&outputs[1].output_path).expect("read atlas");
        let stored: StoredTextureAtlas = acacia_binary::from_value(
            acacia_binary::binary_value::decode(&atlas_bytes).expect("decode atlas"),
        )
        .expect("deserialize atlas");
        assert_eq!(stored.filter_mode, FilterMode::Nearest);
        assert_eq!(stored.alpha_mode, AlphaMode::Premultiplied);
    }
}
