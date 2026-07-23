use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::error::AssetRegistryError;
use crate::importer_settings::{ImporterSettings, ImporterSettingsSchema};
use crate::target::ImportTarget;
use crate::uri::AssetKey;

/// Context passed to importers when they execute.
pub struct ImportContext {
    pub asset_id: AssetId,
    pub source_path: String,
    pub cache_dir: String,
    pub dependencies: Vec<AssetId>,
    pub asset_dir: Option<String>,
    pub source_relative_path: Option<String>,
    pub asset_ids_by_path: HashMap<String, AssetId>,
    /// Extra files contributing to the composite input fingerprint.
    pub fingerprint_inputs: Vec<PathBuf>,
    pub settings: ImporterSettings,
    pub target: ImportTarget,
}

/// Default cache file path for `asset_id` under `cache_dir`, keyed by the exact target.
///
/// Importers use this as an output starting point and may choose another
/// extension. Consumers resolve the exact emitted path from `ImportManifest`.
pub fn target_cache_path(cache_dir: &Path, target: &ImportTarget, asset_id: AssetId) -> PathBuf {
    cache_dir
        .join(target.cache_key())
        .join(format!("{asset_id}.bin"))
}

/// The editor-facing import cache root for a project:
/// `{project_root}/.acacia-cache/imports`.
///
/// A project has TWO import-cache layouts under `.acacia-cache/`, and they are
/// intentionally distinct:
///
/// - This one, `.acacia-cache/imports/<profile>/<artifact>` plus the manifest at
///   [`project_import_manifest_path`], is written by the `acacia import` and
///   `acacia import-model` CLIs and the editor's import watcher, and read by
///   everything editor-facing (thumbnails, viewport, play mode, node-instance
///   expansion).
/// - Packed game builds use a separate cache owned by `acacia-build`
///   (`.acacia-cache/<profile>/...`, `BuildContext::cache_dir`), re-imported
///   per build target. The two never share files.
///
/// Every writer and reader of the editor-facing cache must derive its root
/// from this helper (and per-asset files via [`target_cache_path`]) so the
/// layout cannot drift between them.
pub fn project_import_cache_dir(project_root: &Path) -> PathBuf {
    project_root.join(".acacia-cache").join("imports")
}

/// The import manifest of the editor-facing import cache:
/// `{project_root}/.acacia-cache/imports/import.manifest`. See
/// [`project_import_cache_dir`] for the layout contract.
pub fn project_import_manifest_path(project_root: &Path) -> PathBuf {
    project_import_cache_dir(project_root).join("import.manifest")
}

