//! The glTF [`Importer`]: a thin frontend over the shared model IR.
//!
//! `import` decodes the request's validated catalog settings, resolves them
//! against the project, parses the source with the `gltf` crate while keeping
//! raw-encoded image bytes intact, translates the document into a
//! [`ModelDocument`](acacia_model_import::ModelDocument) via [`crate::frontend`],
//! and hands it to the shared [`emit_model`] emitter. All asset-shaping logic
//! lives in the shared crate; all glTF-specific decisions live in
//! [`crate::frontend`]. The same emitter backs the FBX importer, so both formats
//! produce identical asset structures.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::frontend;
use crate::local_inputs::{load_gltf_inputs, resolve_gltf_dependencies};
use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};
use acacia_model_import::{
    decode_model_import_settings, emit_model, ModelImportCapabilities, ModelSourceDependency,
    PassthroughEncoder, ResolvedModelImportSettings, TextureEncoder,
};

/// Typed-payload algorithms distinguish the asset shape emitted with animation.
pub const GLTF_IMPORTER_STATIC_ALGORITHM: &str = "typed-payload-static";
pub const GLTF_IMPORTER_ANIMATED_ALGORITHM: &str = "typed-payload-acaciadata-animation";

#[must_use]
pub const fn model_import_capabilities(animation_enabled: bool) -> ModelImportCapabilities {
    ModelImportCapabilities::gltf(
        animation_enabled && cfg!(feature = "animation"),
        cfg!(feature = "mesh"),
    )
}

/// Imports `.gltf` and `.glb` models (glTF 2.0, text and binary) into the
/// Acacia asset set.
pub struct GltfImporter;

impl GltfImporter {
    /// Import the glTF/GLB at `ctx.source_path()`, encoding embedded textures
    /// through `texture_encoder`. The [`Importer`] impl defaults to
    /// [`PassthroughEncoder`] (embedded bytes written verbatim); the asset
    /// pipeline injects an ATEX encoder so embedded textures are compressed
    /// like standalone image files.
    pub fn import_with_encoder(
        &self,
        ctx: &ImportExecuteRequest,
        texture_encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder_and_animation(ctx, texture_encoder, cfg!(feature = "animation"))
    }

    pub fn import_with_encoder_and_animation(
        &self,
        ctx: &ImportExecuteRequest,
        texture_encoder: &dyn TextureEncoder,
        animation_enabled: bool,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = PathBuf::from(ctx.source_path());
        let capabilities = model_import_capabilities(animation_enabled);
        let raw = decode_model_import_settings(ctx.settings(), capabilities)?;
        let resolved = ResolvedModelImportSettings::resolve(&raw, ctx)?;

        let loaded = load_gltf_inputs(&source, Path::new(ctx.asset_root()))?;
        let doc =
            frontend::build_document(&loaded.document, &loaded.buffers, &loaded.images, &resolved)?;

        // A hard error is reserved for the case where the only geometry is
        // behind a mesh-compression extension the pipeline requires but cannot
        // decode -- otherwise unsupported primitives are diagnosed and skipped.
        if doc.meshes.is_empty()
            && loaded.document.meshes().count() > 0
            && requires_unsupported_compression(&loaded.document)
        {
            return Err(AssetRegistryError::Import(
                "glTF requires a mesh-compression extension (Draco or meshopt) that Acacia \
                 cannot decode, and no uncompressed geometry is available"
                    .to_string(),
            ));
        }

        emit_model(ctx, &doc, &raw, texture_encoder)
    }
}

impl Importer for GltfImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "gltf",
            if cfg!(feature = "animation") {
                GLTF_IMPORTER_ANIMATED_ALGORITHM
            } else {
                GLTF_IMPORTER_STATIC_ALGORITHM
            },
            "acacia-import-gltf",
            ["gltf", "glb"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(model_import_capabilities(true))
    }

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        decode_model_import_settings(&request.settings, model_import_capabilities(true))?;
        Ok(())
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        self.analyze_with_animation(request, true)
    }
}

impl GltfImporter {
    pub fn analyze_with_animation(
        &self,
        request: &ImportAnalyzeRequest,
        animation_enabled: bool,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let settings = decode_model_import_settings(
            request.settings(),
            model_import_capabilities(animation_enabled),
        )?;
        let source = Path::new(request.source_path());
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(model_input_files(source, Path::new(request.asset_root()))?)?
            .with_resolved_asset_references(request, settings.asset_references())?)
    }
}

