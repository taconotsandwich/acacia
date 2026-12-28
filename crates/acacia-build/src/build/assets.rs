use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::{ImportTarget, ProjectImportStore, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_fs::{WalkOptions, walk_files, walk_files_ignoring};
use acacia_import::{ProjectImportService, RegistryValidationMode};
use acacia_loader::StartupWorldPaths;
use acacia_node::{NodeError, NodeFile, NodeInstanceResolver};
use acacia_project::ignore::ProjectIgnore;
use acacia_project::scaffold::{EntryProjectError, resolve_entry_csproj};
use acacia_script_fields::{
    ScriptReferenceFieldRegistry,
    field_map::{FieldMapResource, load_named_field_map, reflection::replace_script_reference_fields},
};

use crate::error::AssetBuildError;

use super::managed_importers::{open_with_needed_managed_importers, project_managed_importers};
use super::node_capabilities::PackedNodeCapabilities;
use super::{BuildContext, BuildError};

pub(super) fn reset_build_data_dir(ctx: &BuildContext) -> Result<(), BuildError> {
    let data_dir = ctx.paths.data_dir();
    if data_dir.exists() {
        std::fs::remove_dir_all(&data_dir)?;
    }
    std::fs::create_dir_all(&data_dir)?;
    Ok(())
}

/// Fail the build on a mixer graph the audio-bus generator cannot compile.
///
/// The `ProjectAudioBuses` surface is emitted by a Roslyn generator, which sees
/// only what it can parse from one file and reports what it cannot as a
/// compiler diagnostic. The graph rules that outlive a single file -- no declared
/// Master, unique ids inside the project range, no cycles, no active bus on a
/// retired id -- have no such home, so they are checked here:
/// a graph that would silently generate the wrong ids must not ship.
pub(super) fn step_validate_project_audio_buses(ctx: &BuildContext) -> Result<(), BuildError> {
    let config_path = ctx
        .project_dir
        .join(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG);
    if !config_path.exists() {
        eprintln!("  no audio mixer settings, skipping");
        return Ok(());
    }

    let buses = acacia_bindgen::audio_bus_gen::load_audio_bus_config(&config_path)?;
    eprintln!("  {} buses in {}", buses.len(), config_path.display());
    Ok(())
}

pub(super) fn project_import_service_for_build(ctx: &BuildContext) -> Result<ProjectImportService, BuildError> {
    project_import_service_with_worker(ctx, ctx.import_worker.clone())
}

/// Open the build's import service with `worker` as the import worker
/// executable, or the one beside the running tool when `None`, hosting the
/// project's managed importers when its import settings need them. A strict
/// build fails on a source bound to an importer it lacks; a no_std build
/// tolerates unbound sources and hosts none.
pub(super) fn project_import_service_with_worker(
    ctx: &BuildContext,
    worker: Option<PathBuf>,
) -> Result<ProjectImportService, BuildError> {
    open_with_needed_managed_importers(
        &ctx.project_dir,
        &ctx.import_target()?,
        registry_validation_mode(ctx),
        acacia_import::ImportPreparationControl {
            deadline: ctx.process_deadline,
            canceled: ctx.process_cancellation.clone().unwrap_or_default(),
            worker,
            cache_retry: ctx.import_cache_retry,
        },
        || project_managed_importers(ctx),
    )
}

pub(super) fn step_import(ctx: &BuildContext, import_service: &ProjectImportService) -> Result<(), BuildError> {
    let _span = tracing::info_span!(target: "acacia::build", "step_import").entered();
    if !ctx.asset_dir.exists() {
        import_service.begin()?.commit()?;
        eprintln!("  no assets/ directory, committed an empty target manifest");
    } else {
        let (imported, report) = import_service.import_all_report()?;
        eprintln!("  imported {} assets", imported.len());
        if report.project_materials.compiled {
            let stats = report.project_materials;
            eprintln!(
                "  compiled project shaders/materials: shader_backends={} (cache_hits={}), \
                 material_shaders={} (cache_hits={}), material_instances={} (cache_hits={})",
                stats.shader_backend_compiles,
                stats.shader_backend_cache_hits,
                stats.material_shader_compiles,
                stats.material_shader_cache_hits,
                stats.material_instance_compiles,
                stats.material_instance_cache_hits,
            );
        }
    }
    let skipped = import_service.skipped_unbound_asset_paths()?;
    if !skipped.is_empty() {
        eprintln!(
            "  skipped {} assets bound to importers from disabled packages (no_std hosts stage no loose assets)",
            skipped.len()
        );
        for path in skipped.iter().take(3) {
            eprintln!("    {path}");
        }
        if skipped.len() > 3 {
            eprintln!("    ...");
        }
    }
    Ok(())
}

pub(super) fn step_merge_package_assets(
    ctx: &BuildContext,
    import_service: &ProjectImportService,
) -> Result<(), BuildError> {
    if ctx.package_dirs.is_empty() {
        eprintln!("  no packages, skipping");
        return Ok(());
    }
    let importer_catalog = import_service.catalog_snapshot()?;
    step_merge_package_assets_with_catalog(ctx, &importer_catalog)
}

pub(super) fn step_merge_package_assets_with_catalog(
    ctx: &BuildContext,
    importer_catalog: &acacia_asset::ImporterCatalog,
) -> Result<(), BuildError> {
    if ctx.package_dirs.is_empty() {
        eprintln!("  no packages, skipping");
        return Ok(());
    }

    // Load the project's asset registry.
    let mut project_registry = ProjectImportStore::open(&ctx.project_dir)?.registry().clone();
    validate_registry_for_build(ctx, importer_catalog, &project_registry)?;

    let mut total_merged = 0;

    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)?;

        // Load the package's asset registry.
        let pkg_registry = acacia_pkg::asset_merge::load_package_registry(dir)?;
        if pkg_registry.all_entries().is_empty()
            && (!manifest.exports.assets.is_empty() || !manifest.exports.worlds.is_empty())
        {
            return Err(AssetBuildError::PackageExportsWithoutRegistry { package: name.clone() }.into());
        }

        // Validate cross-boundary asset references in the package's node files.
        let worlds_dir = dir.join("node_assets");
        let mut all_refs = Vec::new();
        if worlds_dir.exists() {
            // Keep validation failures in path order across parallel walks.
            for entry in walk_files(&worlds_dir, WalkOptions::default())? {
                if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
                    let content = std::fs::read_to_string(&entry)?;
                    let tree_file =
                        acacia_node::parse_node_file(&content).map_err(|source| AssetBuildError::ParseNodeFile {
                            path: entry.clone(),
                            source,
                        })?;
                    for node in &tree_file.nodes {
                        let refs = acacia_pkg::asset_merge::extract_asset_refs_from_node(&node.name, &node.components);
                        all_refs.extend(refs);

                        // Also check instance references.
                        if let Some(instance) = &node.instance {
                            all_refs.push((node.name.to_string(), instance.to_string()));
                        }
                    }
                }
            }
        }

        let violations = acacia_pkg::asset_merge::validate_cross_boundary_refs(name, &all_refs);
        if !violations.is_empty() {
            return Err(AssetBuildError::CrossBoundaryAssetReferences {
                package: name.clone(),
                violations,
            }
            .into());
        }

        // Merge the package registry into the project registry.
        let entry_count = pkg_registry.all_entries().len();
        acacia_pkg::asset_merge::merge_package_assets(&mut project_registry, name, &pkg_registry)?;
        total_merged += entry_count;

        eprintln!("  merged {entry_count} assets from package '{name}'");
    }

    // Write the merged registry to the staging area for downstream steps.
    if total_merged > 0 {
        validate_registry_for_build(ctx, importer_catalog, &project_registry)?;
        let staging_dir = ctx.paths.data_dir();
        std::fs::create_dir_all(&staging_dir)?;
        let merged_toml = project_registry
            .to_toml()
            .map_err(AssetBuildError::SerializeMergedRegistry)?;
        std::fs::write(staging_dir.join("merged_assets.registry"), merged_toml)?;
    }

    eprintln!("  merged {total_merged} package assets total");
    Ok(())
}

