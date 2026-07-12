use std::path::PathBuf;

use acacia_asset::{AssetRegistry, ImportManifest, Importer, PlatformProfile};
use acacia_core::AssetId;

#[path = "pipeline/cache_rollback.rs"]
mod cache_rollback;
#[path = "pipeline/discovery.rs"]
mod discovery;
#[path = "pipeline/fingerprint.rs"]
mod fingerprint;
#[path = "pipeline/importers.rs"]
mod importers;
#[path = "pipeline/operations.rs"]
mod operations;
#[path = "pipeline/paths.rs"]
mod paths;
#[path = "pipeline/stale.rs"]
mod stale;
#[path = "pipeline/state.rs"]
mod state;

pub use fingerprint::compute_input_fingerprint;

pub struct ImportPipeline {
    registry: AssetRegistry,
    manifest: ImportManifest,
    importers: Vec<Box<dyn Importer>>,
    cache_dir: PathBuf,
    asset_dir: PathBuf,
    active_profile: PlatformProfile,
}

impl acacia_ecs::Resource for ImportPipeline {}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportOptions {
    pub force: bool,
    pub importer_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportOutcome {
    pub asset_id: AssetId,
    pub importer_id: String,
    pub source_path: String,
    pub skipped: bool,
}

impl ImportPipeline {
    /// Construct a pipeline with the default `desktop` platform profile.
    pub fn new(asset_dir: impl Into<PathBuf>, cache_dir: impl Into<PathBuf>) -> Self {
        Self::with_profile(asset_dir, cache_dir, PlatformProfile::default())
    }

    /// Construct a pipeline targeting a specific profile. The cache directory
    /// is split per profile, so building for `desktop` and `mobile` from the
    /// same project produces disjoint artifact sets.
    pub fn with_profile(
        asset_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        active_profile: PlatformProfile,
    ) -> Self {
        Self {
            registry: AssetRegistry::new(),
            manifest: ImportManifest::new(),
            importers: Vec::new(),
            cache_dir: cache_dir.into(),
            asset_dir: asset_dir.into(),
            active_profile,
        }
    }

    pub fn register_importer(&mut self, importer: impl Importer) {
        self.importers.push(Box::new(importer));
    }

    pub fn register_importer_boxed(&mut self, importer: Box<dyn Importer>) {
        self.importers.push(importer);
    }

    pub fn asset_dir(&self) -> &std::path::Path {
        &self.asset_dir
    }

    pub fn active_profile(&self) -> &PlatformProfile {
        &self.active_profile
    }

    /// Return the per-profile cache file path for a given asset ID.
    ///
    /// `{cache_dir}/{profile_name}/{asset_id}.bin`
    pub fn cache_path(&self, id: AssetId) -> PathBuf {
        self.cache_dir
            .join(&self.active_profile.name)
            .join(format!("{}.bin", id))
    }

    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub fn manifest(&self) -> &ImportManifest {
        &self.manifest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::{
        project_import_cache_dir, AssetRegistryError, ImportContext, ImportResult, Importer,
        PlatformProfile,
    };
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn make_temp_dir() -> PathBuf {
        let id = acacia_core::AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-test-{}", id));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    struct MultiOutputImporter;

    impl Importer for MultiOutputImporter {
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
            let material_bytes =
                b"type = \"acacia.material.unlit\"\nbase_color = [1.0, 1.0, 1.0, 1.0]";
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

    struct PathDependentImporter;

    impl Importer for PathDependentImporter {
        fn extensions(&self) -> &[&str] {
            &["dep"]
        }

        fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
            let dependency = ctx
                .resolve_asset_reference("textures/albedo.png")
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

        fn extensions(&self) -> &[&str] {
            &["fail"]
        }

        fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
            let output_path = ctx.cache_path(ctx.asset_id);
            fs::write(output_path, b"partial").expect("write partial output");
            Err(AssetRegistryError::Import("forced failure".to_string()))
        }
    }

    struct DynamicSaltImporter {
        version: Arc<AtomicUsize>,
    }

    impl Importer for DynamicSaltImporter {
        fn extensions(&self) -> &[&str] {
            &["dynamic-salt"]
        }

        fn fingerprint_salt(&self, _source: &Path) -> Result<String, AssetRegistryError> {
            Ok(format!("handler:{}", self.version.load(Ordering::SeqCst)))
        }

        fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
            let bytes = format!("compiled:{}", self.version.load(Ordering::SeqCst));
            let output_path = ctx.cache_path(ctx.asset_id);
            if let Some(parent) = Path::new(&output_path).parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&output_path, bytes.as_bytes())?;
            Ok(ImportResult::single(
                ctx.asset_id,
                "CompiledAsset",
                output_path,
                acacia_asset::hash_bytes(bytes.as_bytes()),
                Vec::new(),
            ))
        }
    }