/// Every external file a glTF import depends on, resolved to filesystem paths:
/// each external buffer URI and each external image URI. Data URIs name no
/// local file. Unsupported URI schemes and missing local files are rejected.
/// Shared by
/// [`GltfImporter::import_with_encoder`] and [`GltfImporter::analyze`]
/// so the registered input set never drifts from what the import reads.
///
pub fn model_input_files(
    source: &Path,
    asset_root: &Path,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    Ok(model_dependencies(source, asset_root)?
        .into_iter()
        .map(|dependency| dependency.source_path().to_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

pub fn model_dependencies(
    source: &Path,
    asset_root: &Path,
) -> Result<Vec<ModelSourceDependency>, AssetRegistryError> {
    resolve_gltf_dependencies(source, asset_root)
}

fn requires_unsupported_compression(document: &gltf::Document) -> bool {
    document
        .extensions_required()
        .any(|ext| ext == "KHR_draco_mesh_compression" || ext == "EXT_meshopt_compression")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn analyze_request(source: &Path, asset_root: &Path) -> ImportAnalyzeRequest {
        let source = source.canonicalize().unwrap();
        let asset_root = asset_root.canonicalize().unwrap();
        let asset_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/test.gltf").unwrap();
        ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            source.to_string_lossy(),
            asset_root.to_string_lossy(),
            acacia_model_import::model_import_settings_schema(model_import_capabilities(true))
                .defaults(),
            acacia_asset::ImportTarget::default(),
            [(source_key, asset_id)].into_iter().collect(),
        )
        .unwrap()
    }

    #[test]
    fn extensions_are_ordered_gltf_then_glb() {
        assert_eq!(GltfImporter.metadata().extensions, &["gltf", "glb"]);
    }

    /// A `.gltf` naming an external `.bin` buffer and an external image reports
    /// both as filesystem inputs, while a data-URI image contributes no external
    /// file (its bytes live in the source and are covered by the source hash).
    #[test]
    fn model_input_files_lists_external_buffer_and_image_not_data_uri() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gltf = dir.path().join("scene.gltf");
        fs::create_dir(dir.path().join("textures")).expect("create textures");
        fs::write(dir.path().join("geometry.bin"), [0, 0, 0, 0]).expect("write buffer");
        fs::write(dir.path().join("textures/color.png"), [1, 2, 3]).expect("write image");
        let json = r#"{
            "asset": {"version": "2.0"},
            "buffers": [{"uri": "geometry.bin", "byteLength": 4}],
            "images": [
                {"uri": "textures/color.png"},
                {"uri": "data:image/png;base64,AQID"}
            ]
        }"#;
        fs::write(&gltf, json).expect("write gltf");

        let asset_root = dir.path().canonicalize().unwrap();
        let inputs = model_input_files(&gltf, &asset_root).unwrap();
        assert!(
            inputs.contains(&fs::canonicalize(dir.path().join("geometry.bin")).unwrap()),
            "external buffer must be listed: {inputs:?}"
        );
        assert!(
            inputs.contains(&fs::canonicalize(dir.path().join("textures/color.png")).unwrap()),
            "external image must be listed: {inputs:?}"
        );
        assert!(
            !inputs.iter().any(|p| p.to_string_lossy().contains("data:")),
            "data-URI image must not be listed as a file: {inputs:?}"
        );
    }

    #[test]
    fn analysis_does_not_decode_embedded_data_uris() {
        let dir = tempfile::tempdir().expect("tempdir");
        let asset_root = dir.path().canonicalize().unwrap();
        let gltf = asset_root.join("scene.gltf");
        fs::write(
            &gltf,
            r#"{
                "asset":{"version":"2.0"},
                "buffers":[
                    {"uri":"data:application/octet-stream;base64,not-valid-base64","byteLength":4}
                ]
            }"#,
        )
        .expect("write gltf");

        let analysis = GltfImporter
            .analyze(&analyze_request(&gltf, &asset_root))
            .expect("embedded bytes are not external analysis inputs");
        assert!(analysis.source_inputs().is_empty());
    }

    #[test]
    fn analysis_rejects_missing_external_inputs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gltf = dir.path().join("scene.gltf");
        fs::write(
            &gltf,
            r#"{"asset": {"version": "2.0"}, "buffers": [{"uri": "missing.bin", "byteLength": 4}]}"#,
        )
        .expect("write gltf");

        let error = GltfImporter
            .analyze(&analyze_request(&gltf, dir.path()))
            .unwrap_err();
        assert!(error.to_string().contains("missing.bin"));
    }

    #[test]
    fn analysis_rejects_unsupported_uri_schemes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gltf = dir.path().join("scene.gltf");
        fs::write(
            &gltf,
            r#"{"asset": {"version": "2.0"}, "buffers": [{"uri": "https://example.com/data.bin", "byteLength": 4}]}"#,
        )
        .expect("write gltf");

        let error = GltfImporter
            .analyze(&analyze_request(&gltf, dir.path()))
            .unwrap_err();
        assert!(error.to_string().contains("unsupported"));
    }

    #[test]
    fn analysis_rejects_external_inputs_outside_asset_root_before_loading() {
        let project = tempfile::tempdir().expect("tempdir");
        let project_root = project.path().canonicalize().unwrap();
        let asset_root = project_root.join("assets");
        fs::create_dir(&asset_root).expect("create assets");
        let outside = project_root.join("outside.bin");
        fs::write(&outside, [1, 2, 3, 4]).expect("write outside buffer");
        let gltf = asset_root.join("scene.gltf");
        fs::write(
            &gltf,
            r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"../outside.bin","byteLength":4}]}"#,
        )
        .expect("write gltf");

        let error = GltfImporter
            .analyze(&analyze_request(&gltf, &asset_root))
            .expect_err("outside-root buffer must be rejected");
        assert!(error.to_string().contains("outside model asset root"));
    }

    #[test]
    fn analysis_rejects_nonregular_external_inputs_before_loading() {
        let project = tempfile::tempdir().expect("tempdir");
        let asset_root = project.path().canonicalize().unwrap();
        let directory = asset_root.join("buffer.bin");
        fs::create_dir(&directory).expect("create nonregular buffer");
        let gltf = asset_root.join("scene.gltf");
        fs::write(
            &gltf,
            r#"{"asset":{"version":"2.0"},"buffers":[{"uri":"buffer.bin","byteLength":4}]}"#,
        )
        .expect("write gltf");

        let error = GltfImporter
            .analyze(&analyze_request(&gltf, &asset_root))
            .expect_err("nonregular buffer must be rejected");
        assert!(error.to_string().contains("must be a regular file"));
    }

    fn settings_with_texture_reference(reference: &str) -> acacia_asset::ImporterSettings {
        let mut values =
            acacia_model_import::model_import_settings_schema(model_import_capabilities(true))
                .defaults()
                .values()
                .clone();
        values.insert(
            "textures".to_owned(),
            acacia_asset::ImporterSettingValue::Table(
                [(
                    "albedo.png".to_owned(),
                    acacia_asset::ImporterSettingValue::String(reference.to_owned()),
                )]
                .into_iter()
                .collect(),
            ),
        );
        acacia_asset::ImporterSettings::new(values).unwrap()
    }

    #[test]
    fn analysis_declares_model_registry_texture_references() {
        let source_dir = tempfile::tempdir().unwrap();
        let asset_root = source_dir.path().canonicalize().unwrap();
        let source = asset_root.join("model.gltf");
        fs::write(&source, r#"{"asset":{"version":"2.0"}}"#).unwrap();
        let source_id = acacia_core::AssetId::new();
        let texture_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
        let texture_key = acacia_asset::AssetKey::project("assets/albedo.png").unwrap();
        let reference = texture_key.as_str().to_owned();
        let request = ImportAnalyzeRequest::new(
            source_id,
            source_key.clone(),
            source.to_string_lossy(),
            asset_root.to_string_lossy(),
            settings_with_texture_reference(&reference),
            acacia_asset::ImportTarget::default(),
            [(source_key, source_id), (texture_key, texture_id)]
                .into_iter()
                .collect(),
        )
        .unwrap();

        let analysis = GltfImporter.analyze(&request).unwrap();
        analysis.validate_for(&request).unwrap();
        assert_eq!(
            analysis.resolved_asset_references().get(&reference),
            Some(&texture_id)
        );
        assert_eq!(analysis.asset_dependencies(), &[texture_id]);

        let execute = acacia_import_test_support::test_execute_request(
            &GltfImporter,
            &request,
            &analysis,
            Path::new("/tmp"),
        );
        assert_eq!(
            execute.resolve_asset_reference(&reference),
            Some(texture_id)
        );
        assert_eq!(
            execute.resolve_asset_reference("project://assets/undeclared.png"),
            None
        );
    }

    #[test]
    fn analysis_rejects_unknown_model_registry_texture_references() {
        let source_dir = tempfile::tempdir().unwrap();
        let asset_root = source_dir.path().canonicalize().unwrap();
        let source = asset_root.join("model.gltf");
        fs::write(&source, r#"{"asset":{"version":"2.0"}}"#).unwrap();
        let source_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
        let reference = "project://assets/missing.png";
        let request = ImportAnalyzeRequest::new(
            source_id,
            source_key.clone(),
            source.to_string_lossy(),
            asset_root.to_string_lossy(),
            settings_with_texture_reference(reference),
            acacia_asset::ImportTarget::default(),
            [(source_key, source_id)].into_iter().collect(),
        )
        .unwrap();

        let error = GltfImporter.analyze(&request).unwrap_err();
        assert!(error.to_string().contains(reference));
    }
}