pub(super) fn step_pack_nodes(
    ctx: &BuildContext,
    import_service: &ProjectImportService,
) -> Result<PackedNodeCapabilities, BuildError> {
    let _span = tracing::info_span!(target: "acacia::build", "step_pack_nodes").entered();
    let importer_catalog = import_service.catalog_snapshot()?;
    step_pack_nodes_with_catalog(ctx, &importer_catalog)
}

pub(super) fn step_pack_nodes_with_catalog(
    ctx: &BuildContext,
    importer_catalog: &acacia_asset::ImporterCatalog,
) -> Result<PackedNodeCapabilities, BuildError> {
    let field_map = load_build_field_map(ctx)?;
    let mut script_references = ctx.script_reference_fields.clone();
    if let Some(field_map) = field_map.as_ref() {
        replace_script_reference_fields(&mut script_references, None, field_map)
            .map_err(AssetBuildError::CompiledScriptMetadataConflict)?;
    }
    let authoring = acacia_import::authoring_components();
    let ignore = ProjectIgnore::load(&ctx.project_dir).map_err(AssetBuildError::from)?;
    let mut resolver = ProjectRegistryResolver::new(&ctx.project_dir, ctx.import_target()?, ignore.clone())?;
    validate_registry_for_build(ctx, importer_catalog, resolver.source_resolver.store().registry())?;
    // The catalog step builds its entries from this same registry, so an id it
    // does not hold is an id no player will ever be able to load.
    let registered_assets: HashSet<acacia_core::AssetId> = resolver
        .source_resolver
        .store()
        .registry()
        .all_entries()
        .iter()
        .map(|entry| entry.id())
        .collect();
    let mut ignored_assets = ctx.ignored_registry_assets.clone();
    for entry in resolver.source_resolver.store().registry().all_entries() {
        let key = entry.key();
        if key.scheme() == "project" {
            let path = key.path_without_scheme();
            let source_path = path.split('#').next().unwrap_or(path);
            if ignore.is_ignored(&ctx.project_dir.join(source_path), false) {
                ignored_assets.insert(entry.id(), source_path.to_string());
            }
        }
    }
    let inputs = PackInputs {
        ctx,
        field_map: field_map.as_ref(),
        script_references: &script_references,
        authoring: &authoring,
        registered_assets: &registered_assets,
        ignored_assets: &ignored_assets,
    };
    let mut packed_outputs: HashSet<PathBuf> = HashSet::new();
    let mut capabilities = PackedNodeCapabilities::default();
    let mut count = 0;

    let trees_dir = ctx.asset_dir.join("worlds");
    if trees_dir.exists() {
        // Capabilities retain the first world carrying reference tables.
        for entry in walk_files_ignoring(&trees_dir, WalkOptions::default(), ignore.rules().clone(), |_| false)? {
            if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
                let out_path = pack_node_file(&inputs, &entry, &mut resolver, &mut capabilities)?;
                if packed_outputs.insert(out_path) {
                    count += 1;
                }
            }
        }
    } else {
        eprintln!("  no worlds/ directory, skipping");
    }

    if let Some(startup_world) = ctx.manifest.build.startup_world.as_deref() {
        let startup_world = StartupWorldPaths::new(startup_world).map_err(AssetBuildError::InvalidStartupWorld)?;
        let startup_path = ctx.project_dir.join(startup_world.source());
        if ignore.is_ignored(&startup_path, false) {
            return Err(AssetBuildError::IgnoredByAcaciaIgnore {
                kind: "startup world",
                path: startup_world.source().to_string(),
            }
            .into());
        }
        let out_path = pack_node_file(&inputs, &startup_path, &mut resolver, &mut capabilities)?;
        if packed_outputs.insert(out_path) {
            count += 1;
        }
    }
    if ctx.role.is_server()
        && let Some(server_world) = ctx.manifest.build.server_startup_world.as_deref()
    {
        let server_world = StartupWorldPaths::new(server_world).map_err(AssetBuildError::InvalidStartupWorld)?;
        let server_path = ctx.project_dir.join(server_world.source());
        if ignore.is_ignored(&server_path, false) {
            return Err(AssetBuildError::IgnoredByAcaciaIgnore {
                kind: "server startup world",
                path: server_world.source().to_string(),
            }
            .into());
        }
        let out_path = pack_node_file(&inputs, &server_path, &mut resolver, &mut capabilities)?;
        if packed_outputs.insert(out_path) {
            count += 1;
        }
    }

    eprintln!("  packed {count} nodes");
    Ok(capabilities)
}

