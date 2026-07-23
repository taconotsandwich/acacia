use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};

/// Importer for FBX files.
///
/// Delegates to [`acacia_fbx::FbxImporter`], which extracts meshes, skeletons,
/// skins, animation clips, and materials into typed import outputs. An
/// [`AtexTextureEncoder`](crate::atex_texture_encoder::AtexTextureEncoder) is
/// injected so embedded textures are compressed through the same ATEX pipeline
/// standalone image files get, keyed to the exact import target.
#[derive(Debug, Clone, Copy)]
pub struct FbxImporter {
    animation_enabled: bool,
}

impl FbxImporter {
    pub const fn new(animation_enabled: bool) -> Self {
        Self { animation_enabled }
    }

    const fn capabilities(&self) -> acacia_model_import::ModelImportCapabilities {
        acacia_fbx::model_import_capabilities(
            self.animation_enabled && cfg!(feature = "acacia-animation"),
        )
    }
}

impl Default for FbxImporter {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Importer for FbxImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "fbx",
            if self.animation_enabled && cfg!(feature = "acacia-animation") {
                acacia_fbx::FBX_IMPORTER_ANIMATED_V1
            } else {
                acacia_fbx::FBX_IMPORTER_STATIC_V1
            },
            "acacia-import-fbx",
            ["fbx"],
            ImportStage::Aggregate,
        )
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let encoder = crate::atex_texture_encoder::AtexTextureEncoder::from_target(&ctx.target());
        acacia_fbx::FbxImporter.import_with_encoder_and_animation(
            ctx,
            &encoder,
            self.animation_enabled,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(self.capabilities())
    }

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        acacia_model_import::decode_model_import_settings(&request.settings, self.capabilities())?;
        Ok(())
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(acacia_fbx::FbxImporter
            .analyze_with_animation(
                request,
                self.animation_enabled && cfg!(feature = "acacia-animation"),
            )?
            .with_identity_salt(self.metadata().algorithm_version)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImporterRegistry;
    use acacia_asset::hash_file;
    use acacia_core::AssetId;
    use acacia_loader::{AssetLoader, AssetServer, HandleState, LoadContext};
    use std::fs;
    use std::path::Path;

    fn make_temp_dir(name: &str) -> std::path::PathBuf {
        let id = AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-fbx-import-{name}-{id}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    // A single-triangle ASCII FBX 7.4 source. ufbx surfaces this as one mesh
    // node (Geometry 100 attached to the "Triangle" Model 200), which the shared
    // model IR emits to the canonical mesh cache. The three control points carry
    // distinct positions, so the emitter's per-corner dedup keeps three vertices
    // with indices 0,1,2. `AdjustTransforms` leaves geometry in object space, so
    // the vertex positions round-trip unchanged. Replaces the older hand-rolled
    // binary fixture, which ufbx parsed to an empty document.
    const TRIANGLE_FBX: &str = r#"; FBX 7.4.0 project file
; Hand-authored ASCII fixture: a single-triangle mesh.
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",1
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",2
		P: "FrontAxisSign", "int", "Integer", "",1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}

Objects:  {
	Geometry: 100, "Geometry::Triangle", "Mesh" {
		Vertices: *9 {
			a: 0,0,0, 1,0,0, 0,1,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
	}
	Model: 200, "Model::Triangle", "Mesh" {
		Version: 232
	}
}

Connections:  {
	C: "OO",100,200
	C: "OO",200,0
}
"#;

    #[test]
    fn import_pipeline_imports_fbx_to_canonical_mesh_cache() {
        let asset_dir = make_temp_dir("assets");
        let cache_dir = make_temp_dir("cache");
        let models_dir = asset_dir.join("models");
        fs::create_dir_all(&models_dir).expect("create models dir");
        let source = models_dir.join("triangle.fbx");
        fs::write(&source, TRIANGLE_FBX).expect("write fbx");

        let registry = ImporterRegistry::with_defaults();
        let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
        let asset_id = pipeline.import_file(&source).expect("import fbx").asset_id;

        let target_key = pipeline.target().cache_key();
        let cache_path = cache_dir.join(&target_key).join(format!("{asset_id}.bin"));
        assert!(
            cache_path.exists(),
            "FBX import must write canonical cache file at {}",
            cache_path.display()
        );
        let manifest_output = pipeline
            .manifest()
            .output_for_profile(asset_id, &target_key)
            .expect("manifest output should be recorded");
        assert_eq!(
            manifest_output.output_hash,
            hash_file(&cache_path).expect("hash cached file")
        );
        assert!(manifest_output.dependencies.is_empty());

        let bytes = fs::read(&cache_path).expect("read cached mesh");
        let mut load_ctx = LoadContext::new(asset_id);
        let mesh = acacia_mesh::MeshLoader
            .load(&bytes, &mut load_ctx)
            .expect("cached FBX mesh should load");
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
        assert_eq!(mesh.positions[0], [0.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[1], [1.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[2], [0.0, 1.0, 0.0]);

        let mut server = AssetServer::new();
        server.register_loader(acacia_mesh::MeshLoader);
        let handle = server.load_from_bytes::<acacia_mesh::Mesh>(asset_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);
        let loaded_mesh = handle.get().expect("runtime mesh should be loaded");
        assert_eq!(loaded_mesh.vertex_count(), 3);

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn direct_import_reports_bin_output_path() {
        let asset_dir = make_temp_dir("direct-assets");
        let cache_dir = make_temp_dir("direct-cache");
        let source = asset_dir.join("triangle.fbx");
        fs::write(&source, TRIANGLE_FBX).expect("write fbx");

        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            FbxImporter::default().settings_schema().defaults(),
        );
        let result = FbxImporter::default().execute(&ctx).expect("import fbx");
        assert!(Path::new(&result.outputs[0].output_path).exists());
        assert!(result.outputs[0].output_path.ends_with(".bin"));

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn disabled_animation_package_suppresses_animation_outputs() {
        let cache_dir = make_temp_dir("static-cache");
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-fbx/tests/fixtures/skinned.fbx");
        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            FbxImporter::new(false).settings_schema().defaults(),
        );

        let result = FbxImporter::new(false)
            .execute(&ctx)
            .expect("import static FBX through animation-capable binary");

        assert_eq!(
            FbxImporter::new(false).metadata().algorithm_version,
            acacia_fbx::FBX_IMPORTER_STATIC_V1
        );
        #[cfg(feature = "acacia-animation")]
        assert_eq!(
            FbxImporter::new(true).metadata().algorithm_version,
            acacia_fbx::FBX_IMPORTER_ANIMATED_V1
        );

        assert!(result.outputs.iter().all(|output| !matches!(
            output.type_name.as_str(),
            "Skeleton" | "Skin" | "AnimationClip3D" | "AnimationGraph" | "MorphTargetData"
        )));

        fs::remove_dir_all(&cache_dir).ok();
    }
}