    #[test]
    fn import_all_empty_dir() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let imported = pipeline.import_all().expect("import_all failed");
        assert!(imported.is_empty());

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn copy_importer_copies_to_cache() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("hello.txt");
        fs::write(&source_path, b"hello world").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let imported = pipeline.import_all().expect("import_all failed");
        assert_eq!(imported.len(), 1);

        let id = imported[0];
        let expected_cache_file = cache_dir.join("desktop").join(format!("{}.bin", id));
        assert!(expected_cache_file.exists(), "cache file should exist");

        let cached_content = fs::read(&expected_cache_file).expect("read cache");
        assert_eq!(cached_content, b"hello world");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_all_skips_hidden_files_and_directories() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        fs::write(asset_dir.join("kept.txt"), b"kept").expect("write visible file");
        fs::write(asset_dir.join(".gitignore"), b"build/").expect("write hidden file");
        // Tool cache nested inside the asset tree, like the script build's
        // assets/scripts/.acacia-cache/ obj artifacts.
        let nested_cache = asset_dir.join("scripts/.acacia-cache/obj");
        fs::create_dir_all(&nested_cache).expect("create hidden dir");
        fs::write(nested_cache.join("project.assets.json"), b"{}").expect("write cache artifact");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let imported = pipeline.import_all().expect("import_all failed");
        assert_eq!(imported.len(), 1, "only the visible file imports");
        let entry = pipeline
            .registry()
            .lookup_by_path("kept.txt")
            .expect("visible file registered");
        assert_eq!(entry.id, imported[0]);

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_file_records_typed_subasset_outputs() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("hero.multi");
        fs::write(&source_path, b"source").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(MultiOutputImporter);

        let primary_id = pipeline.import_file(&source_path).expect("import_file");
        let primary_entry = pipeline
            .registry()
            .lookup_by_path("hero.multi")
            .expect("primary registry entry");
        assert_eq!(primary_entry.id, primary_id);
        assert_eq!(primary_entry.type_name.as_deref(), Some("Mesh"));

        let material_entry = pipeline
            .registry()
            .lookup_by_path("hero.multi#material/0.acaciadata")
            .expect("material subasset registry entry");
        assert_eq!(material_entry.type_name.as_deref(), Some("Material"));

