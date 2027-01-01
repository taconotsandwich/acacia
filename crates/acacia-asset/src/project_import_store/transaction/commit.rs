use super::*;

impl ProjectImportWrite {
    pub fn commit(self) -> Result<ProjectImportStore, AssetRegistryError> {
        let base_generation_sha256 = self.base_generation_sha256.clone();
        match self.commit_retaining_lease() {
            Ok((store, _lease)) => Ok(store),
            Err(failure) => {
                let (cause, lease) = failure.into_error_and_lease();
                match lease.rollback_published_generation(base_generation_sha256.as_ref()) {
                    Ok(_) => Err(cause),
                    Err(recovery) => Err(AssetRegistryError::Import(format!(
                        "{cause}; failed to restore project import HEAD after commit failure or \
                         remove its published generation: \
                         target {}, recovery error: {recovery}",
                        display_generation(base_generation_sha256.as_ref())
                    ))),
                }
            }
        }
    }

    pub fn commit_retaining_lease(
        mut self,
    ) -> Result<(ProjectImportStore, ProjectImportCommitLease), ProjectImportCommitFailure> {
        let result = self.commit_inner();
        let lease = ProjectImportCommitLease { write: self };
        match result {
            Ok(store) => Ok((store, lease)),
            Err(error) => Err(ProjectImportCommitFailure {
                error,
                lease: Box::new(lease),
            }),
        }
    }

    pub fn candidate_generation_sha256(&self) -> Result<Sha256Digest, AssetRegistryError> {
        Ok(self.generation_plan()?.generation_sha256)
    }

    fn commit_inner(&mut self) -> Result<ProjectImportStore, AssetRegistryError> {
        let plan = self.generation_plan()?;
        let staged_generation = self.stage_generation(
            &plan.generation_sha256,
            &plan.descriptor,
            &plan.registry_source,
            &plan.manifest_sources,
        )?;

        let published = self.publish_generation(&plan.generation_sha256, &staged_generation)?;
        if let Err(error) = self.fail_after_generation_publication() {
            return Err(self.rollback_unactivated_generation(&plan.generation_sha256, published, error));
        }
        let candidate = match load_generation(&self.layout, &plan.generation_sha256) {
            Ok(candidate) => candidate,
            Err(error) => {
                return Err(self.rollback_unactivated_generation(&plan.generation_sha256, published, error));
            }
        };
        match self.write_head(&plan.generation_sha256) {
            Ok(()) => Ok(candidate),
            Err((error, false)) => Err(self.rollback_unactivated_generation(&plan.generation_sha256, published, error)),
            Err((error, true)) => Err(error),
        }
    }

    pub(super) fn generation_plan(&self) -> Result<ProjectImportGenerationPlan, AssetRegistryError> {
        let registry_source = self.registry.to_toml()?;
        let registry_sha256 = hash_bytes(registry_source.as_bytes());
        let mut manifest_sources = Vec::with_capacity(self.manifests.len());
        let mut descriptor_entries = Vec::with_capacity(self.manifests.len());
        for (target_key, manifest) in &self.manifests {
            if manifest.target().cache_key() != *target_key {
                return Err(AssetRegistryError::Import(format!(
                    "manifest map key '{target_key}' does not match target '{}'",
                    manifest.target().cache_key()
                )));
            }
            self.validate_manifest_outputs(target_key, manifest)?;
            let source = manifest.to_toml()?;
            let manifest_sha256 = hash_bytes(source.as_bytes());
            descriptor_entries.push(GenerationManifest {
                target_key: target_key.clone(),
                target: manifest.target().clone(),
                manifest_sha256,
            });
            manifest_sources.push((target_key.clone(), source));
        }
        let descriptor = GenerationFile::new(registry_sha256, descriptor_entries)?;
        let generation_sha256 = descriptor.sha256()?;
        Ok(ProjectImportGenerationPlan {
            registry_source,
            manifest_sources,
            descriptor,
            generation_sha256,
        })
    }

    #[cfg(test)]
    pub(crate) fn commit_with_fault(
        self,
        fault: ProjectImportCommitFault,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        self.commit_fault.store(fault as u8, Ordering::Release);
        self.commit()
    }

    #[cfg(test)]
    pub(crate) fn commit_retaining_lease_with_fault(
        self,
        fault: ProjectImportCommitFault,
    ) -> Result<(ProjectImportStore, ProjectImportCommitLease), ProjectImportCommitFailure> {
        self.commit_fault.store(fault as u8, Ordering::Release);
        self.commit_retaining_lease()
    }

