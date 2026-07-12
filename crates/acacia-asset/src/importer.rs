use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use acacia_core::AssetId;

use crate::error::AssetRegistryError;
use crate::profile::PlatformProfile;
use crate::uri::AssetKey;

/// Context passed to importers when they execute. Carries the resolution
/// metadata (source path, cache directory) plus the mutable state importers
/// produce (asset dependencies, additional input files).
///
/// New (Step 1) fields:
/// - `input_files`: well-known sibling files (e.g. `.spriteimport`) or
///   glob-resolved sources that contribute to the composite input fingerprint.
///   Importers append to it via [`add_input_file`].
/// - `active_profile`: the platform profile the pipeline is currently importing
///   for. Importers consume per-platform overrides via this profile, and the
///   pipeline uses its `name` to key the cache directory.
pub struct ImportContext {
    pub asset_id: AssetId,
    pub source_path: String,
    pub cache_dir: String,
    pub dependencies: Vec<AssetId>,
    pub asset_dir: Option<String>,
    pub source_relative_path: Option<String>,
    pub asset_ids_by_path: HashMap<String, AssetId>,
    /// Extra input files contributing to the composite input fingerprint.
    /// Populated by importers via [`add_input_file`] and by the pipeline
    /// before [`Importer::import`] runs (from [`Importer::input_files_for`]).
    pub input_files: Vec<PathBuf>,
    /// The active platform profile for this import.
    pub active_profile: PlatformProfile,
}

/// Cache file path for `asset_id` under `cache_dir`, keyed by `profile_name`:
/// `{cache_dir}/{profile_name}/{asset_id}.bin`.
///
/// This is the single canonical join for per-profile import-cache artifacts.
/// [`ImportContext::cache_path`] routes through it, and out-of-pipeline readers
/// that need to locate a cached import output by id (for example the editor's
/// node-instance resolver, which reads an imported model's `node.acacia`
/// sub-asset) call it directly rather than re-deriving the layout.
pub fn profile_cache_path(cache_dir: &Path, profile_name: &str, asset_id: AssetId) -> PathBuf {
    cache_dir.join(profile_name).join(format!("{asset_id}.bin"))
}