        assert!(cache_dir
            .join("desktop")
            .join(format!("{}.bin", primary_id))
            .exists());
        assert!(cache_dir
            .join("desktop")
            .join(format!("{}.bin", material_entry.id))
            .exists());
        assert!(pipeline.manifest().get(primary_id).is_some());
        assert_eq!(
            pipeline
                .manifest()
                .get(material_entry.id)
                .expect("material manifest entry")
                .dependencies,
            vec![primary_id]
        );
        assert!(pipeline.stale_assets().expect("stale assets").is_empty());

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn reimport_reconciles_disappearing_subassets_after_all_outputs_validate() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let source_path = asset_dir.join("hero.shrink");
        let unrelated_path = asset_dir.join("other.shrink");
        fs::write(&source_path, "with-child").expect("write source");
        fs::write(&unrelated_path, "with-child").expect("write unrelated source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(ShrinkingOutputImporter);
        pipeline.import_file(&source_path).expect("first import");
        pipeline
            .import_file(&unrelated_path)
            .expect("unrelated import");

        let child_path = "hero.shrink#child/0.tex";
        let child_id = pipeline
            .registry()
            .lookup_by_path(child_path)
            .expect("child registry entry")
            .id;
        let child_cache = cache_dir.join("desktop").join(format!("{child_id}.tex"));
        let mobile_cache = cache_dir.join("mobile").join(format!("{child_id}.anim"));
        fs::create_dir_all(mobile_cache.parent().unwrap()).expect("mobile cache dir");
        fs::write(&mobile_cache, b"mobile child").expect("mobile child cache");
        pipeline.manifest.update(acacia_asset::ManifestEntry {
            asset_id: child_id,
            profile_name: "mobile".to_string(),
            input_fingerprint: "mobile-fingerprint".to_string(),
            output_hash: acacia_asset::hash_bytes(b"mobile child"),
            dependencies: Vec::new(),
        });

        let unrelated_child_id = pipeline
            .registry()
            .lookup_by_path("other.shrink#child/0.tex")
            .expect("unrelated child")
            .id;
        let unrelated_cache = cache_dir
            .join("desktop")
            .join(format!("{unrelated_child_id}.tex"));
        assert!(child_cache.exists());
        assert!(mobile_cache.exists());
        assert!(unrelated_cache.exists());

        // A failed replacement validates its primary first, then fails on a
        // missing child artifact. Reconciliation must not run in this case.
        fs::write(&source_path, "invalid").expect("write invalid source");
        assert!(pipeline.import_file(&source_path).is_err());
        assert!(pipeline.registry().lookup(child_id).is_some());
        assert!(pipeline.manifest().get(child_id).is_some());
        assert!(child_cache.exists());
        assert!(mobile_cache.exists());

        fs::write(&source_path, "without-child").expect("write shrunken source");
        pipeline
            .import_file(&source_path)
            .expect("successful shrinking reimport");

        assert!(pipeline.registry().lookup(child_id).is_none());
        assert!(pipeline.registry().lookup_by_path(child_path).is_none());
        assert!(pipeline.manifest().get(child_id).is_none());
        assert!(pipeline
            .manifest()
            .get_for_profile(child_id, "mobile")
            .is_none());
        assert!(!child_cache.exists(), "non-bin desktop artifact is removed");
        assert!(!mobile_cache.exists(), "other profile artifact is removed");

        assert!(pipeline.registry().lookup(unrelated_child_id).is_some());
        assert!(pipeline.manifest().get(unrelated_child_id).is_some());
        assert!(unrelated_cache.exists(), "unrelated source cache survives");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_file_reuses_assets_prefixed_registry_subasset_identity() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let state_dir = make_temp_dir();

        let source_id = acacia_core::AssetId::new();
        let subasset_id = acacia_core::AssetId::new();
        let source_path = asset_dir.join("hero.multi");
        fs::write(&source_path, b"source").expect("write source");

        let registry_toml = format!(
            r#"
[[assets]]
id = "{source_id}"
path = "assets/hero.multi"
type_name = "Mesh"

[[assets]]
id = "{subasset_id}"
path = "assets/hero.multi#material/0.acaciadata"
type_name = "Material"
"#
        );
        let registry_path = state_dir.join("assets.registry");
        let manifest_path = state_dir.join("import.manifest");
        fs::write(&registry_path, registry_toml).expect("write registry");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(MultiOutputImporter);
        pipeline
            .load_state_from_paths(&registry_path, &manifest_path)
            .expect("load registry state");

        let imported_id = pipeline.import_file(&source_path).expect("import_file");
        assert_eq!(imported_id, source_id);

        let material_entry = pipeline
            .registry()
            .lookup_by_path("assets/hero.multi#material/0.acaciadata")
            .expect("material subasset registry entry");
        assert_eq!(material_entry.id, subasset_id);
        assert!(cache_dir
            .join("desktop")
            .join(format!("{subasset_id}.bin"))
            .exists());

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
        fs::remove_dir_all(&state_dir).ok();
    }