    pub fn activate_generation(
        self,
        expected_generation_sha256: &Sha256Digest,
        generation_sha256: &Sha256Digest,
        catalog: &ImporterCatalog,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        self.require_base_generation(expected_generation_sha256)?;
        let candidate = load_generation(&self.layout, generation_sha256)?;
        catalog.validate_registry(candidate.registry())?;
        match self.write_head(generation_sha256) {
            Ok(()) => Ok(candidate),
            Err((error, false)) => Err(error),
            Err((cause, true)) => match self.restore_head_for_recovery_inner(self.base_generation_sha256.as_ref()) {
                Ok(_) => Err(cause),
                Err(recovery) => Err(AssetRegistryError::Import(format!(
                    "{cause}; failed to restore project import HEAD after generation \
                         activation failure: target {}, recovery error: {recovery}",
                    display_generation(self.base_generation_sha256.as_ref())
                ))),
            },
        }
    }

    #[cfg(test)]
    pub(crate) fn activate_generation_with_fault(
        self,
        expected_generation_sha256: &Sha256Digest,
        generation_sha256: &Sha256Digest,
        catalog: &ImporterCatalog,
        fault: ProjectImportCommitFault,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        self.commit_fault.store(fault as u8, Ordering::Release);
        self.activate_generation(expected_generation_sha256, generation_sha256, catalog)
    }

    pub(in crate::project_import_store) fn restore_head_for_recovery_inner(
        &self,
        generation_sha256: Option<&Sha256Digest>,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        let current = load_current(&self.layout)?;
        if current.generation_sha256() == generation_sha256 {
            sync_directory(&self.layout.live_root)?;
            return Ok(current);
        }
        let Some(generation_sha256) = generation_sha256 else {
            return match self.remove_head() {
                Ok(()) => load_current(&self.layout),
                Err((error, _)) => Err(error),
            };
        };
        // A transaction that started from the tracked baseline is being asked to
        // restore a generation the live store has never held, and copying it in
        // would write a baseline generation into the live tree. Dropping the
        // live HEAD is the restore: it hands the current state back to the
        // baseline, which is exactly where this transaction found it.
        if optional_metadata(&self.layout.generation(generation_sha256))?.is_none()
            && baseline_selects(&self.layout, generation_sha256)?
        {
            return match self.remove_head() {
                Ok(()) => load_current(&self.layout),
                Err((error, _)) => Err(error),
            };
        }
        let candidate = load_generation(&self.layout, generation_sha256)?;
        match self.write_head(generation_sha256) {
            Ok(()) => Ok(candidate),
            Err((error, _)) => Err(error),
        }
    }

    /// Objects are machine-local while manifests are not, so a manifest this
    /// transaction never wrote can legitimately name objects this machine has
    /// never built: that is the same state a freshly checked out baseline is in.
    /// Demanding them here made a multi-target project uncommittable on any
    /// machine that had imported only one of its targets. The reference is still
    /// checked for confinement; only materialisation is left to the target's own
    /// import, which treats a missing object as stale and rebuilds it.
    fn validate_manifest_outputs(&self, target_key: &str, manifest: &ImportManifest) -> Result<(), AssetRegistryError> {
        let written = self.written_targets.contains(target_key);
        let check = |digest: &Sha256Digest, source_key: &str| -> Result<(), AssetRegistryError> {
            let (stage, result) = if written {
                (
                    "object materialisation",
                    validated_object_path(&self.layout.live_root, digest, &*self.hash_object),
                )
            } else {
                (
                    "object reference validation",
                    validate_object_reference(&self.layout.live_root, digest),
                )
            };
            result
                .map(|_| ())
                .map_err(|cause| AssetRegistryError::ManifestOutputRejected {
                    object_path: self.layout.object(digest).into_boxed_path(),
                    stage,
                    target_role: manifest.target().role().as_str(),
                    target_key: target_key.into(),
                    source_key: source_key.into(),
                    object_sha256: digest.as_str().into(),
                    cause: Box::new(cause),
                })
        };
        for record in manifest.all_records() {
            let source_key = record.action.primary().source_key().as_str();
            for output in &record.outputs {
                check(&output.object_sha256, source_key)?;
            }
        }
        for compiled in manifest.compiled_outputs() {
            let Some(digest) = compiled.state.object_sha256() else {
                continue;
            };
            let source_key = manifest
                .record_for_output(compiled.asset_id)
                .map_or("<compiled>", |record| record.action.primary().source_key().as_str());
            check(digest, source_key)?;
        }
        if let Some(library) = manifest.shader_library() {
            check(&library.object_sha256, "<shader_library>")?;
        }
        Ok(())
    }

    pub(super) fn stage_generation(
        &self,
        generation_sha256: &Sha256Digest,
        descriptor: &GenerationFile,
        registry_source: &str,
        manifests: &[(String, String)],
    ) -> Result<PathBuf, AssetRegistryError> {
        let generation = self.staging_root.join("generation").join(generation_sha256.as_str());
        let manifest_dir = generation.join(MANIFESTS_DIR);
        create_confined_directory(&self.layout.project_root, &manifest_dir)?;
        write_exclusive(&generation.join(GENERATION_FILE), &descriptor.canonical_bytes()?)?;
        write_exclusive(&generation.join(REGISTRY_FILE), registry_source.as_bytes())?;
        for (target_key, source) in manifests {
            write_exclusive(&manifest_dir.join(format!("{target_key}.toml")), source.as_bytes())?;
        }
        sync_directory(&manifest_dir)?;
        sync_directory(&generation)?;
        Ok(generation)
    }

