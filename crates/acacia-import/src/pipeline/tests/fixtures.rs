use super::*;
use acacia_asset::{
    project_import_cache_dir, AssetRegistryError, ImportAnalysis,
    ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, ImportStage,
    Importer, ImporterMetadata,
};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn make_temp_dir() -> PathBuf {
    let id = acacia_core::AssetId::new();
    let dir = std::env::temp_dir()
        .join(format!("acacia-test-{}", id))
        .join("assets");
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn default_target_cache_key() -> String {
    acacia_asset::ImportTarget::default().cache_key()
}

macro_rules! empty_settings_schema {
    () => {
        fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
            acacia_asset::ImporterSettingsSchema::empty()
        }

        fn analyze(
            &self,
            _request: &ImportAnalyzeRequest,
        ) -> Result<ImportAnalysis, AssetRegistryError> {
            Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
        }
    };
}

struct MultiOutputImporter;

impl Importer for MultiOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-multi-output", &["multi"])
    }

    empty_settings_schema!();

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let primary_bytes = b"primary mesh bytes";
        let primary_path = ctx.output_path(ctx.asset_id());
        // Ensure parent dir exists for subasset writes through ctx.cache_path.
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, primary_bytes)?;

        let fragment = "material/0.acaciadata";
        let material_id = ctx.subasset_id(fragment)?;
        let material_bytes = b"type = \"acacia.material.unlit\"\nbase_color = [1.0, 1.0, 1.0, 1.0]";
        let material_path = ctx.output_path(material_id);
        fs::write(&material_path, material_bytes)?;

        Ok(ImportResult {
            outputs: vec![
                acacia_asset::ImportOutput {
                    asset_id: ctx.asset_id(),
                    subasset: None,
                    type_name: "Mesh".to_string(),
                    output_path: primary_path,
                    dependencies: Vec::new(),
                },
                acacia_asset::ImportOutput {
                    asset_id: material_id,
                    subasset: Some(fragment.to_string()),
                    type_name: "Material".to_string(),
                    output_path: material_path,
                    dependencies: vec![ctx.asset_id()],
                },
            ],
        })
    }
}
struct ShrinkingOutputImporter;

impl Importer for ShrinkingOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-shrinking-output", &["shrink"])
    }

    empty_settings_schema!();

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let mode = fs::read_to_string(&ctx.source_path())?;
        let primary_bytes = mode.as_bytes();
        let primary_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, primary_bytes)?;

        let mut outputs = vec![acacia_asset::ImportOutput {
            asset_id: ctx.asset_id(),
            subasset: None,
            type_name: "Parent".to_string(),
            output_path: primary_path.clone(),
            dependencies: Vec::new(),
        }];

        if mode == "with-child" {
            let fragment = "child/0.tex";
            let child_id = ctx.subasset_id(fragment)?;
            let child_path = PathBuf::from(ctx.output_path(child_id)).with_extension("tex");
            fs::write(&child_path, b"child")?;
            outputs.push(acacia_asset::ImportOutput {
                asset_id: child_id,
                subasset: Some(fragment.to_string()),
                type_name: "Texture".to_string(),
                output_path: child_path.to_string_lossy().to_string(),
                dependencies: vec![ctx.asset_id()],
            });
        } else if mode == "invalid" {
            let fragment = "broken/0.tex";
            let broken_id = ctx.subasset_id(fragment)?;
            let missing_path = PathBuf::from(ctx.output_path(broken_id)).with_extension("tex");
            outputs.push(acacia_asset::ImportOutput {
                asset_id: broken_id,
                subasset: Some(fragment.to_string()),
                type_name: "Texture".to_string(),
                output_path: missing_path.to_string_lossy().to_string(),
                dependencies: vec![ctx.asset_id()],
            });
        }

        Ok(ImportResult { outputs })
    }
}

struct StubTextureImporter;

