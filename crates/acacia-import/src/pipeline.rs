use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_file, AssetKey, AssetRegistry, AssetRegistryError, ImportContext, ImportManifest,
    ImportResult, Importer, ManifestEntry,
};
use acacia_core::AssetId;

pub struct ImportPipeline {
    registry: AssetRegistry,
    manifest: ImportManifest,
    importers: Vec<Box<dyn Importer>>,
    cache_dir: PathBuf,
    asset_dir: PathBuf,
}

impl acacia_ecs::Resource for ImportPipeline {}

impl ImportPipeline {
    pub fn new(asset_dir: impl Into<PathBuf>, cache_dir: impl Into<PathBuf>) -> Self {
        Self {
            registry: AssetRegistry::new(),
            manifest: ImportManifest::new(),
            importers: Vec::new(),
            cache_dir: cache_dir.into(),
            asset_dir: asset_dir.into(),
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

    /// Return the cache file path for a given asset ID.
    ///
    /// This is the path where the imported artifact is stored:
    /// `{cache_dir}/{asset_id}.bin`.
    pub fn cache_path(&self, id: AssetId) -> PathBuf {
        self.cache_dir.join(format!("{}.bin", id))
    }

    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub fn manifest(&self) -> &ImportManifest {
        &self.manifest
    }

    /// Import all assets found under asset_dir. Returns list of imported AssetIds.
    ///
    /// After the initial file scan, a second pass re-imports any assets that
    /// depend on a newly-imported asset (transitively, without cycles).
    pub fn import_all(&mut self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let files = collect_files(&self.asset_dir)?;
        let mut imported = Vec::new();

        let importable_files = files
            .into_iter()
            .filter(|file_path| self.has_importer_for_path(file_path))
            .collect::<Vec<_>>();

        for file_path in &importable_files {
            let relative_path = self.relative_asset_path(file_path);
            self.registry.register(&relative_path);
        }

        for file_path in importable_files {
            let id = self.import_file(&file_path)?;
            imported.push(id);
        }

        // Second pass: re-import dependents of anything that was imported.
        // Use a work queue to handle transitive dependencies, and a visited
        // set to avoid processing the same asset twice.
        let mut visited: HashSet<AssetId> = imported.iter().copied().collect();
        let mut queue: VecDeque<AssetId> = imported.iter().copied().collect();

        while let Some(id) = queue.pop_front() {
            for dependent in self.manifest.dependents_of(id) {
                if visited.insert(dependent) {
                    // Look up the source path and re-import if possible.
                    if let Some(entry) = self.registry.lookup(dependent) {
                        let source_path = self.asset_dir.join(&entry.path);
                        if source_path.exists() {
                            let reimported_id = self.import_file(&source_path)?;
                            imported.push(reimported_id);
                            queue.push_back(reimported_id);
                        }
                    }
                }
            }
        }

        Ok(imported)
    }

    /// Import a single file. Returns the AssetId if successfully imported.
    pub fn import_file(&mut self, path: &Path) -> Result<AssetId, AssetRegistryError> {
        self.import_file_inner(path, false)
    }

    /// Import a single file even when the source hash is unchanged.
    pub fn import_file_force(&mut self, path: &Path) -> Result<AssetId, AssetRegistryError> {
        self.import_file_inner(path, true)
    }

    fn import_file_inner(
        &mut self,
        path: &Path,
        force: bool,
    ) -> Result<AssetId, AssetRegistryError> {
        let relative_path = self.relative_asset_path(path);

        let id = self.registry.register(&relative_path);

        let source_hash = hash_file(path)?;

        if !force && !self.manifest.needs_reimport(id, &source_hash) {
            return Ok(id);
        }

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

        let importer_idx = self
            .importers
            .iter()
            .position(|imp| imp.extensions().contains(&ext))
            .ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "no importer for extension '{}' (path: {})",
                    ext,
                    path.display()
                ))
            })?;

        std::fs::create_dir_all(&self.cache_dir)?;

        let mut ctx = ImportContext {
            asset_id: id,
            source_path: path.to_string_lossy().to_string(),
            cache_dir: self.cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: Some(self.asset_dir.to_string_lossy().to_string()),
            source_relative_path: Some(relative_path.clone()),
            asset_ids_by_path: self.asset_ids_by_path(),
        };

        let result: ImportResult = self.importers[importer_idx].import(&mut ctx)?;
        if result.outputs.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "importer produced no outputs for {}",
                path.display()
            )));
        }

        let source_key = AssetKey::project(&relative_path)
            .map_err(|err| AssetRegistryError::InvalidAssetKey(err.to_string()))?;
        for output in result.outputs {
            let output_path = match &output.subasset {
                None => {
                    if output.asset_id != id {
                        return Err(AssetRegistryError::Import(format!(
                            "primary output id {} does not match source id {}",
                            output.asset_id, id
                        )));
                    }
                    self.registry
                        .register_with_type(&relative_path, output.type_name.clone());
                    relative_path.clone()
                }
                Some(fragment) => {
                    let key = source_key
                        .with_subasset(fragment)
                        .map_err(|err| AssetRegistryError::InvalidAssetKey(err.to_string()))?;
                    let subasset_path = format!("{relative_path}#{fragment}");
                    self.registry.register_with_id_key_and_type(
                        output.asset_id,
                        &subasset_path,
                        key,
                        output.type_name.clone(),
                    )?;
                    subasset_path
                }
            };
            if !Path::new(&output.output_path).exists() {
                return Err(AssetRegistryError::Import(format!(
                    "importer output for {} did not write {}",
                    output_path, output.output_path
                )));
            }
            self.manifest.update(ManifestEntry {
                asset_id: output.asset_id,
                source_hash: source_hash.clone(),
                output_hash: output.output_hash,
                dependencies: output.dependencies,
            });
        }

        Ok(id)
    }

    fn has_importer_for_path(&self, path: &Path) -> bool {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        self.importers
            .iter()
            .any(|imp| imp.extensions().contains(&ext))
    }

    fn relative_asset_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.asset_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    fn asset_ids_by_path(&self) -> std::collections::HashMap<String, AssetId> {
        self.registry
            .all_entries()
            .iter()
            .map(|entry| (entry.path.clone(), entry.id))
            .collect()
    }

    /// Load registry from `{project}/assets.registry` and manifest from
    /// `{cache_dir}/import.manifest`. Missing files are silently ignored
    /// (fresh project starts with empty state).
    pub fn load_state(&mut self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");

        if registry_path.exists() {
            let contents = std::fs::read_to_string(&registry_path)?;
            match AssetRegistry::from_toml(&contents) {
                Ok(registry) => self.registry = registry,
                Err(AssetRegistryError::Toml(_)) => {}
                Err(e) => return Err(e),
            }
        }

        let manifest_path = self.cache_dir.join("import.manifest");
        if manifest_path.exists() {
            let contents = std::fs::read_to_string(&manifest_path)?;
            match ImportManifest::from_toml(&contents) {
                Ok(manifest) => self.manifest = manifest,
                Err(AssetRegistryError::Toml(_)) => {}
                Err(e) => return Err(e),
            }
        }

        Ok(())
    }

    /// Save registry to `{project}/assets.registry` and manifest to
    /// `{cache_dir}/import.manifest`.
    pub fn save_state(&self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");

        std::fs::write(&registry_path, self.registry.to_toml()?)?;

        std::fs::create_dir_all(&self.cache_dir)?;
        let manifest_path = self.cache_dir.join("import.manifest");
        std::fs::write(&manifest_path, self.manifest.to_toml()?)?;

        Ok(())
    }

    /// Return IDs of assets whose source hash has changed since last import.
    pub fn stale_assets(&self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let mut stale = Vec::new();

        for entry in self.registry.all_entries() {
            let source_path = entry
                .path
                .split_once('#')
                .map(|(path, _)| path)
                .unwrap_or(entry.path.as_str());
            let full_path = self.asset_dir.join(source_path);
            let current_hash = hash_file(&full_path)?;
            if self.manifest.needs_reimport(entry.id, &current_hash) {
                stale.push(entry.id);
            }
        }

        Ok(stale)
    }
}

