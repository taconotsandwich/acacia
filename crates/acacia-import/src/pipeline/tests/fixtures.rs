use super::*;
use acacia_asset::{
    project_import_cache_dir, AssetRegistryError, ImportContext, ImportResult, Importer,
    PlatformProfile,
};
use std::fs;
use std::path::{Path, PathBuf};

fn make_temp_dir() -> PathBuf {
    let id = acacia_core::AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-test-{}", id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

struct MultiOutputImporter;

impl Importer for MultiOutputImporter {
    fn version(&self) -> &'static str {
        "v1"
    }

    fn extensions(&self) -> &[&str] {
        &["multi"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let primary_bytes = b"primary mesh bytes";
        let primary_path = ctx.cache_path(ctx.asset_id);
        // Ensure parent dir exists for subasset writes through ctx.cache_path.
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, primary_bytes)?;

        let fragment = "material/0.acaciadata";
        let material_id = ctx.subasset_id(fragment);
        let material_bytes = b"type = \"acacia.material.unlit\"\nbase_color = [1.0, 1.0, 1.0, 1.0]";
        let material_path = ctx.cache_path(material_id);
        fs::write(&material_path, material_bytes)?;

        Ok(ImportResult {
            output_path: primary_path.clone(),
            output_hash: acacia_asset::hash_bytes(primary_bytes),
            dependencies: Vec::new(),
            outputs: vec![
                acacia_asset::ImportOutput {
                    asset_id: ctx.asset_id,
                    subasset: None,
                    type_name: "Mesh".to_string(),
                    output_path: primary_path,
                    output_hash: acacia_asset::hash_bytes(primary_bytes),
                    dependencies: Vec::new(),
                },
                acacia_asset::ImportOutput {
                    asset_id: material_id,
                    subasset: Some(fragment.to_string()),
                    type_name: "Material".to_string(),
                    output_path: material_path,
                    output_hash: acacia_asset::hash_bytes(material_bytes),
                    dependencies: vec![ctx.asset_id],
                },
            ],
        })
    }
}

struct ShrinkingOutputImporter;

impl Importer for ShrinkingOutputImporter {
    fn version(&self) -> &'static str {
        "v1"
    }

    fn extensions(&self) -> &[&str] {
        &["shrink"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let mode = fs::read_to_string(&ctx.source_path)?;
        let primary_bytes = mode.as_bytes();
        let primary_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, primary_bytes)?;

        let mut outputs = vec![acacia_asset::ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: "Parent".to_string(),
            output_path: primary_path.clone(),
            output_hash: acacia_asset::hash_bytes(primary_bytes),
            dependencies: Vec::new(),
        }];

        if mode == "with-child" {
            let fragment = "child/0.tex";
            let child_id = ctx.subasset_id(fragment);
            let child_path = PathBuf::from(ctx.cache_path(child_id)).with_extension("tex");
            fs::write(&child_path, b"child")?;
            outputs.push(acacia_asset::ImportOutput {
                asset_id: child_id,
                subasset: Some(fragment.to_string()),
                type_name: "Texture".to_string(),
                output_path: child_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_bytes(b"child"),
                dependencies: vec![ctx.asset_id],
            });
        } else if mode == "invalid" {
            let fragment = "broken/0.tex";
            let broken_id = ctx.subasset_id(fragment);
            let missing_path = PathBuf::from(ctx.cache_path(broken_id)).with_extension("tex");
            outputs.push(acacia_asset::ImportOutput {
                asset_id: broken_id,
                subasset: Some(fragment.to_string()),
                type_name: "Texture".to_string(),
                output_path: missing_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_bytes(b"missing"),
                dependencies: vec![ctx.asset_id],
            });
        }

        Ok(ImportResult {
            output_path: primary_path,
            output_hash: acacia_asset::hash_bytes(primary_bytes),
            dependencies: Vec::new(),
            outputs,
        })
    }
}

struct StubTextureImporter;

impl Importer for StubTextureImporter {
    fn version(&self) -> &'static str {
        "v1"
    }

    fn extensions(&self) -> &[&str] {
        &["png"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let bytes = b"texture bytes";
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "Texture",
            output_path,
            acacia_asset::hash_bytes(bytes),
            Vec::new(),
        ))
    }
}

struct ConflictingTextImporter;

impl Importer for ConflictingTextImporter {
    fn id(&self) -> &'static str {
        "conflicting-text"
    }

    fn version(&self) -> &'static str {
        "v1"
    }

    fn extensions(&self) -> &[&str] {
        &["TXT"]
    }

    fn import(&self, _ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        panic!("registration collision test never executes this importer")
    }
}

struct PathDependentImporter;

impl Importer for PathDependentImporter {
    fn version(&self) -> &'static str {
        "v1"
    }

    fn extensions(&self) -> &[&str] {
        &["dep"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let dependency = ctx
            .resolve_asset_reference("project://assets/textures/albedo.png")
            .ok_or_else(|| {
                AssetRegistryError::Import("expected texture path to resolve".to_string())
            })?;
        let bytes = b"dependent bytes";
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "DependentAsset",
            output_path,
            acacia_asset::hash_bytes(bytes),
            vec![dependency],
        ))
    }
}

/// Importer that declares one sibling file via `input_files_for` and
/// records it in `ImportContext.input_files`. Used to verify the
/// composite-fingerprint logic.
struct SidecarAwareImporter;

impl Importer for SidecarAwareImporter {
    fn version(&self) -> &'static str {
        "v1"
    }

    fn extensions(&self) -> &[&str] {
        &["sidecared"]
    }

    fn input_files_for(&self, source: &Path, _asset_dir: &Path) -> Vec<PathBuf> {
        let sidecar = source.with_extension("sidecared.sidecar");
        if sidecar.exists() {
            vec![sidecar]
        } else {
            Vec::new()
        }
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let bytes = std::fs::read(&ctx.source_path)?;
        let output_path = ctx.cache_path(ctx.asset_id);
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id,
            "BinaryAsset",
            output_path,
            acacia_asset::hash_bytes(&bytes),
            Vec::new(),
        ))
    }
}

struct FailingAfterWriteImporter;

impl Importer for FailingAfterWriteImporter {
    fn id(&self) -> &'static str {
        "failing-after-write"
    }

    fn version(&self) -> &'static str {
        "v1"
    }

    fn extensions(&self) -> &[&str] {
        &["fail"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let output_path = ctx.cache_path(ctx.asset_id);
        fs::write(output_path, b"partial").expect("write partial output");
        Err(AssetRegistryError::Import("forced failure".to_string()))
    }
}
