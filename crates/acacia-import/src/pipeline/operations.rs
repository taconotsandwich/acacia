use std::collections::{HashSet, VecDeque};
use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError, ImportContext, ImportResult, ManifestEntry};
use acacia_core::AssetId;

use super::cache_rollback::{cleanup_new_cache_files, snapshot_cache_files};
use super::{compute_input_fingerprint, ImportOptions, ImportOutcome, ImportPipeline};

impl ImportPipeline {
    /// Import all assets found under asset_dir. Returns list of imported AssetIds.
    ///
    /// After the initial file scan, a second pass re-imports any assets that
    /// depend on a newly-imported asset (transitively, without cycles).
    pub fn import_all(&mut self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let mut imported = Vec::new();
        let importable_files = self.discover_importable_files()?;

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

    /// Import a single file even when the input fingerprint is unchanged.
    pub fn import_file_force(&mut self, path: &Path) -> Result<AssetId, AssetRegistryError> {
        self.import_file_inner(path, true)
    }

    pub fn import_file_with_options(
        &mut self,
        path: &Path,
        options: ImportOptions,
    ) -> Result<ImportOutcome, AssetRegistryError> {
        self.import_file_inner_with_options(path, options)
    }

    fn import_file_inner(
        &mut self,
        path: &Path,
        force: bool,
    ) -> Result<AssetId, AssetRegistryError> {
        self.import_file_inner_with_options(
            path,
            ImportOptions {
                force,
                importer_id: None,
            },
        )
        .map(|outcome| outcome.asset_id)
    }

    fn import_file_inner_with_options(
        &mut self,
        path: &Path,
        options: ImportOptions,
    ) -> Result<ImportOutcome, AssetRegistryError> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let importer_idx = self.select_importer(path, ext, options.importer_id.as_deref())?;
        let importer_id = self.importers[importer_idx].id().to_string();
        let relative_path = self.relative_asset_path(path);
        let pre_declared_inputs =
            self.importers[importer_idx].input_files_for(path, &self.asset_dir);
        let importer_version = self.importers[importer_idx].version();
        let input_fingerprint = compute_input_fingerprint(
            path,
            &pre_declared_inputs,
            importer_version,
            &self.active_profile,
        )?;

        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let before_cache_files = snapshot_cache_files(&self.cache_dir)?;
        let id = self.registry.register(&relative_path);

        if !options.force
            && !self
                .manifest
                .needs_reimport(id, &self.active_profile.name, &input_fingerprint)
        {
            return Ok(ImportOutcome {
                asset_id: id,
                importer_id,
                source_path: relative_path,
                skipped: true,
            });
        }

        let import_result = (|| {
            let per_profile_cache_dir = self.cache_dir.join(&self.active_profile.name);
            std::fs::create_dir_all(&per_profile_cache_dir)?;

            let mut ctx = ImportContext {
                asset_id: id,
                source_path: path.to_string_lossy().to_string(),
                cache_dir: self.cache_dir.to_string_lossy().to_string(),
                dependencies: Vec::new(),
                asset_dir: Some(self.asset_dir.to_string_lossy().to_string()),
                source_relative_path: Some(relative_path.clone()),
                asset_ids_by_path: self.asset_ids_by_path(),
                input_files: pre_declared_inputs.clone(),
                active_profile: self.active_profile.clone(),
            };

            let result: ImportResult = self.importers[importer_idx].import(&mut ctx)?;
            if result.outputs.is_empty() {
                return Err(AssetRegistryError::Import(format!(
                    "importer produced no outputs for {}",
                    path.display()
                )));
            }

            let final_fingerprint = compute_input_fingerprint(
                path,
                &ctx.input_files,
                importer_version,
                &self.active_profile,
            )?;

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
                        let default_subasset_path = format!("{relative_path}#{fragment}");
                        let subasset_path = self
                            .registry
                            .lookup_by_key(&key)
                            .map(|entry| entry.path.clone())
                            .unwrap_or(default_subasset_path);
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
                    profile_name: self.active_profile.name.clone(),
                    input_fingerprint: final_fingerprint.clone(),
                    output_hash: output.output_hash,
                    dependencies: output.dependencies,
                });
            }

            Ok(ImportOutcome {
                asset_id: id,
                importer_id,
                source_path: relative_path,
                skipped: false,
            })
        })();

        if import_result.is_err() {
            self.registry = before_registry;
            self.manifest = before_manifest;
            cleanup_new_cache_files(&self.cache_dir, &before_cache_files);
        }

        import_result
    }
}
