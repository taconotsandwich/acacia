use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportResult, Importer, ImporterMetadata,
};

use super::{
    PACKAGE_CONFLICTING_TEXT, PACKAGE_EXTENSION_SWITCHING, PACKAGE_FAILING_AFTER_WRITE,
    PACKAGE_MULTI_OUTPUT, PACKAGE_PATH_DEPENDENT, PACKAGE_SHRINKING_OUTPUT, PACKAGE_SIDECAR_AWARE,
    PACKAGE_STUB_TEXTURE, source_metadata,
};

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

pub(super) struct MultiOutputImporter;

impl Importer for MultiOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata("test-multi-output", PACKAGE_MULTI_OUTPUT, &["multi"])
    }

    empty_settings_schema!();

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let primary_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, b"primary mesh bytes")?;

        let fragment = "material/0.acaciadata";
        let material_id = request.subasset_id(fragment)?;
        let material_path = request.output_path(material_id);
        fs::write(
            &material_path,
            b"type = \"acacia.material.unlitmaterial\"\nbase_color = [1.0, 1.0, 1.0, 1.0]",
        )?;

        Ok(ImportResult {
            outputs: vec![
                acacia_asset::ImportOutput {
                    asset_id: request.asset_id(),
                    subasset: None,
                    type_name: "acacia.mesh.mesh".to_string(),
                    output_path: primary_path,
                    dependencies: Vec::new(),
                },
                acacia_asset::ImportOutput {
                    asset_id: material_id,
                    subasset: Some(fragment.to_string()),
                    type_name: "Material".to_string(),
                    output_path: material_path,
                    dependencies: vec![request.asset_id()],
                },
            ],
        })
    }
}

pub(super) struct ShrinkingOutputImporter;

impl Importer for ShrinkingOutputImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-shrinking-output",
            PACKAGE_SHRINKING_OUTPUT,
            &["shrink"],
        )
    }

    empty_settings_schema!();

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let mode = fs::read_to_string(request.source_path())?;
        let primary_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&primary_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&primary_path, mode.as_bytes())?;

        let mut outputs = vec![acacia_asset::ImportOutput {
            asset_id: request.asset_id(),
            subasset: None,
            type_name: "Parent".to_string(),
            output_path: primary_path,
            dependencies: Vec::new(),
        }];
        if mode == "with-child" {
            let fragment = "child/0.acaciadata";
            let child_id = request.subasset_id(fragment)?;
            let child_path = request.output_path(child_id);
            fs::write(&child_path, b"child")?;
            outputs.push(acacia_asset::ImportOutput {
                asset_id: child_id,
                subasset: Some(fragment.to_string()),
                type_name: "acacia.image.texture".to_string(),
                output_path: child_path,
                dependencies: vec![request.asset_id()],
            });
        } else if mode == "with-siblings" {
            for fragment in ["a", "b"] {
                let child_id = request.subasset_id(fragment)?;
                let child_path = request.output_path(child_id);
                fs::write(&child_path, fragment.as_bytes())?;
                outputs.push(acacia_asset::ImportOutput {
                    asset_id: child_id,
                    subasset: Some(fragment.to_string()),
                    type_name: "acacia.image.texture".to_string(),
                    output_path: child_path,
                    dependencies: vec![request.asset_id()],
                });
            }
        } else if mode == "invalid" {
            let fragment = "broken/0.acaciadata";
            let broken_id = request.subasset_id(fragment)?;
            let missing_path = request.output_path(broken_id);
            outputs.push(acacia_asset::ImportOutput {
                asset_id: broken_id,
                subasset: Some(fragment.to_string()),
                type_name: "acacia.image.texture".to_string(),
                output_path: missing_path,
                dependencies: vec![request.asset_id()],
            });
        }
        Ok(ImportResult { outputs })
    }
}

pub(super) struct StubTextureImporter;

impl Importer for StubTextureImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-stub-texture",
            PACKAGE_STUB_TEXTURE,
            &["png", "sidecar"],
        )
    }

    empty_settings_schema!();

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, b"texture bytes")?;
        Ok(ImportResult::single(
            request.asset_id(),
            "acacia.image.texture",
            output_path,
            Vec::new(),
        ))
    }
}

pub(super) struct ConflictingTextImporter;

impl Importer for ConflictingTextImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata("conflicting-text", PACKAGE_CONFLICTING_TEXT, &["TXT"])
    }

    empty_settings_schema!();

    fn execute(
        &self,
        _request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        panic!("registration collision fixture must never execute")
    }
}

pub(super) struct PathDependentImporter;

impl Importer for PathDependentImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata("test-path-dependent", PACKAGE_PATH_DEPENDENT, &["dep"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_resolved_asset_references(request, ["project://assets/textures/albedo.png"])?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let dependency = request
            .resolve_asset_reference("project://assets/textures/albedo.png")
            .ok_or_else(|| {
                AssetRegistryError::Import("expected texture path to resolve".to_string())
            })?;
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, b"dependent bytes")?;
        Ok(ImportResult::single(
            request.asset_id(),
            "DependentAsset",
            output_path,
            vec![dependency],
        ))
    }
}

pub(super) struct SidecarAwareImporter;

impl Importer for SidecarAwareImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata("test-sidecar-aware", PACKAGE_SIDECAR_AWARE, &["sidecared"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let sidecar = Path::new(request.source_path()).with_extension("sidecared.sidecar");
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![sidecar.clone()])?
            .with_claimed_sources(vec![sidecar])?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let bytes = fs::read(request.source_path())?;
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "acacia.loader.bytes",
            output_path,
            Vec::new(),
        ))
    }
}

pub(super) struct FailingAfterWriteImporter;

impl Importer for FailingAfterWriteImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "failing-after-write",
            PACKAGE_FAILING_AFTER_WRITE,
            &["fail"],
        )
    }

    empty_settings_schema!();

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        fs::write(request.output_path(request.asset_id()), b"partial")?;
        Err(AssetRegistryError::Import("forced failure".to_string()))
    }
}

pub(super) struct ExtensionSwitchingImporter;

impl Importer for ExtensionSwitchingImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-extension-switching",
            PACKAGE_EXTENSION_SWITCHING,
            &["switch"],
        )
    }

    empty_settings_schema!();

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let extension = fs::read_to_string(request.source_path())?;
        let extension = extension.trim();
        if !matches!(extension, "bin" | "tex") {
            return Err(AssetRegistryError::Import(format!(
                "unsupported test output extension: {extension}"
            )));
        }
        let payload = format!("artifact:{extension}");
        let output_path =
            PathBuf::from(request.output_path(request.asset_id())).with_extension(extension);
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, payload.as_bytes())?;
        Ok(ImportResult::single(
            request.asset_id(),
            "SwitchingAsset",
            output_path.to_string_lossy().to_string(),
            Vec::new(),
        ))
    }
}