impl Importer for StubTextureImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-stub-texture", &["png"])
    }

    empty_settings_schema!();

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let bytes = b"texture bytes";
        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "Texture",
            output_path,
            Vec::new(),
        ))
    }
}

struct ConflictingTextImporter;

impl Importer for ConflictingTextImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("conflicting-text", &["TXT"])
    }

    empty_settings_schema!();

    fn execute(&self, _ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        panic!("registration collision test never executes this importer")
    }
}

struct PathDependentImporter;

impl Importer for PathDependentImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-path-dependent", &["dep"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_resolved_asset_references(
                request,
                ["project://assets/textures/albedo.png"],
            )?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let dependency = ctx
            .resolve_asset_reference("project://assets/textures/albedo.png")
            .ok_or_else(|| {
                AssetRegistryError::Import("expected texture path to resolve".to_string())
            })?;
        let bytes = b"dependent bytes";
        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "DependentAsset",
            output_path,
            vec![dependency],
        ))
    }
}

/// Importer that declares one sibling file through analysis and
/// records it in `ImportExecuteRequest.fingerprint_inputs`. Used to verify the
/// composite-fingerprint logic.
struct SidecarAwareImporter;

impl Importer for SidecarAwareImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-sidecar-aware", &["sidecared"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let sidecar =
            Path::new(request.source_path()).with_extension("sidecared.sidecar");
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_fingerprint_inputs(vec![sidecar.clone()])?
            .with_claimed_sources(vec![sidecar])?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let bytes = std::fs::read(&ctx.source_path())?;
        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &bytes)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "BinaryAsset",
            output_path,
            Vec::new(),
        ))
    }
}

struct FailingAfterWriteImporter;

impl Importer for FailingAfterWriteImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("failing-after-write", &["fail"])
    }

    empty_settings_schema!();

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let output_path = ctx.output_path(ctx.asset_id());
        fs::write(output_path, b"partial").expect("write partial output");
        Err(AssetRegistryError::Import("forced failure".to_string()))
    }
}

struct CrossTargetOutputImporter;

impl Importer for CrossTargetOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-cross-target-output", &["crosstarget"])
    }

    empty_settings_schema!();

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let output_path = PathBuf::from(ctx.output_dir())
            .parent()
            .expect("staging directory has a parent")
            .join("other-target/artifact.bin");
        std::fs::create_dir_all(output_path.parent().unwrap())?;
        std::fs::write(&output_path, b"wrong target")?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "BinaryAsset",
            output_path.to_string_lossy(),
            Vec::new(),
        ))
    }
}

fn test_importer_metadata(
    id: &'static str,
    extensions: &'static [&'static str],
) -> ImporterMetadata {
    ImporterMetadata::new(
        id,
        "v1",
        "acacia-core",
        extensions.iter().copied(),
        ImportStage::Source,
    )
}

struct HandoverImporter {
    id: &'static str,
    identity_salt: &'static str,
    payload: &'static [u8],
}

impl Importer for HandoverImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            self.id,
            "same-algorithm",
            "acacia-core",
            ["handover"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.identity_salt)?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let output_path = ctx.output_path(ctx.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, self.payload)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "BinaryAsset",
            output_path,
            Vec::new(),
        ))
    }
}

struct ExtensionSwitchingImporter;

impl Importer for ExtensionSwitchingImporter {
    fn metadata(&self) -> ImporterMetadata {
        test_importer_metadata("test-extension-switching", &["switch"])
    }

    empty_settings_schema!();

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let extension = fs::read_to_string(&ctx.source_path())?;
        let extension = extension.trim();
        if !matches!(extension, "bin" | "tex") {
            return Err(AssetRegistryError::Import(format!(
                "unsupported test output extension: {extension}"
            )));
        }
        let payload = format!("artifact:{extension}");
        let output_path = PathBuf::from(ctx.output_path(ctx.asset_id())).with_extension(extension);
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, payload.as_bytes())?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "SwitchingAsset",
            output_path.to_string_lossy().to_string(),
            Vec::new(),
        ))
    }
}
