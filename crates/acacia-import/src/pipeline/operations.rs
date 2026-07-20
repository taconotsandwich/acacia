use std::collections::{HashSet, VecDeque};
use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError, ImportContext, ImportResult, ManifestEntry};
use acacia_core::AssetId;

use super::cache_rollback::{remove_asset_cache_files, CacheWriteTransaction};
use super::paths::source_path_from_registry_path;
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
            let registry_path = self.registry_asset_path(file_path);
            if self.registry.lookup_by_path(&registry_path).is_none() {
                self.registry.register_with_type(
                    &registry_path,
                    acacia_asset::asset_type_for_path(&registry_path),
                )?;
            }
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
                        let Some(relative_path) = source_path_from_registry_path(&entry.path)
                        else {
                            continue;
                        };
                        let source_path = self.asset_dir.join(relative_path);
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
        let registry_path = self.registry_asset_path(path);
        let pre_declared_inputs =
            self.importers[importer_idx].input_files_for(path, &self.asset_dir);
        let importer_fingerprint_salt = self.importers[importer_idx].fingerprint_salt(path)?;
        let input_fingerprint = compute_input_fingerprint(
            path,
            &pre_declared_inputs,
            &importer_fingerprint_salt,
            &self.active_profile,
        )?;

        let before_registry = self.registry.clone();
        let before_manifest = self.manifest.clone();
        let id = match self.registry.lookup_by_path(&registry_path) {
            Some(entry) => entry.id,
            None => self.registry.register_with_type(
                &registry_path,
                acacia_asset::asset_type_for_path(&registry_path),
            )?,
        };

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
            let cache_transaction = CacheWriteTransaction::new(&self.cache_dir)?;
            let per_profile_cache_dir = cache_transaction
                .output_root()
                .join(&self.active_profile.name);
            std::fs::create_dir_all(&per_profile_cache_dir)?;

            let mut ctx = ImportContext {
                asset_id: id,
                source_path: path.to_string_lossy().to_string(),
                cache_dir: cache_transaction
                    .output_root()
                    .to_string_lossy()
                    .to_string(),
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
                &importer_fingerprint_salt,
                &self.active_profile,
            )?;

            let source_key = AssetKey::project(&registry_path)
                .map_err(|err| AssetRegistryError::InvalidAssetKey(err.to_string()))?;
            let source_subasset_prefix = format!("{}#", source_key.as_str());
            let prior_subasset_ids: HashSet<AssetId> = before_registry
                .all_entries()
                .iter()
                .filter_map(|entry| {
                    entry
                        .key
                        .as_ref()
                        .is_some_and(|key| key.as_str().starts_with(&source_subasset_prefix))
                        .then_some(entry.id)
                })
                .collect();
            let mut emitted_ids = HashSet::new();
            let mut staged_outputs = Vec::new();
            let mut final_output_paths = HashSet::new();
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
                            .register_with_type(&registry_path, output.type_name.clone())?;
                        registry_path.clone()
                    }
                    Some(fragment) => {
                        let key = source_key
                            .with_subasset(fragment)
                            .map_err(|err| AssetRegistryError::InvalidAssetKey(err.to_string()))?;
                        let default_subasset_path = format!("{registry_path}#{fragment}");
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
                let staged_path = Path::new(&output.output_path).to_path_buf();
                let final_path = cache_transaction.final_path(&staged_path)?;
                if !final_output_paths.insert(final_path.clone()) {
                    return Err(AssetRegistryError::Import(format!(
                        "importer produced duplicate cache output {}",
                        final_path.display()
                    )));
                }
                staged_outputs.push((staged_path, final_path));
                self.manifest.update(ManifestEntry {
                    asset_id: output.asset_id,
                    profile_name: self.active_profile.name.clone(),
                    input_fingerprint: final_fingerprint.clone(),
                    output_hash: output.output_hash,
                    dependencies: output.dependencies,
                });
                emitted_ids.insert(output.asset_id);
            }

            cache_transaction.commit(&staged_outputs)?;

            // Reconciliation is deliberately the final commit step: every new
            // output above has been registered, written, and validated. If any
            // output fails, the outer rollback restores the previous registry
            // and manifest and this irreversible cache cleanup is never reached.
            let stale_subasset_ids: HashSet<AssetId> = prior_subasset_ids
                .difference(&emitted_ids)
                .copied()
                .collect();
            for stale_id in &stale_subasset_ids {
                let _ = self.registry.remove(*stale_id);
                let _ = self.manifest.remove_asset(*stale_id);
            }
            remove_asset_cache_files(&self.cache_dir, &stale_subasset_ids);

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
        }

        import_result
    }
}