impl ImportContext {
    /// Construct an `ImportContext` with empty inputs and the editor host target.
    pub fn new(
        asset_id: AssetId,
        source_path: impl Into<String>,
        cache_dir: impl Into<String>,
        settings: ImporterSettings,
    ) -> Self {
        Self {
            asset_id,
            source_path: source_path.into(),
            cache_dir: cache_dir.into(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: HashMap::new(),
            fingerprint_inputs: Vec::new(),
            settings,
            target: ImportTarget::default(),
        }
    }

    /// Record an additional input file that should be hashed into the
    /// composite input fingerprint. Editing this file must trigger a
    /// reimport on the next run.
    pub fn add_fingerprint_input(&mut self, path: PathBuf) {
        if !self.fingerprint_inputs.contains(&path) {
            self.fingerprint_inputs.push(path);
        }
    }

    /// Cache file path for `asset_id`, keyed by the exact target so different
    /// target configurations do not collide. Subassets resolve to
    /// the same target directory.
    pub fn cache_path(&self, asset_id: AssetId) -> String {
        target_cache_path(Path::new(&self.cache_dir), &self.target, asset_id)
            .to_string_lossy()
            .to_string()
    }

    pub fn subasset_id(&self, fragment: &str) -> AssetId {
        if let Some(source_relative_path) = self.source_relative_path.as_deref() {
            if let Ok(key) =
                AssetKey::project(source_relative_path).and_then(|key| key.with_subasset(fragment))
            {
                if let Some(asset_id) = self.asset_ids_by_path.get(key.as_str()) {
                    return *asset_id;
                }
            }
        }

        AssetId::subasset(self.asset_id, fragment)
    }

    pub fn resolve_asset_reference(&self, reference: &str) -> Option<AssetId> {
        if let Ok(asset_id) = reference.parse::<AssetId>() {
            return Some(asset_id);
        }

        let key = AssetKey::parse(reference).ok()?;
        self.asset_ids_by_path.get(key.as_str()).copied()
    }
}

#[derive(Debug, Clone)]
pub struct ImportOutput {
    pub asset_id: AssetId,
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: String,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
}

pub struct ImportResult {
    pub outputs: Vec<ImportOutput>,
}

impl ImportResult {
    pub fn single(
        asset_id: AssetId,
        type_name: impl Into<String>,
        output_path: impl Into<String>,
        output_hash: impl Into<String>,
        dependencies: Vec<AssetId>,
    ) -> Self {
        Self {
            outputs: vec![ImportOutput {
                asset_id,
                subasset: None,
                type_name: type_name.into(),
                output_path: output_path.into(),
                output_hash: output_hash.into(),
                dependencies,
            }],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImportStage {
    Source,
    Aggregate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImporterMetadata {
    pub id: String,
    pub algorithm_version: String,
    pub package: String,
    pub extensions: Vec<String>,
    pub stage: ImportStage,
}

impl ImporterMetadata {
    pub fn new<I, E>(
        id: impl Into<String>,
        algorithm_version: impl Into<String>,
        package: impl Into<String>,
        extensions: I,
        stage: ImportStage,
    ) -> Self
    where
        I: IntoIterator<Item = E>,
        E: AsRef<str>,
    {
        Self {
            id: id.into(),
            algorithm_version: algorithm_version.into(),
            package: package.into(),
            extensions: extensions
                .into_iter()
                .map(|extension| extension.as_ref().to_owned())
                .collect(),
            stage,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportAnalysis {
    pub fingerprint_inputs: Vec<PathBuf>,
    pub claimed_sources: Vec<PathBuf>,
}

/// An importer transforms a single source file into one or more typed assets.
pub trait Importer: Send + Sync + 'static {
    fn metadata(&self) -> ImporterMetadata;

    fn settings_schema(&self) -> ImporterSettingsSchema;

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError>;

    fn analyze(
        &self,
        _source: &Path,
        _asset_dir: &Path,
        _settings: &ImporterSettings,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::default())
    }

    /// Source-sensitive logic salt mixed into the composite input fingerprint.
    ///
    fn fingerprint_salt(&self, _source: &Path) -> Result<String, AssetRegistryError> {
        Ok(self.metadata().algorithm_version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct CopyImporter;

    impl Importer for CopyImporter {
        fn metadata(&self) -> ImporterMetadata {
            ImporterMetadata::new(
                "test-copy",
                "1",
                "acacia-core",
                ["bin", "raw"],
                ImportStage::Source,
            )
        }

        fn settings_schema(&self) -> ImporterSettingsSchema {
            ImporterSettingsSchema::empty()
        }

        fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
            let source = std::fs::read(&ctx.source_path)?;
            let output_path = format!("{}/{}.out", ctx.cache_dir, ctx.asset_id);
            std::fs::create_dir_all(&ctx.cache_dir)?;
            let mut f = std::fs::File::create(&output_path)?;
            f.write_all(&source)?;
            let output_hash = crate::hash::hash_bytes(&source);
            Ok(ImportResult::single(
                ctx.asset_id,
                "BinaryAsset",
                output_path,
                output_hash,
                ctx.dependencies.clone(),
            ))
        }
    }

    #[test]
    fn copy_importer_compiles_and_can_be_instantiated() {
        let importer = CopyImporter;
        assert_eq!(importer.metadata().extensions, &["bin", "raw"]);
        let _: &dyn Importer = &importer;
    }

    #[test]
    fn importer_declares_metadata() {
        let importer = CopyImporter;
        assert_eq!(importer.metadata().id, "test-copy");
        assert_eq!(importer.metadata().algorithm_version, "1");
        assert_eq!(importer.metadata().package, "acacia-core");
        assert_eq!(importer.metadata().stage, ImportStage::Source);
    }

    #[test]
    fn importer_default_fingerprint_salt_is_algorithm_version() {
        let importer = CopyImporter;
        assert_eq!(
            importer
                .fingerprint_salt(Path::new("/tmp/source.bin"))
                .unwrap(),
            "1"
        );
    }

    #[test]
    fn importer_default_analysis_is_empty() {
        let importer = CopyImporter;
        let analysis = importer
            .analyze(
                Path::new("/tmp/anything.bin"),
                Path::new("/tmp"),
                &importer.settings_schema().defaults(),
            )
            .unwrap();
        assert_eq!(analysis, ImportAnalysis::default());
    }

    #[test]
    fn import_context_can_be_created() {
        let ctx = ImportContext::new(
            AssetId::new(),
            "assets/test.bin",
            ".acacia-cache",
            ImporterSettings::empty(),
        );
        assert_eq!(ctx.source_path, "assets/test.bin");
        assert_eq!(ctx.cache_dir, ".acacia-cache");
        assert!(ctx.dependencies.is_empty());
        assert!(ctx.fingerprint_inputs.is_empty());
        assert_eq!(ctx.target.role(), crate::ImportRole::Editor);
    }

    #[test]
    fn import_context_cache_path_includes_target_directory() {
        let id = AssetId::new();
        let ctx = ImportContext::new(id, "src.bin", "/tmp/cache", ImporterSettings::empty());
        let path = ctx.cache_path(id);
        assert!(
            path.contains(&format!("/{}/", ctx.target.cache_key())),
            "cache path must contain the exact target key: {path}"
        );
    }

    #[test]
    fn target_cache_path_joins_dir_target_and_id() {
        let id = AssetId::new();
        let target = ImportTarget::standard("android", crate::ImportRole::Client).unwrap();
        let path = target_cache_path(Path::new("/tmp/cache"), &target, id);
        assert_eq!(
            path,
            PathBuf::from(format!(
                "/tmp/cache/p7_android-a7_aarch64-rclient-fastc-m2048/{id}.bin"
            )),
            "helper must join the cache root, exact target key, and asset id"
        );
    }

    /// Pins the on-disk layout of the editor-facing import cache. Everything
    /// that reads or writes it goes through these helpers, so this literal
    /// assertion is the one place the layout is spelled out.
    #[test]
    fn project_import_cache_layout_is_pinned() {
        let root = Path::new("/proj");
        assert_eq!(
            project_import_cache_dir(root),
            PathBuf::from("/proj/.acacia-cache/imports")
        );
        assert_eq!(
            project_import_manifest_path(root),
            PathBuf::from("/proj/.acacia-cache/imports/import.manifest")
        );
        let id = AssetId::new();
        assert_eq!(
            target_cache_path(
                &project_import_cache_dir(root),
                &ImportTarget::default(),
                id
            ),
            project_import_cache_dir(root)
                .join(ImportTarget::default().cache_key())
                .join(format!("{id}.bin"))
        );
    }

    #[test]
    fn import_context_cache_path_delegates_to_helper() {
        let id = AssetId::new();
        let ctx = ImportContext::new(id, "src.bin", "/tmp/cache", ImporterSettings::empty());
        assert_eq!(
            ctx.cache_path(id),
            target_cache_path(Path::new("/tmp/cache"), &ctx.target, id)
                .to_string_lossy()
                .to_string(),
            "cache_path must be identical to the shared join"
        );
    }

    #[test]
    fn import_context_add_fingerprint_input_records_dedup() {
        let mut ctx = ImportContext::new(
            AssetId::new(),
            "src.bin",
            "/tmp/cache",
            ImporterSettings::empty(),
        );
        let path = PathBuf::from("src.bin.spriteimport");
        ctx.add_fingerprint_input(path.clone());
        ctx.add_fingerprint_input(path.clone());
        assert_eq!(ctx.fingerprint_inputs.len(), 1);
        assert_eq!(ctx.fingerprint_inputs[0], path);
    }

    #[test]
    fn import_context_reuses_registered_subasset_id_for_source_fragment() {
        let source_id = AssetId::new();
        let registered_subasset_id = AssetId::new();
        let mut ctx = ImportContext::new(
            source_id,
            "/project/assets/sprites/agent.png",
            "/tmp/cache",
            ImporterSettings::empty(),
        );
        ctx.source_relative_path = Some("sprites/agent.png".to_string());
        ctx.asset_ids_by_path.insert(
            "project://assets/sprites/agent.png#sprite/idle_down_0".to_string(),
            registered_subasset_id,
        );

        assert_eq!(
            ctx.subasset_id("sprite/idle_down_0"),
            registered_subasset_id
        );
        assert_eq!(
            ctx.subasset_id("sprite/new_frame"),
            AssetId::subasset(source_id, "sprite/new_frame")
        );
    }

    #[test]
    fn import_context_reuses_registered_subasset_id_for_canonical_key() {
        let source_id = AssetId::new();
        let registered_subasset_id = AssetId::new();
        let mut ctx = ImportContext::new(
            source_id,
            "/project/assets/hero.multi",
            "/tmp/cache",
            ImporterSettings::empty(),
        );
        ctx.source_relative_path = Some("hero.multi".to_string());
        ctx.asset_ids_by_path.insert(
            "project://assets/hero.multi#material/0.acaciadata".to_string(),
            registered_subasset_id,
        );

        assert_eq!(
            ctx.subasset_id("material/0.acaciadata"),
            registered_subasset_id
        );
    }

    #[test]
    fn import_context_resolves_only_canonical_asset_references() {
        let texture_id = AssetId::new();
        let mut ctx = ImportContext::new(
            AssetId::new(),
            "/project/assets/models/hero.fbx",
            ".acacia-cache",
            ImporterSettings::empty(),
        );
        ctx.asset_dir = Some("/project".to_string());
        ctx.source_relative_path = Some("assets/models/hero.fbx".to_string());
        ctx.asset_ids_by_path
            .insert("project://assets/textures/hair.png".to_string(), texture_id);

        assert_eq!(
            ctx.resolve_asset_reference("project://assets/textures/hair.png"),
            Some(texture_id)
        );
        assert_eq!(
            ctx.resolve_asset_reference("/project/assets/textures/hair.png"),
            None
        );
        assert_eq!(
            ctx.resolve_asset_reference("assets/textures/hair.png"),
            None
        );
        assert_eq!(ctx.resolve_asset_reference("textures/hair.png"), None);
        assert_eq!(
            ctx.resolve_asset_reference(&texture_id.to_string()),
            Some(texture_id)
        );
    }
}
