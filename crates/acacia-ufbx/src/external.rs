use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_model_import::canonical_model_texture_reference;

use crate::{ExternalTexture, ExternalTextures, resolve_relative};

/// An external image file referenced by a ufbx scene.
pub struct ExternalTextureSource {
    pub element_id: u32,
    pub reference: String,
    pub path: PathBuf,
}

/// Load a scene buffer through ufbx using the engine's normalization options.
///
/// `target_axes` is right-handed Y-up (right = +X, up = +Y, front = +Z), which
/// matches the engine's node-forward = local +Z convention. `AdjustTransforms`
/// bakes the axis/unit conversion into node transforms and leaves geometry in
/// its original object space; `HelperNodes` resolves non-trivial geometry
/// transforms into explicit child nodes; missing normals are generated so every
/// mesh has a shading normal.
pub fn load_scene(
    bytes: &[u8],
    scale: f32,
    filename: Option<&Path>,
    obj_mtl_data: Option<Vec<u8>>,
    format_label: &str,
) -> Result<ufbx::SceneRoot, AssetRegistryError> {
    let mut opts = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0 / scale as f64,
        space_conversion: ufbx::SpaceConversion::AdjustTransforms,
        geometry_transform_handling: ufbx::GeometryTransformHandling::HelperNodes,
        generate_missing_normals: true,
        ..Default::default()
    };
    if let Some(path) = filename {
        opts.filename = path.to_string_lossy().into_owned().into();
    }
    if let Some(mtl_data) = obj_mtl_data
        && !mtl_data.is_empty()
    {
        opts.obj_mtl_data = mtl_data.into();
    }
    ufbx::load_memory(bytes, opts)
        .map_err(|err| AssetRegistryError::Import(format!("{format_label} parse error: {err:?}")))
}

/// Collect and confine every external (non-embedded) texture file referenced by `scene`.
pub fn resolve_external_texture_sources(
    scene: &ufbx::Scene,
    base: Option<&Path>,
    format_label: &str,
    canonicalize_reference: bool,
    mut confine: impl FnMut(&Path, &str) -> Result<PathBuf, AssetRegistryError>,
) -> Result<Vec<ExternalTextureSource>, AssetRegistryError> {
    let mut sources = Vec::new();
    for texture in &scene.textures {
        if !texture.content.is_empty() {
            continue;
        }
        let reference = external_texture_reference(texture, canonicalize_reference);
        if reference.trim().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{format_label} texture {} has no usable external file reference",
                texture.element.element_id
            )));
        }
        let candidate = resolve_relative(base, &reference).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{format_label} texture reference has no source directory: {reference}"
            ))
        })?;
        let kind = if canonicalize_reference {
            format!("{format_label} texture")
        } else {
            format!("{format_label} texture `{reference}`")
        };
        let path = confine(&candidate, &kind)?;
        sources.push(ExternalTextureSource {
            element_id: texture.element.element_id,
            reference,
            path,
        });
    }
    Ok(sources)
}

/// Read every external texture file collected by [`resolve_external_texture_sources`].
pub fn load_external_texture_files(
    sources: &[ExternalTextureSource],
    format_label: &str,
) -> Result<ExternalTextures, AssetRegistryError> {
    let mut textures = ExternalTextures::new();
    for source in sources {
        let bytes = fs::read(&source.path).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to read {format_label} texture '{}' at '{}': {error}",
                source.reference,
                source.path.display()
            ))
        })?;
        if bytes.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{format_label} texture '{}' at '{}' is empty",
                source.reference,
                source.path.display()
            )));
        }
        let suggested_name = source
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        textures.insert(source.element_id, ExternalTexture { bytes, suggested_name });
    }
    Ok(textures)
}

fn external_texture_reference(texture: &ufbx::Texture, canonicalize_reference: bool) -> String {
    let raw_rel = texture.relative_filename.as_ref();
    let raw = if raw_rel.trim().is_empty() {
        texture.filename.as_ref()
    } else {
        raw_rel
    };
    if canonicalize_reference {
        canonical_model_texture_reference(raw)
    } else {
        raw.to_owned()
    }
}

#[cfg(test)]
#[path = "tests/external/mod.rs"]
mod tests;
