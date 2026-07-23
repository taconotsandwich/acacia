use std::fs;
use std::path::Path;

use acacia_asset::{
    hash_file, AssetRegistryError, ImportContext, ImportResult, ImportStage, Importer,
    ImporterMetadata,
};

/// Imports pre-encoded Acacia mesh (`.mesh`, ACM binary) source files.
///
/// Editor-authored primitive meshes are written straight to disk in the ACM
/// runtime format (via `acacia_mesh::encode_mesh`), so this importer simply
/// copies the bytes into the asset cache and types the asset as `Mesh` — the
/// same type the glTF importer emits — making procedurally-created primitives
/// loadable through the normal asset pipeline without a model authoring tool.
pub struct MeshImporter;

impl Importer for MeshImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "mesh",
            "v1",
            "acacia-render3d",
            ["mesh"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        // `ctx.cache_path` carries the exact-target subdirectory.
        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;
        let output_hash = hash_file(&output_path)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "Mesh".to_string(),
            output_path.to_string_lossy().to_string(),
            output_hash,
            std::mem::take(&mut ctx.dependencies),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[test]
    fn mesh_importer_copies_bytes_typed_as_mesh() {
        let dir = std::env::temp_dir().join(format!("acacia-mesh-imp-{}", std::process::id()));
        let cache = dir.join("cache");
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("cube.mesh");
        let bytes = b"ACM1-fake-mesh-bytes".to_vec();
        fs::write(&source, &bytes).unwrap();

        let asset_id = AssetId::new();
        let mut ctx = ImportContext::new(
            asset_id,
            source.to_string_lossy().to_string(),
            cache.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = MeshImporter.import(&mut ctx).expect("import");
        assert_eq!(result.outputs[0].type_name, "Mesh");
        assert_eq!(fs::read(&result.outputs[0].output_path).unwrap(), bytes);

        fs::remove_dir_all(&dir).ok();
    }
}