/// Everything packing a world needs that is the same for every world in the
/// project, so the per-world call carries only what actually varies.
struct PackInputs<'a> {
    ctx: &'a BuildContext,
    field_map: Option<&'a FieldMapResource>,
    script_references: &'a ScriptReferenceFieldRegistry,
    authoring: &'a acacia_import::AuthoringComponents,
    registered_assets: &'a HashSet<acacia_core::AssetId>,
    ignored_assets: &'a HashMap<acacia_core::AssetId, String>,
}

fn pack_node_file(
    inputs: &PackInputs<'_>,
    source_path: &Path,
    resolver: &mut ProjectRegistryResolver,
    capabilities: &mut PackedNodeCapabilities,
) -> Result<PathBuf, BuildError> {
    let PackInputs {
        ctx,
        field_map,
        script_references,
        authoring,
        registered_assets,
        ignored_assets,
    } = *inputs;
    let content = std::fs::read_to_string(source_path)?;
    let tree_file = acacia_node::parse_node_file(&content).map_err(|source| AssetBuildError::ParseNodeFile {
        path: source_path.to_path_buf(),
        source,
    })?;
    // Imported-model `#`-fragment instances resolve through the exact output
    // path recorded for the build's exact target in its import manifest.
    let schemas = acacia_node::ScriptSchemas {
        field_map,
        script_fields: script_references,
    };
    let (mut tree_file, instances) = acacia_node::expand_all_instances_with_schemas(tree_file, resolver, schemas)
        .map_err(|source| AssetBuildError::ExpandNodeFile {
            path: source_path.to_path_buf(),
            source,
        })?;
    acacia_node::validate_script_owners(&tree_file, script_references)
        .and_then(|()| acacia_node::remap_expanded_script_references(&mut tree_file, &instances, script_references))
        .map_err(|source| AssetBuildError::ResolveScriptFields {
            path: source_path.to_path_buf(),
            source,
        })?;
    acacia_node::remap_expanded_component_references(&mut tree_file, &instances, authoring.registry()).map_err(
        |source| AssetBuildError::ExpandNodeFile {
            path: source_path.to_path_buf(),
            source,
        },
    )?;
    // Read before canonicalization, while the emitters' values are plain
    // tables.
    capabilities.observe_particle_emitters(super::particle_validation::particle_emitters(
        source_path,
        &tree_file,
        authoring.registry(),
    ));
    // Players decode only descriptor-id component keys, so authored names
    // must leave the build in canonical form or fail here, not at boot.
    let (mut tree_file, issues) = acacia_node::canonicalize_node_components(&tree_file, authoring.registry());
    if !issues.is_empty() {
        return Err(AssetBuildError::CanonicalizeComponents {
            path: source_path.to_path_buf(),
            issues,
        }
        .into());
    }
    // The authoring registry is a superset of every engine package, so a
    // component from a package this game disables canonicalizes fine but no
    // player could decode it. Fail the build here, naming the fix.
    let package_issues =
        authoring.validate_enabled_packages(&tree_file, |package| ctx.engine_packages.contains(package));
    if !package_issues.is_empty() {
        return Err(AssetBuildError::UnpackableComponents {
            path: source_path.to_path_buf(),
            issues: package_issues,
        }
        .into());
    }
    super::role_nodes::filter_nodes_for_role(ctx, authoring, &mut tree_file).map_err(|issues| {
        AssetBuildError::UnpackableComponents {
            path: source_path.to_path_buf(),
            issues,
        }
    })?;
    let decode_issues =
        super::node_validation::validate_canonical_components(authoring, &tree_file, Some(&ctx.project_dir));
    if !decode_issues.is_empty() {
        return Err(AssetBuildError::InvalidComponentData {
            path: source_path.to_path_buf(),
            issues: decode_issues,
        }
        .into());
    }
    validate_node_asset_references(source_path, &tree_file, authoring, registered_assets, ignored_assets)?;
    let mut out_path = ctx.paths.data_dir().join(asset_relative_path(ctx, source_path)?);
    out_path.set_extension("bin");
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Read after expansion and canonicalization: this tree is what write_binary
    // encodes, so what it needs is exactly what a player must decode.
    capabilities.observe(source_path, &tree_file);
    let bin = acacia_node::binary::write::write_binary(&tree_file).map_err(|source| AssetBuildError::PackNodeFile {
        path: source_path.to_path_buf(),
        source,
    })?;
    std::fs::write(&out_path, &bin)?;
    Ok(out_path)
}