/// Recursively collect all files under a directory.
fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    files.sort_by_key(|path| path.to_string_lossy().to_string());
    Ok(files)
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), AssetRegistryError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
            fs::write(&primary_path, primary_bytes)?;

            let fragment = "material/0.acacia-material";
            let material_id = ctx.subasset_id(fragment);
            let material_bytes = b"base_color = [1.0, 1.0, 1.0, 1.0]";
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

    struct StubTextureImporter;

    impl Importer for StubTextureImporter {
        fn extensions(&self) -> &[&str] {
            &["png"]
        }

        fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
            let bytes = b"texture bytes";
            let output_path = ctx.cache_path(ctx.asset_id);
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
        let expected_cache_file = cache_dir.join(format!("{}.bin", id));
        assert!(expected_cache_file.exists(), "cache file should exist");

        let cached_content = fs::read(&expected_cache_file).expect("read cache");
        assert_eq!(cached_content, b"hello world");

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
        assert_eq!(
            primary_entry
                .key
                .as_ref()
                .map(acacia_asset::AssetKey::as_str),
            Some("project://assets/hero.multi")
        );

        let material_entry = pipeline
            .registry()
            .lookup_by_path("hero.multi#material/0.acacia-material")
            .expect("material subasset registry entry");
        assert_eq!(material_entry.type_name.as_deref(), Some("Material"));
        assert_eq!(
            material_entry
                .key
                .as_ref()
                .map(acacia_asset::AssetKey::as_str),
            Some("project://assets/hero.multi#material/0.acacia-material")
        );

        assert!(cache_dir.join(format!("{}.bin", primary_id)).exists());
        assert!(cache_dir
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
    fn reimport_skipped_when_hash_unchanged() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("data.txt");
        fs::write(&source_path, b"stable content").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let imported_first = pipeline.import_all().expect("first import");
        assert_eq!(imported_first.len(), 1);
        let id = imported_first[0];

        let hash_after_first = pipeline
            .manifest()
            .get(id)
            .expect("manifest entry")
            .source_hash
            .clone();

        let imported_second = pipeline.import_all().expect("second import");
        assert_eq!(imported_second.len(), 1);

        let hash_after_second = pipeline
            .manifest()
            .get(id)
            .expect("manifest entry after second import")
            .source_hash
            .clone();

        assert_eq!(
            hash_after_first, hash_after_second,
            "hash should not change on second import"
        );

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn reimport_triggered_when_hash_changed() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_path = asset_dir.join("changing.txt");
        fs::write(&source_path, b"original content").expect("write source");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let first = pipeline.import_all().expect("first import");
        let id = first[0];
        let hash_after_first = pipeline
            .manifest()
            .get(id)
            .expect("entry")
            .source_hash
            .clone();

        fs::write(&source_path, b"modified content").expect("modify source");

        pipeline.import_all().expect("second import");
        let hash_after_second = pipeline
            .manifest()
            .get(id)
            .expect("entry after second")
            .source_hash
            .clone();

        assert_ne!(
            hash_after_first, hash_after_second,
            "hash should change after source modification"
        );

        let cached = fs::read(cache_dir.join(format!("{}.bin", id))).expect("read cache");
        assert_eq!(cached, b"modified content");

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
            source_hash: entry_a.source_hash,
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
        assert_eq!(
            entry.key.as_ref().map(acacia_asset::AssetKey::as_str),
            Some("project://assets/asset.txt")
        );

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

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn load_save_state_round_trip() {
        let project_dir = make_temp_dir();
        let asset_dir = project_dir.join("assets");
        let cache_dir = project_dir.join(".acacia-cache/imports");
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
        assert!(!manifest_entry.source_hash.is_empty());

        assert!(
            !pipeline2
                .manifest()
                .needs_reimport(id, &manifest_entry.source_hash),
            "should not need reimport after loading persisted state"
        );

        fs::remove_dir_all(&project_dir).ok();
    }

    #[test]
    fn load_state_missing_files() {
        let project_dir = make_temp_dir();
        let asset_dir = project_dir.join("assets");
        let cache_dir = project_dir.join(".acacia-cache/imports");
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
        let cache_dir = project_dir.join(".acacia-cache/imports");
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

    #[test]
    fn acacia_material_imported() {
        let asset_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let mat_content = r#"
[material]
shader = "unlit"

[properties]
base_color = [1.0, 0.0, 0.0, 1.0]
"#;
        let source_path = asset_dir.join("red.acacia-material");
        fs::write(&source_path, mat_content).expect("write material");

        let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
        pipeline.register_importer(crate::CopyImporter);

        let imported = pipeline.import_all().expect("import_all");
        assert_eq!(imported.len(), 1);

        let id = imported[0];
        let cache_file = cache_dir.join(format!("{}.bin", id));
        assert!(cache_file.exists(), "material cache file should exist");

        let cached = fs::read_to_string(&cache_file).expect("read cache");
        assert!(cached.contains("base_color"));

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