    /// Move `staged_generation` into the store. False when the store holds a
    /// generation of that digest: it stays as it is, for the caller to load
    /// before relying on it.
    pub(super) fn publish_generation(
        &mut self,
        generation_sha256: &Sha256Digest,
        staged_generation: &Path,
    ) -> Result<bool, AssetRegistryError> {
        create_confined_directory(&self.layout.project_root, &self.layout.generations())?;
        let destination = self.layout.generation(generation_sha256);
        if optional_metadata(&destination)?.is_some() {
            return Ok(false);
        }
        std::fs::rename(staged_generation, &destination)?;
        self.published_generation_sha256 = Some(generation_sha256.clone());
        if let Err(error) = sync_directory(&self.layout.generations()) {
            return Err(self.rollback_unactivated_generation(generation_sha256, true, error));
        }
        Ok(true)
    }

    fn rollback_unactivated_generation(
        &mut self,
        generation_sha256: &Sha256Digest,
        published: bool,
        cause: AssetRegistryError,
    ) -> AssetRegistryError {
        if !published {
            return cause;
        }
        let generation = self.layout.generation(generation_sha256);
        let cleanup = std::fs::remove_dir_all(&generation)
            .map_err(AssetRegistryError::from)
            .and_then(|_| sync_directory(&self.layout.generations()));
        match cleanup {
            Ok(()) => {
                self.published_generation_sha256 = None;
                cause
            }
            Err(cleanup) => AssetRegistryError::Import(format!(
                "{cause}; failed to remove unactivated generation {}: {cleanup}",
                generation.display()
            )),
        }
    }

    pub(super) fn remove_published_generation_after_rollback(&mut self) -> Result<(), AssetRegistryError> {
        let Some(generation_sha256) = self.published_generation_sha256.as_ref() else {
            return Ok(());
        };
        let current = load_current(&self.layout)?;
        if current.generation_sha256() == Some(generation_sha256) {
            return Err(AssetRegistryError::Import(format!(
                "cannot remove rolled-back generation '{}' while project import HEAD references it",
                generation_sha256
            )));
        }
        let generation = self.layout.generation(generation_sha256);
        match std::fs::remove_dir_all(&generation) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        #[cfg(test)]
        if self
            .commit_fault
            .compare_exchange(
                ProjectImportCommitFault::PublishedGenerationRemoval as u8,
                0,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            return Err(AssetRegistryError::Import(
                "injected failure after rolled-back generation removal".to_string(),
            ));
        }
        sync_directory(&self.layout.generations())?;
        self.published_generation_sha256 = None;
        Ok(())
    }

    fn fail_after_generation_publication(&self) -> Result<(), AssetRegistryError> {
        #[cfg(test)]
        if self
            .commit_fault
            .compare_exchange(
                ProjectImportCommitFault::AfterGenerationPublication as u8,
                0,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            return Err(AssetRegistryError::Import(
                "injected failure after generation publication".to_string(),
            ));
        }
        Ok(())
    }

    fn write_head(&self, generation_sha256: &Sha256Digest) -> Result<(), (AssetRegistryError, bool)> {
        let head = HeadFile::new(generation_sha256.clone());
        let staged_head = self.staging_root.join(format!("HEAD-{}", AssetId::new()));
        let head_bytes = head.canonical_bytes().map_err(|error| (error, false))?;
        write_exclusive(&staged_head, &head_bytes).map_err(|error| (error, false))?;
        let destination = self.layout.head();
        match std::fs::symlink_metadata(&destination) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => {
                return Err((
                    AssetRegistryError::Import(format!(
                        "project import HEAD {} is not a regular file",
                        destination.display()
                    )),
                    false,
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err((error.into(), false)),
        }
        replace_file(&staged_head, &destination).map_err(|error| (error.into(), false))?;
        #[cfg(test)]
        if self
            .commit_fault
            .compare_exchange(
                ProjectImportCommitFault::AfterHeadReplacement as u8,
                0,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            return Err((
                AssetRegistryError::Import("injected failure after project import HEAD replacement".to_string()),
                true,
            ));
        }
        sync_directory(&self.layout.live_root).map_err(|error| (error, true))
    }

    fn remove_head(&self) -> Result<(), (AssetRegistryError, bool)> {
        let destination = self.layout.head();
        match std::fs::symlink_metadata(&destination) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => {
                return Err((
                    AssetRegistryError::Import(format!(
                        "project import HEAD {} is not a regular file",
                        destination.display()
                    )),
                    false,
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err((error.into(), false)),
        }
        std::fs::remove_file(&destination).map_err(|error| (error.into(), false))?;
        sync_directory(&self.layout.live_root).map_err(|error| (error, true))
    }
}

fn display_generation(generation_sha256: Option<&Sha256Digest>) -> &str {
    generation_sha256.map_or("none", Sha256Digest::as_str)
}