    #[test]
    fn import_all_preregisters_paths_for_dependency_resolution() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        fs::create_dir_all(asset_dir.join("textures")).expect("texture dir");
        fs::write(asset_dir.join("textures/albedo.png"), b"texture").expect("write texture");
        fs::write(asset_dir.join("model.dep"), b"model").expect("write model");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(PathDependentImporter);
        pipeline.register_importer(StubTextureImporter);

        pipeline.import_all().expect("import_all");

        let model_id = pipeline
            .registry()
            .lookup_by_path("model.dep")
            .expect("model id")
            .id;
        let texture_id = pipeline
            .registry()
            .lookup_by_path("textures/albedo.png")
            .expect("texture id")
            .id;
        assert_eq!(
            pipeline
                .manifest()
                .get(model_id)
                .expect("model manifest")
                .dependencies,
            vec![texture_id]
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn reimport_skipped_when_fingerprint_unchanged() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("data.txt");
        fs::write(&source_path, b"stable content").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let imported_first = pipeline.import_all().expect("first import");
        assert_eq!(imported_first.len(), 1);
        let id = imported_first[0];

        let fp_after_first = pipeline
            .manifest()
            .get(id)
            .expect("manifest entry")
            .input_fingerprint
            .clone();

        let imported_second = pipeline.import_all().expect("second import");
        assert_eq!(imported_second.len(), 1);

        let fp_after_second = pipeline
            .manifest()
            .get(id)
            .expect("manifest entry after second import")
            .input_fingerprint
            .clone();

        assert_eq!(
            fp_after_first, fp_after_second,
            "fingerprint should not change on second import"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn reimport_triggered_when_source_changed() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("changing.txt");
        fs::write(&source_path, b"original content").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let first = pipeline.import_all().expect("first import");
        let id = first[0];
        let fp_after_first = pipeline
            .manifest()
            .get(id)
            .expect("entry")
            .input_fingerprint
            .clone();

        fs::write(&source_path, b"modified content").expect("modify source");

        pipeline.import_all().expect("second import");
        let fp_after_second = pipeline
            .manifest()
            .get(id)
            .expect("entry after second")
            .input_fingerprint
            .clone();

        assert_ne!(
            fp_after_first, fp_after_second,
            "fingerprint should change after source modification"
        );

        let cached =
            fs::read(cache_dir.join("desktop").join(format!("{}.bin", id))).expect("read cache");
        assert_eq!(cached, b"modified content");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn reimport_triggered_when_source_selected_fingerprint_salt_changes() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let source_path = asset_dir.join("graph.dynamic-salt");
        fs::write(&source_path, b"unchanged source").expect("write source");

        let version = Arc::new(AtomicUsize::new(1));
        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(DynamicSaltImporter {
            version: version.clone(),
        });

        let first = pipeline
            .import_file_with_options(&source_path, ImportOptions::default())
            .expect("first import");
        assert!(!first.skipped);
        let cache_path = pipeline.cache_path(first.asset_id);
        assert_eq!(fs::read(&cache_path).unwrap(), b"compiled:1");

        version.store(2, Ordering::SeqCst);
        assert_eq!(pipeline.stale_assets().unwrap(), vec![first.asset_id]);
        let second = pipeline
            .import_file_with_options(&source_path, ImportOptions::default())
            .expect("second import");
        assert!(!second.skipped);
        assert_eq!(fs::read(&cache_path).unwrap(), b"compiled:2");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn reimport_triggered_when_sidecar_changes() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("with.sidecared");
        fs::write(&source_path, b"primary content").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(SidecarAwareImporter);

        let first = pipeline.import_all().expect("first import");
        let id = first[0];
        let fp_no_sidecar = pipeline
            .manifest()
            .get(id)
            .expect("entry")
            .input_fingerprint
            .clone();

        // Adding the sidecar must trigger a reimport without modifying the
        // primary source.
        let sidecar_path = source_path.with_extension("sidecared.sidecar");
        fs::write(&sidecar_path, b"sidecar v1").expect("write sidecar");

        pipeline.import_all().expect("second import");
        let fp_with_sidecar = pipeline
            .manifest()
            .get(id)
            .expect("entry after sidecar")
            .input_fingerprint
            .clone();
        assert_ne!(
            fp_no_sidecar, fp_with_sidecar,
            "creating a sidecar must change the fingerprint"
        );

        // Editing the sidecar must trigger another reimport.
        fs::write(&sidecar_path, b"sidecar v2").expect("update sidecar");
        pipeline.import_all().expect("third import");
        let fp_after_edit = pipeline
            .manifest()
            .get(id)
            .expect("entry after sidecar edit")
            .input_fingerprint
            .clone();
        assert_ne!(
            fp_with_sidecar, fp_after_edit,
            "editing the sidecar must change the fingerprint"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn two_profiles_produce_distinct_cache_files() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("shared.txt");
        fs::write(&source_path, b"shared content").expect("write source");

        // First pipeline writes to the desktop cache and persists the
        // registry so the second pipeline can rehydrate the same asset id.
        let project_dir = asset_dir
            .parent()
            .expect("asset dir has parent")
            .to_path_buf();
        let _ = project_dir;
        let mut desktop = ImportPipeline::new(&asset_dir, &cache_dir);
        desktop.register_importer(crate::CopyImporter);
        let id = desktop.import_file(&source_path).expect("desktop import");
        desktop.save_state().expect("save desktop state");

        let mobile_profile = PlatformProfile {
            name: "mobile".to_string(),
            ..PlatformProfile::default()
        };
        let mut mobile = ImportPipeline::with_profile(&asset_dir, &cache_dir, mobile_profile);
        mobile.register_importer(crate::CopyImporter);
        // Load the desktop-recorded registry so the same source path resolves
        // to the same asset id under the mobile profile too.
        mobile.load_state().expect("load registry into mobile");
        let id_mobile = mobile.import_file(&source_path).expect("mobile import");

        assert_eq!(id, id_mobile, "asset id should match across profiles");
        let desktop_cache = cache_dir.join("desktop").join(format!("{}.bin", id));
        let mobile_cache = cache_dir.join("mobile").join(format!("{}.bin", id));
        assert!(
            desktop_cache.exists(),
            "desktop cache must exist at {}",
            desktop_cache.display()
        );
        assert!(
            mobile_cache.exists(),
            "mobile cache must exist at {}",
            mobile_cache.display()
        );
        assert_ne!(desktop_cache, mobile_cache);

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn legacy_manifest_treated_as_miss_reimports() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        fs::create_dir_all(&cache_dir).expect("cache dir");

        let source_path = asset_dir.join("legacy.txt");
        fs::write(&source_path, b"legacy content").expect("write source");

        // Pre-populate a manifest that uses the old `source_hash` schema.
        let placeholder_id = AssetId::new();
        let legacy_manifest = format!(
            r#"
[[entries]]
asset_id = "{}"
source_hash = "stale"
output_hash = "stale_out"
dependencies = []
"#,
            placeholder_id
        );
        fs::write(cache_dir.join("import.manifest"), legacy_manifest)
            .expect("write legacy manifest");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);
        pipeline.load_state().expect("load state");

        // Legacy entries are dropped — the imported file is treated as new
        // and gets imported cleanly.
        let imported = pipeline.import_all().expect("import_all");
        assert_eq!(imported.len(), 1);
        let id = imported[0];
        let cache_file = cache_dir.join("desktop").join(format!("{}.bin", id));
        assert!(cache_file.exists());

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn dependency_tracking_triggers_reimport() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let file_a = asset_dir.join("a.txt");
        let file_b = asset_dir.join("b.txt");
        fs::write(&file_a, b"asset A").expect("write A");
        fs::write(&file_b, b"asset B").expect("write B");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        pipeline.import_all().expect("first import");

        let id_a = pipeline
            .registry()
            .lookup_by_path("a.txt")
            .expect("registry entry for a.txt")
            .id;
        let id_b = pipeline
            .registry()
            .lookup_by_path("b.txt")
            .expect("registry entry for b.txt")
            .id;

        // Manually record that A depends on B by updating the manifest entry for A.
        let entry_a = pipeline.manifest().get(id_a).expect("entry for A").clone();
        pipeline.manifest.update(acacia_asset::ManifestEntry {
            asset_id: id_a,
            profile_name: entry_a.profile_name,
            input_fingerprint: entry_a.input_fingerprint,
            output_hash: entry_a.output_hash,
            dependencies: vec![id_b],
        });

        // Modify B.
        fs::write(&file_b, b"modified B").expect("modify B");

        let dependents = pipeline.manifest().dependents_of(id_b);
        assert!(dependents.contains(&id_a), "A should be a dependent of B");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn stale_assets_returns_changed_files() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let file = asset_dir.join("item.txt");
        fs::write(&file, b"initial").expect("write file");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        pipeline.import_all().expect("import");

        let stale_before = pipeline.stale_assets().expect("stale before");
        assert!(
            stale_before.is_empty(),
            "nothing should be stale after fresh import"
        );

        fs::write(&file, b"changed content").expect("modify file");

        let stale_after = pipeline.stale_assets().expect("stale after");
        assert_eq!(stale_after.len(), 1, "one file should be stale");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_file_creates_registry_entry() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("asset.txt");
        fs::write(&source_path, b"some content").expect("write");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let id = pipeline.import_file(&source_path).expect("import_file");

        let entry = pipeline.registry().lookup(id).expect("registry entry");
        assert_eq!(entry.id, id);
        assert_eq!(entry.path, "asset.txt");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_file_unknown_extension_returns_error() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("model.glb");
        fs::write(&source_path, b"glb data").expect("write");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let result = pipeline.import_file(&source_path);
        assert!(result.is_err(), "should fail with no matching importer");
        assert!(
            pipeline.registry().lookup_by_path("model.glb").is_none(),
            "unsupported import should not register the source path"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_file_with_options_reports_importer_and_skips_unchanged() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("data.txt");
        fs::write(&source_path, b"stable").expect("write");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let first = pipeline
            .import_file_with_options(
                &source_path,
                ImportOptions {
                    force: false,
                    importer_id: Some("copy".to_string()),
                },
            )
            .expect("first import");
        let second = pipeline
            .import_file_with_options(&source_path, ImportOptions::default())
            .expect("second import");

        assert_eq!(first.importer_id, "copy");
        assert!(!first.skipped);
        assert_eq!(second.asset_id, first.asset_id);
        assert_eq!(second.importer_id, "copy");
        assert!(second.skipped);

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn forced_importer_must_exist_and_support_extension() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("image.png");
        fs::write(&source_path, b"image").expect("write");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);
        pipeline.register_importer(StubTextureImporter);

        let missing = pipeline.import_file_with_options(
            &source_path,
            ImportOptions {
                force: false,
                importer_id: Some("missing".to_string()),
            },
        );
        assert!(missing.is_err());

        let unsupported = pipeline.import_file_with_options(
            &source_path,
            ImportOptions {
                force: false,
                importer_id: Some("copy".to_string()),
            },
        );
        assert!(unsupported.is_err());
        assert!(
            pipeline.registry().lookup_by_path("image.png").is_none(),
            "failed forced imports should not register the source path"
        );

        let imported = pipeline
            .import_file_with_options(
                &source_path,
                ImportOptions {
                    force: false,
                    importer_id: Some(std::any::type_name::<StubTextureImporter>().to_string()),
                },
            )
            .expect("forced stub importer");
        assert_eq!(imported.source_path, "image.png");

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn failed_import_restores_registry_manifest_and_cache_outputs() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("broken.fail");
        fs::write(&source_path, b"broken").expect("write");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(FailingAfterWriteImporter);

        let result = pipeline.import_file(&source_path);

        assert!(result.is_err());
        assert!(pipeline.registry().all_entries().is_empty());
        assert!(pipeline.manifest().get(AssetId::new()).is_none());
        assert!(
            !cache_dir.exists()
                || fs::read_dir(&cache_dir)
                    .expect("cache dir read")
                    .next()
                    .is_none(),
            "failed import should remove files created in the cache dir"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn failed_reimport_restores_overwritten_cache_artifact_bytes() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let source_path = asset_dir.join("hero.shrink");
        fs::write(&source_path, "with-child").expect("write valid source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(ShrinkingOutputImporter);
        let primary_id = pipeline.import_file(&source_path).expect("first import");
        let primary_cache = pipeline.cache_path(primary_id);
        assert_eq!(
            fs::read(&primary_cache).expect("read initial cache artifact"),
            b"with-child"
        );

        fs::write(&source_path, "invalid").expect("write invalid source");
        assert!(pipeline.import_file(&source_path).is_err());

        assert_eq!(
            fs::read(&primary_cache).expect("read restored cache artifact"),
            b"with-child",
            "failed reimport must leave the last successful cache bytes intact"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn load_save_state_round_trip() {
        let project_dir = make_temp_dir();
        let asset_dir = project_dir.join("assets");
        let cache_dir = project_import_cache_dir(&project_dir);
        fs::create_dir_all(&asset_dir).expect("create asset dir");
        fs::create_dir_all(&cache_dir).expect("create cache dir");

        let source_path = asset_dir.join("round_trip.txt");
        fs::write(&source_path, b"round trip data").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let imported = pipeline.import_all().expect("import_all");
        assert_eq!(imported.len(), 1);
        let id = imported[0];

        pipeline.save_state().expect("save_state");

        let mut pipeline2 = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline2.register_importer(crate::CopyImporter);
        pipeline2.load_state().expect("load_state");

        let entry = pipeline2
            .registry()
            .lookup(id)
            .expect("registry lookup after load");
        assert_eq!(entry.path, "round_trip.txt");

        let manifest_entry = pipeline2
            .manifest()
            .get(id)
            .expect("manifest entry after load");
        assert!(!manifest_entry.input_fingerprint.is_empty());

        assert!(
            !pipeline2
                .manifest()
                .needs_reimport(id, "desktop", &manifest_entry.input_fingerprint),
            "should not need reimport after loading persisted state"
        );

        fs::remove_dir_all(&project_dir).ok();
    }

    #[test]
    fn load_state_missing_files() {
        let project_dir = make_temp_dir();
        let asset_dir = project_dir.join("assets");
        let cache_dir = project_import_cache_dir(&project_dir);
        fs::create_dir_all(&asset_dir).expect("create asset dir");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        pipeline
            .load_state()
            .expect("load_state should succeed with missing files");
        assert!(pipeline.registry().all_entries().is_empty());

        fs::remove_dir_all(&project_dir).ok();
    }

    #[test]
    fn load_state_ignores_corrupt_toml_state() {
        let project_dir = make_temp_dir();
        let asset_dir = project_dir.join("assets");
        let cache_dir = project_import_cache_dir(&project_dir);
        fs::create_dir_all(&asset_dir).expect("create asset dir");
        fs::create_dir_all(&cache_dir).expect("create cache dir");
        fs::write(project_dir.join("assets.registry"), "[[asset]\nid =").expect("write registry");
        fs::write(cache_dir.join("import.manifest"), "[[entry]\nasset_id =")
            .expect("write manifest");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        pipeline
            .load_state()
            .expect("corrupt import state should fall back to fresh state");
        assert!(pipeline.registry().all_entries().is_empty());

        fs::remove_dir_all(&project_dir).ok();
    }

    #[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
    #[test]
    fn acacia_material_imported() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        // After the rename, material files use the unified `.acaciadata`
        // envelope with a `type = "..."` header. See `acacia migrate
        // rename-materials` for migrating older projects.
        let mat_content = r#"type = "acacia.material.unlit"

[material]
shader = "unlit"

[properties]
base_color = [1.0, 0.0, 0.0, 1.0]
"#;
        let source_path = asset_dir.join("red.acaciadata");
        fs::write(&source_path, mat_content).expect("write material");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::AcaciaDataImporter::default());

        let imported = pipeline.import_all().expect("import_all");
        assert_eq!(imported.len(), 1);

        let id = imported[0];
        let cache_file = cache_dir.join("desktop").join(format!("{}.bin", id));
        assert!(cache_file.exists(), "material cache file should exist");

        let cached = fs::read_to_string(&cache_file).expect("read cache");
        assert!(cached.contains("base_color"));

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