/// Fails the build when a node references an asset id the project registry does
/// not hold.
///
/// An unresolved id costs nothing at pack time and nothing at load time: the
/// player spawns the node, the loader finds no such asset, and the component
/// renders nothing. The only place the mistake is still visible is here, while
/// the file that spelled the id is still in hand.
fn validate_node_asset_references(
    source_path: &Path,
    tree_file: &NodeFile,
    authoring: &acacia_import::AuthoringComponents,
    registered_assets: &HashSet<acacia_core::AssetId>,
    ignored_assets: &HashMap<acacia_core::AssetId, String>,
) -> Result<(), BuildError> {
    let references =
        acacia_node::collect_resolvable_node_asset_references(authoring.registry(), tree_file).map_err(|source| {
            AssetBuildError::ReadNodeAssetReferences {
                path: source_path.to_path_buf(),
                source,
            }
        })?;

    let mut unresolved: Vec<String> = Vec::new();
    let mut reported: HashSet<(String, acacia_core::AssetId)> = HashSet::new();
    for reference in references {
        if let Some(ignored_path) = ignored_assets.get(&reference.id) {
            let location = reference.location();
            if reported.insert((location.clone(), reference.id)) {
                unresolved.push(format!(
                    "asset {} ('{ignored_path}') referenced by '{location}' is ignored by .acaciaignore",
                    reference.id
                ));
            }
            continue;
        }
        if registered_assets.contains(&reference.id) {
            continue;
        }
        let location = reference.location();
        if !reported.insert((location.clone(), reference.id)) {
            continue;
        }
        unresolved.push(format!(
            "asset {} referenced by '{location}' is not in the asset registry",
            reference.id
        ));
    }

    if unresolved.is_empty() {
        return Ok(());
    }
    Err(AssetBuildError::UnresolvedAssetReferences {
        path: source_path.to_path_buf(),
        unresolved,
    }
    .into())
}

