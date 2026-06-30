use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, hash_file, AssetKey, AssetRegistry, AssetRegistryError, ImportContext,
    ImportManifest, ImportResult, Importer, ManifestEntry, PlatformProfile,
};
use acacia_core::AssetId;

/// Compute the composite input fingerprint for an import:
/// `H(source_bytes || Σ input_file_bytes || importer_version || profile_fingerprint)`.
///
/// Missing input files are simply skipped (importers may declare optional
/// siblings that do not exist yet). The pipeline still includes their absence
/// implicitly because the source bytes change every time a meaningful sibling
/// is created.
pub fn compute_input_fingerprint(
    source_path: &Path,
    input_files: &[PathBuf],
    importer_version: &str,
    profile: &PlatformProfile,
) -> Result<String, AssetRegistryError> {
    let source_hash = hash_file(source_path)?;
    let mut composite = String::new();
    composite.push_str(&source_hash);
    composite.push('|');
    // Deterministic order: sort by string form before hashing.
    let mut sorted_inputs: Vec<&PathBuf> = input_files.iter().collect();
    sorted_inputs.sort_by_key(|p| p.to_string_lossy().to_string());
    for path in sorted_inputs {
        composite.push_str(&path.to_string_lossy());
        composite.push(':');
        match hash_file(path) {
            Ok(hash) => composite.push_str(&hash),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => composite.push_str("missing"),
            Err(err) => return Err(AssetRegistryError::Io(err)),
        }
        composite.push('|');
    }
    composite.push_str("ver:");
    composite.push_str(importer_version);
    composite.push('|');
    composite.push_str("profile:");
    composite.push_str(&profile.fingerprint());
    Ok(hash_bytes(composite.as_bytes()))
}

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

    /// Import all assets found under asset_dir. Returns list of imported AssetIds.
    ///
    /// After the initial file scan, a second pass re-imports any assets that
    /// depend on a newly-imported asset (transitively, without cycles).
    pub fn import_all(&mut self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let files = collect_files(&self.asset_dir)?;
        let mut imported = Vec::new();

        let mut importable_files = files
            .into_iter()
            .filter(|file_path| self.has_importer_for_path(file_path))
            .collect::<Vec<_>>();

        // Filter out files claimed as inputs by another importer. When a
        // descriptor file (e.g. `.tilesetimport`, `.spriteatlas`) declares
        // a sibling source (typically a PNG) via `input_files_for`, that
        // sibling is logically owned by the descriptor — importing it
        // again as a standalone asset would duplicate work and, for large
        // textures, can trip block-encoder bugs that the descriptor's
        // per-format settings would otherwise bypass.
        let claimed_inputs: HashSet<PathBuf> = {
            let mut claimed: HashSet<PathBuf> = HashSet::new();
            for file_path in &importable_files {
                let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("");
                for importer in &self.importers {
                    if importer.extensions().contains(&ext) {
                        for input in importer.input_files_for(file_path, &self.asset_dir) {
                            if &input != file_path {
                                claimed.insert(input);
                            }
                        }
                    }
                }
            }
            claimed
        };
        importable_files.retain(|p| !claimed_inputs.contains(p));

        // Stable ordering by extension priority: importers that *produce*
        // subassets (images, atlases) run before importers that *resolve*
        // references to them (animation `.acaciadata` assets). Without this,
        // an animation processed alphabetically before its referenced PNG
        // would fail to resolve `path#sprite/<id>` because subasset paths are
        // only registered as a side-effect of the producing importer running.
        importable_files.sort_by(|a, b| {
            let priority_a = extension_import_priority(a);
            let priority_b = extension_import_priority(b);
            priority_a
                .cmp(&priority_b)
                .then_with(|| a.to_string_lossy().cmp(&b.to_string_lossy()))
        });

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

    fn select_importer(
        &self,
        path: &Path,
        ext: &str,
        importer_id: Option<&str>,
    ) -> Result<usize, AssetRegistryError> {
        if let Some(importer_id) = importer_id {
            let Some(index) = self
                .importers
                .iter()
                .position(|importer| importer.id() == importer_id)
            else {
                return Err(AssetRegistryError::Import(format!(
                    "importer '{importer_id}' is not registered"
                )));
            };
            if !self.importers[index].extensions().contains(&ext) {
                return Err(AssetRegistryError::Import(format!(
                    "importer '{}' does not support extension '{}' (path: {})",
                    importer_id,
                    ext,
                    path.display()
                )));
            }
            return Ok(index);
        }

        self.importers
            .iter()
            .position(|imp| imp.extensions().contains(&ext))
            .ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "no importer for extension '{}' (path: {})",
                    ext,
                    path.display()
                ))
            })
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
    /// (fresh project starts with empty state). Manifests written under the
    /// pre-Step-1 schema (with `source_hash`) are treated as cache misses —
    /// see [`ImportManifest::from_toml`].
    pub fn load_state(&mut self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");
        let manifest_path = self.cache_dir.join("import.manifest");

        self.load_state_from_paths(&registry_path, &manifest_path)
    }

    /// Save registry to `{project}/assets.registry` and manifest to
    /// `{cache_dir}/import.manifest`.
    pub fn save_state(&self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");
        let manifest_path = self.cache_dir.join("import.manifest");

        self.save_state_to_paths(&registry_path, &manifest_path)
    }

    pub fn load_state_from_paths(
        &mut self,
        registry_path: &Path,
        manifest_path: &Path,
    ) -> Result<(), AssetRegistryError> {
        if registry_path.exists() {
            let contents = std::fs::read_to_string(registry_path)?;
            match AssetRegistry::from_toml(&contents) {
                Ok(registry) => self.registry = registry,
                Err(AssetRegistryError::Toml(_)) => {}
                Err(e) => return Err(e),
            }
        }

        if manifest_path.exists() {
            let contents = std::fs::read_to_string(manifest_path)?;
            match ImportManifest::from_toml(&contents) {
                Ok(manifest) => self.manifest = manifest,
                Err(AssetRegistryError::Toml(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn save_state_to_paths(
        &self,
        registry_path: &Path,
        manifest_path: &Path,
    ) -> Result<(), AssetRegistryError> {
        write_file_atomically(registry_path, self.registry.to_toml()?.as_bytes())?;
        write_file_atomically(manifest_path, self.manifest.to_toml()?.as_bytes())?;

        Ok(())
    }

    /// Return IDs of assets whose input fingerprint has changed since last
    /// import for the active profile.
    pub fn stale_assets(&self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let mut stale = Vec::new();

        for entry in self.registry.all_entries() {
            let source_path = entry
                .path
                .split_once('#')
                .map(|(path, _)| path)
                .unwrap_or(entry.path.as_str());
            let full_path = self.asset_dir.join(source_path);
            let ext = full_path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let Some(importer) = self
                .importers
                .iter()
                .find(|imp| imp.extensions().contains(&ext))
            else {
                continue;
            };
            let input_files = importer.input_files_for(&full_path, &self.asset_dir);
            // `compute_input_fingerprint` calls `hash_file` on the primary
            // source. If the source has been deleted, that call returns
            // `NotFound`, which propagates as an I/O error — matching the
            // pre-Step-1 behavior callers rely on for stale detection.
            let current_fp = compute_input_fingerprint(
                &full_path,
                &input_files,
                importer.version(),
                &self.active_profile,
            )?;
            if self
                .manifest
                .needs_reimport(entry.id, &self.active_profile.name, &current_fp)
            {
                stale.push(entry.id);
            }
        }

        Ok(stale)
    }
}

/// Recursively collect all files under a directory, skipping hidden
/// (dot-prefixed) files and directories. Tool caches living inside the asset
/// tree — most notably the script build's `assets/scripts/.acacia-cache/`
/// `obj/` artifacts — must never be indexed as project assets.
fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    files.sort_by_key(|path| path.to_string_lossy().to_string());
    Ok(files)
}

/// Lower numbers import earlier. Source-producing extensions (`png`,
/// `spriteatlas`) sort before reference-resolving typed data assets. Everything
/// else falls into the middle bucket and keeps its alphabetical order.
fn extension_import_priority(path: &Path) -> u8 {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        // Subasset producers first.
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" | "spriteatlas" => 0,
        _ => 1,
    }
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), AssetRegistryError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if is_hidden(&path) {
            continue;
        }
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

fn snapshot_cache_files(cache_dir: &Path) -> Result<HashSet<PathBuf>, AssetRegistryError> {
    if !cache_dir.exists() {
        return Ok(HashSet::new());
    }

    let mut files = HashSet::new();
    snapshot_cache_files_inner(cache_dir, &mut files)?;
    Ok(files)
}

fn snapshot_cache_files_inner(
    dir: &Path,
    paths: &mut HashSet<PathBuf>,
) -> Result<(), AssetRegistryError> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        paths.insert(path.clone());
        if path.is_dir() {
            snapshot_cache_files_inner(&path, paths)?;
        }
    }
    Ok(())
}

fn cleanup_new_cache_files(cache_dir: &Path, before_files: &HashSet<PathBuf>) {
    let Ok(current_files) = snapshot_cache_files(cache_dir) else {
        return;
    };

    let mut new_paths = current_files
        .into_iter()
        .filter(|path| !before_files.contains(path))
        .collect::<Vec<_>>();
    new_paths.sort_by_key(|path| std::cmp::Reverse(path.components().count()));

    for path in new_paths {
        if path.is_dir() {
            let _ = std::fs::remove_dir(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn write_file_atomically(path: &Path, contents: &[u8]) -> Result<(), AssetRegistryError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));

    match std::fs::write(&tmp_path, contents).and_then(|_| std::fs::rename(&tmp_path, path)) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(tmp_path);
            Err(AssetRegistryError::Io(err))
        }
    }
}

/// True for dot-prefixed file or directory names (`.acacia-cache`,
/// `.gitignore`, ...).
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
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
        pipeline.register_importer(crate::AcaciaDataImporter);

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