/// The editor-facing import cache root for a project:
/// `{project_root}/.acacia-cache/imports`.
///
/// A project has TWO import-cache layouts under `.acacia-cache/`, and they are
/// intentionally distinct:
///
/// - This one, `.acacia-cache/imports/<profile>/<id>.bin` plus the manifest at
///   [`project_import_manifest_path`], is written by the `acacia import` and
///   `acacia import-model` CLIs and the editor's import watcher, and read by
///   everything editor-facing (thumbnails, viewport, play mode, node-instance
///   expansion).
/// - Packed game builds use a separate cache owned by `acacia-build`
///   (`.acacia-cache/<profile>/...`, `BuildContext::cache_dir`), re-imported
///   per build target. The two never share files.
///
/// Every writer and reader of the editor-facing cache must derive its root
/// from this helper (and per-asset files via [`profile_cache_path`]) so the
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
    /// Construct an `ImportContext` with the new fields defaulted to empty
    /// inputs and the `desktop` platform profile. Useful for tests and
    /// single-file importer entry points that do not need profile customization.
    pub fn new(
        asset_id: AssetId,
        source_path: impl Into<String>,
        cache_dir: impl Into<String>,
    ) -> Self {
        Self {
            asset_id,
            source_path: source_path.into(),
            cache_dir: cache_dir.into(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: HashMap::new(),
            input_files: Vec::new(),
            active_profile: PlatformProfile::default(),
        }
    }

    /// Record an additional input file that should be hashed into the
    /// composite input fingerprint. Editing this file must trigger a
    /// reimport on the next run.
    pub fn add_input_file(&mut self, path: PathBuf) {
        if !self.input_files.contains(&path) {
            self.input_files.push(path);
        }
    }

    /// Cache file path for `asset_id`, keyed by the active platform profile so
    /// `desktop` and `mobile` builds do not collide. Subassets resolve to
    /// the same per-profile directory.
    pub fn cache_path(&self, asset_id: AssetId) -> String {
        profile_cache_path(
            Path::new(&self.cache_dir),
            &self.active_profile.name,
            asset_id,
        )
        .to_string_lossy()
        .to_string()
    }

    pub fn subasset_id(&self, fragment: &str) -> AssetId {
        if let Some(source_relative_path) = self.source_relative_path.as_deref() {
            let mut candidates = vec![format!("{source_relative_path}#{fragment}")];
            if let Some(without_assets) = source_relative_path.strip_prefix("assets/") {
                candidates.push(format!("{without_assets}#{fragment}"));
            } else {
                candidates.push(format!("assets/{source_relative_path}#{fragment}"));
            }

            for subasset_path in candidates {
                if let Some(asset_id) = self.asset_ids_by_path.get(&subasset_path) {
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

        for candidate in self.asset_reference_candidates(reference) {
            if let Some(asset_id) = self.asset_ids_by_path.get(&candidate) {
                return Some(*asset_id);
            }
        }

        None
    }

    fn asset_reference_candidates(&self, reference: &str) -> Vec<String> {
        let mut candidates = Vec::new();
        let normalized = reference.trim().replace('\\', "/");
        if normalized.is_empty() {
            return candidates;
        }

        // Split off any fragment so filesystem-style path normalization can
        // operate on the path while preserving exact subasset references.
        let (path_only, fragment) = match normalized.split_once('#') {
            Some((p, f)) => (p.to_string(), Some(f.to_string())),
            None => (normalized.clone(), None),
        };

        let push_with_fragment = |candidates: &mut Vec<String>, candidate: String| {
            if let Some(fragment) = fragment.as_deref() {
                push_unique_candidate(candidates, format!("{candidate}#{fragment}"));
            } else {
                push_unique_candidate(candidates, candidate);
            }
        };

        if let Ok(key) = AssetKey::parse(normalized.clone()) {
            let mut candidate = key.path_without_scheme().to_string();
            if let Some(key_fragment) = key.fragment() {
                candidate.push('#');
                candidate.push_str(key_fragment);
            }
            push_unique_candidate(&mut candidates, candidate);
        }

        if let Some(relative) = absolute_asset_relative_path(&path_only, self.asset_dir.as_deref())
        {
            push_with_fragment(&mut candidates, relative);
        }

        if let Some(relative) = normalize_relative_asset_path(&path_only) {
            push_with_fragment(&mut candidates, relative);
        }

        if let Some(source_relative_path) = self.source_relative_path.as_deref() {
            if let Some(parent) = source_relative_parent(source_relative_path) {
                if let Some(relative) = join_relative_asset_path(&parent, &path_only) {
                    push_with_fragment(&mut candidates, relative);
                }
            }
        }

        candidates
    }
}

fn push_unique_candidate(candidates: &mut Vec<String>, candidate: String) {
    if !candidate.is_empty() && !candidates.contains(&candidate) {
        candidates.push(candidate);
    }
}

fn absolute_asset_relative_path(reference: &str, asset_dir: Option<&str>) -> Option<String> {
    let path = Path::new(reference);
    if !path.is_absolute() {
        return None;
    }
    let asset_dir = asset_dir?;
    let relative = path.strip_prefix(asset_dir).ok()?;
    normalize_pathbuf(relative)
}

fn source_relative_parent(source_relative_path: &str) -> Option<String> {
    let path = Path::new(source_relative_path);
    path.parent()
        .and_then(normalize_pathbuf)
        .filter(|path| !path.is_empty())
}

fn join_relative_asset_path(base: &str, reference: &str) -> Option<String> {
    let reference_path = Path::new(reference);
    if reference_path.is_absolute() {
        return None;
    }
    let mut path = PathBuf::from(base);
    path.push(reference_path);
    normalize_pathbuf(&path)
}

fn normalize_relative_asset_path(reference: &str) -> Option<String> {
    let path = Path::new(reference);
    if path.is_absolute() {
        return None;
    }
    normalize_pathbuf(path)
}

fn normalize_pathbuf(path: &Path) -> Option<String> {
    let mut out = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => out.push(part.to_string_lossy().to_string()),
            Component::ParentDir => {
                out.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out.join("/"))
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
    pub output_path: String,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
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
        let output_path = output_path.into();
        let output_hash = output_hash.into();
        Self {
            output_path: output_path.clone(),
            output_hash: output_hash.clone(),
            dependencies: dependencies.clone(),
            outputs: vec![ImportOutput {
                asset_id,
                subasset: None,
                type_name: type_name.into(),
                output_path,
                output_hash,
                dependencies,
            }],
        }
    }
}

/// An importer transforms a single source file into one or more typed assets.
///
/// Step 1 added two hooks that drive the composite input fingerprint:
///
/// - [`Importer::input_files_for`] declares well-known sibling files that the
///   pipeline must mix into the source hash (e.g. `.spriteimport` sidecars).
///   Editing such a sibling forces a reimport even though the primary source
///   file has not changed.
/// - [`Importer::fingerprint_salt`] declares the importer and selected handler
///   logic that influences the output. Its default is [`Importer::version`],
///   while dispatching importers may include source-selected compiler versions.
pub trait Importer: Send + Sync + 'static {
    fn id(&self) -> &'static str {
        std::any::type_name::<Self>()
    }

    fn extensions(&self) -> &[&str];

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError>;

    /// Well-known sibling files that influence this import. Default: no extras.
    /// Importers that consume sidecars override this to return the sidecar
    /// path when it exists. Files that do not exist may be returned — the
    /// pipeline filters them out before hashing.
    ///
    /// `asset_dir` is the project's asset root (the directory the pipeline
    /// walks for sources). Importers that resolve globs against the asset
    /// root must use it here so the pre-flight fingerprint matches the
    /// fingerprint computed after `import()` runs; otherwise the importer
    /// re-runs on every invocation.
    fn input_files_for(&self, _source: &Path, _asset_dir: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Importer logic version. Bumping invalidates every cached artifact
    /// produced by this importer. Default: `"1"`.
    fn version(&self) -> &'static str {
        "1"
    }

    /// Source-sensitive logic salt mixed into the composite input fingerprint.
    ///
    /// Most importers use one algorithm for all of their extensions and inherit
    /// the static [`Self::version`] default. Container importers whose source
    /// selects a handler or compiler override this method so changing that
    /// implementation invalidates unchanged source files as well.
    fn fingerprint_salt(&self, _source: &Path) -> Result<String, AssetRegistryError> {
        Ok(self.version().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct CopyImporter;

    impl Importer for CopyImporter {
        fn extensions(&self) -> &[&str] {
            &["bin", "raw"]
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
        assert_eq!(importer.extensions(), &["bin", "raw"]);
        let _: &dyn Importer = &importer;
    }

    #[test]
    fn importer_default_version_is_one() {
        let importer = CopyImporter;
        assert_eq!(importer.version(), "1");
    }

    #[test]
    fn importer_default_fingerprint_salt_is_version() {
        let importer = CopyImporter;
        assert_eq!(
            importer
                .fingerprint_salt(Path::new("/tmp/source.bin"))
                .unwrap(),
            "1"
        );
    }

    #[test]
    fn importer_default_input_files_is_empty() {
        let importer = CopyImporter;
        let inputs = importer.input_files_for(Path::new("/tmp/anything.bin"), Path::new("/tmp"));
        assert!(inputs.is_empty());
    }

    #[test]
    fn import_context_can_be_created() {
        let ctx = ImportContext::new(AssetId::new(), "assets/test.bin", ".acacia-cache");
        assert_eq!(ctx.source_path, "assets/test.bin");
        assert_eq!(ctx.cache_dir, ".acacia-cache");
        assert!(ctx.dependencies.is_empty());
        assert!(ctx.input_files.is_empty());
        assert_eq!(ctx.active_profile.name, "desktop");
    }

    #[test]
    fn import_context_cache_path_includes_profile_directory() {
        let id = AssetId::new();
        let ctx = ImportContext::new(id, "src.bin", "/tmp/cache");
        let path = ctx.cache_path(id);
        assert!(
            path.contains("/desktop/"),
            "cache path must contain the profile name: {path}"
        );
    }

    #[test]
    fn profile_cache_path_joins_dir_profile_and_id() {
        let id = AssetId::new();
        let path = profile_cache_path(Path::new("/tmp/cache"), "mobile", id);
        assert_eq!(
            path,
            PathBuf::from(format!("/tmp/cache/mobile/{id}.bin")),
            "helper must join {{cache_dir}}/{{profile}}/{{id}}.bin"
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
            profile_cache_path(&project_import_cache_dir(root), "desktop", id),
            PathBuf::from(format!("/proj/.acacia-cache/imports/desktop/{id}.bin"))
        );
    }

    #[test]
    fn import_context_cache_path_delegates_to_helper() {
        let id = AssetId::new();
        let ctx = ImportContext::new(id, "src.bin", "/tmp/cache");
        assert_eq!(
            ctx.cache_path(id),
            profile_cache_path(Path::new("/tmp/cache"), &ctx.active_profile.name, id)
                .to_string_lossy()
                .to_string(),
            "cache_path must be identical to the shared join"
        );
    }

    #[test]
    fn import_context_add_input_file_records_dedup() {
        let mut ctx = ImportContext::new(AssetId::new(), "src.bin", "/tmp/cache");
        let path = PathBuf::from("src.bin.spriteimport");
        ctx.add_input_file(path.clone());
        ctx.add_input_file(path.clone());
        assert_eq!(ctx.input_files.len(), 1);
        assert_eq!(ctx.input_files[0], path);
    }

    #[test]
    fn import_context_reuses_registered_subasset_id_for_source_fragment() {
        let source_id = AssetId::new();
        let registered_subasset_id = AssetId::new();
        let mut ctx =
            ImportContext::new(source_id, "/project/assets/sprites/agent.png", "/tmp/cache");
        ctx.source_relative_path = Some("sprites/agent.png".to_string());
        ctx.asset_ids_by_path.insert(
            "sprites/agent.png#sprite/idle_down_0".to_string(),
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
    fn import_context_reuses_registered_subasset_id_for_assets_prefixed_registry_path() {
        let source_id = AssetId::new();
        let registered_subasset_id = AssetId::new();
        let mut ctx = ImportContext::new(source_id, "/project/assets/hero.multi", "/tmp/cache");
        ctx.source_relative_path = Some("hero.multi".to_string());
        ctx.asset_ids_by_path.insert(
            "assets/hero.multi#material/0.acaciadata".to_string(),
            registered_subasset_id,
        );

        assert_eq!(
            ctx.subasset_id("material/0.acaciadata"),
            registered_subasset_id
        );
    }

    #[test]
    fn import_context_resolves_asset_references_by_project_path() {
        let texture_id = AssetId::new();
        let mut ctx = ImportContext::new(
            AssetId::new(),
            "/project/assets/models/hero.fbx",
            ".acacia-cache",
        );
        ctx.asset_dir = Some("/project".to_string());
        ctx.source_relative_path = Some("assets/models/hero.fbx".to_string());
        ctx.asset_ids_by_path
            .insert("assets/textures/hair.png".to_string(), texture_id);

        assert_eq!(
            ctx.resolve_asset_reference("project://assets/textures/hair.png"),
            Some(texture_id)
        );
        assert_eq!(
            ctx.resolve_asset_reference("/project/assets/textures/hair.png"),
            Some(texture_id)
        );
        assert_eq!(
            ctx.resolve_asset_reference("assets/textures/hair.png"),
            Some(texture_id)
        );
        assert_eq!(ctx.resolve_asset_reference("textures/hair.png"), None);
        assert_eq!(
            ctx.resolve_asset_reference(&texture_id.to_string()),
            Some(texture_id)
        );
    }
}