fn load_build_field_map(ctx: &BuildContext) -> Result<Option<FieldMapResource>, BuildError> {
    let output_dir = ctx.paths.scripts_dir();
    let field_map_path = output_dir.join("field_map.bin");
    let behavior_path = output_dir.join("behavior_manifest.json");
    let has_entry_project = match resolve_entry_csproj(
        &ctx.asset_dir.join("scripts/csharp"),
        ctx.manifest.scripting.entry_assembly.as_deref(),
    ) {
        Ok(_) => true,
        Err(EntryProjectError::NoCsproj(_)) => false,
        Err(err) => return Err(err.into()),
    };

    if !has_entry_project {
        if field_map_path.exists() || behavior_path.exists() {
            return Err(AssetBuildError::StaleCompiledScriptMetadata { output_dir }.into());
        }
        return Ok(None);
    }
    load_named_field_map(&output_dir)
        .map(Some)
        .map_err(|source| AssetBuildError::InvalidCompiledScriptMetadata(source).into())
}

fn asset_relative_path(ctx: &BuildContext, source_path: &Path) -> Result<PathBuf, BuildError> {
    source_path
        .strip_prefix(&ctx.asset_dir)
        .map(Path::to_path_buf)
        .map_err(|_| {
            AssetBuildError::NodeFileOutsideAssets {
                path: source_path.to_path_buf(),
            }
            .into()
        })
}

/// Resolves node `instance` source paths against one project-import snapshot,
/// so registered imported Node assets expand from their exact packed output
/// while authored `.acacia` paths parse project TOML. All resolution and
/// security semantics live in [`ProjectNodeInstanceSourceResolver`]; this is
/// thin per-crate glue for the
/// acacia-node [`NodeInstanceResolver`] trait.
struct ProjectRegistryResolver {
    project_root: PathBuf,
    ignore: ProjectIgnore,
    source_resolver: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
}

impl ProjectRegistryResolver {
    fn new(project_root: &Path, target: ImportTarget, ignore: ProjectIgnore) -> Result<Self, std::io::Error> {
        Ok(Self {
            project_root: project_root.to_path_buf(),
            ignore,
            source_resolver: ProjectNodeInstanceSourceResolver::open(project_root, target)?,
            cache: HashMap::new(),
        })
    }
}

fn registry_validation_mode(ctx: &BuildContext) -> RegistryValidationMode {
    if ctx.host_kind().is_no_std() {
        RegistryValidationMode::TolerateUnbound
    } else {
        RegistryValidationMode::Strict
    }
}

pub(super) fn validate_registry_for_build(
    ctx: &BuildContext,
    importer_catalog: &acacia_asset::ImporterCatalog,
    registry: &acacia_asset::AssetRegistry,
) -> Result<Vec<String>, BuildError> {
    Ok(importer_catalog.validate_registry_for_target(registry, &ctx.import_target()?, ctx.host_kind().is_no_std())?)
}

impl NodeInstanceResolver for ProjectRegistryResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        let base_path = source_path.split('#').next().unwrap_or(source_path);
        if self.ignore.is_ignored(&self.project_root.join(base_path), false) {
            return Err(NodeError::IO(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("node instance '{source_path}' is ignored by .acaciaignore"),
            )));
        }
        let source = self.source_resolver.resolve(source_path).map_err(NodeError::IO)?;
        let node_file = match source {
            ResolvedNodeInstanceSource::AuthoredToml(source) => acacia_node::parse_node_file(&source)?,
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => acacia_node::binary::read::read_binary(&bytes)?,
        };
        self.cache.insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}
