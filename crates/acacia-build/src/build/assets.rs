use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::{ImportTarget, ProjectImportStore, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_fs::{WalkOptions, walk_files};
use acacia_import::{HostPluginRole, ProjectImportService, RegistryValidationMode};
use acacia_node::{NodeError, NodeFile, NodeInstanceResolver};
use acacia_project::scaffold::{EntryProjectError, resolve_entry_csproj};
use acacia_script_fields::{
    ScriptReferenceFieldRegistry,
    field_map::{FieldMapResource, load_named_field_map, reflection::replace_script_reference_fields},
};

use super::node_capabilities::PackedNodeCapabilities;
use super::runtime_manifest::validated_startup_world_path;
use super::{BuildContext, CliError};

pub(super) fn reset_build_data_dir(ctx: &BuildContext) -> Result<(), CliError> {
    let data_dir = ctx.build_dir.join("data");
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
pub(super) fn step_validate_project_audio_buses(ctx: &BuildContext) -> Result<(), CliError> {
    let config_path = ctx
        .project_dir
        .join(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG);
    if !config_path.exists() {
        eprintln!("  no audio mixer settings, skipping");
        return Ok(());
    }

    let buses = acacia_bindgen::audio_bus_gen::load_audio_bus_config(&config_path)
        .map_err(|e| CliError::Other(e.to_string()))?;
    eprintln!("  {} buses in {}", buses.len(), config_path.display());
    Ok(())
}

pub(super) fn project_import_service_for_build(ctx: &BuildContext) -> Result<ProjectImportService, CliError> {
    project_import_service_with_worker(ctx, ctx.import_worker.clone())
}

/// Open the build's import service with `worker` as the import worker
/// executable, or the one beside the running tool when `None`.
pub(super) fn project_import_service_with_worker(
    ctx: &BuildContext,
    worker: Option<PathBuf>,
) -> Result<ProjectImportService, CliError> {
    let role = if ctx.is_server() {
        HostPluginRole::Server
    } else {
        HostPluginRole::Client
    };
    let target = ctx.import_target()?;
    Ok(ProjectImportService::open_with_registry_validation_mode(
        &ctx.project_dir,
        role,
        &target,
        registry_validation_mode(ctx),
        acacia_import::ImportPreparationControl {
            deadline: ctx.process_deadline,
            canceled: ctx.process_cancellation.clone().unwrap_or_default(),
            worker,
            cache_retry: ctx.import_cache_retry,
        },
    )?)
}

pub(super) fn step_import(ctx: &BuildContext, import_service: &ProjectImportService) -> Result<(), CliError> {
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
) -> Result<(), CliError> {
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
) -> Result<(), CliError> {
    if ctx.package_dirs.is_empty() {
        eprintln!("  no packages, skipping");
        return Ok(());
    }

    // Load the project's asset registry.
    let mut project_registry = ProjectImportStore::open(&ctx.project_dir)?.registry().clone();
    validate_registry_for_build(ctx, importer_catalog, &project_registry)?;

    let mut total_merged = 0;

    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir).map_err(|e| CliError::Other(e.to_string()))?;

        // Load the package's asset registry.
        let pkg_registry =
            acacia_pkg::asset_merge::load_package_registry(dir).map_err(|e| CliError::Other(e.to_string()))?;
        if pkg_registry.all_entries().is_empty()
            && (!manifest.exports.assets.is_empty() || !manifest.exports.worlds.is_empty())
        {
            return Err(CliError::Other(format!(
                "package '{name}' declares asset or world exports but has no assets.registry entries"
            )));
        }

        // Validate cross-boundary asset references in the package's node files.
        let worlds_dir = dir.join("node_assets");
        let mut all_refs = Vec::new();
        if worlds_dir.exists() {
            // Keep validation failures in path order across parallel walks.
            for entry in walk_files(&worlds_dir, WalkOptions::default())? {
                if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
                    let content = std::fs::read_to_string(&entry)?;
                    let tree_file = acacia_node::parse_node_file(&content)
                        .map_err(|e| CliError::Other(format!("failed to parse {}: {e}", entry.display())))?;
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
            let mut msg = format!(
                "package '{}' has {} cross-boundary asset reference violation(s):\n",
                name,
                violations.len()
            );
            for v in &violations {
                msg.push_str(&format!("  - {v}\n"));
            }
            return Err(CliError::Other(msg));
        }

        // Merge the package registry into the project registry.
        let entry_count = pkg_registry.all_entries().len();
        acacia_pkg::asset_merge::merge_package_assets(&mut project_registry, name, &pkg_registry)
            .map_err(|error| CliError::Other(error.to_string()))?;
        total_merged += entry_count;

        eprintln!("  merged {entry_count} assets from package '{name}'");
    }

    // Write the merged registry to the staging area for downstream steps.
    if total_merged > 0 {
        validate_registry_for_build(ctx, importer_catalog, &project_registry)?;
        let staging_dir = ctx.build_dir.join("data");
        std::fs::create_dir_all(&staging_dir)?;
        let merged_toml = project_registry
            .to_toml()
            .map_err(|e| CliError::Other(format!("failed to serialize merged registry: {e}")))?;
        std::fs::write(staging_dir.join("merged_assets.registry"), merged_toml)?;
    }

    eprintln!("  merged {total_merged} package assets total");
    Ok(())
}

pub(super) fn step_pack_nodes(
    ctx: &BuildContext,
    import_service: &ProjectImportService,
) -> Result<PackedNodeCapabilities, CliError> {
    let _span = tracing::info_span!(target: "acacia::build", "step_pack_nodes").entered();
    let importer_catalog = import_service.catalog_snapshot()?;
    step_pack_nodes_with_catalog(ctx, &importer_catalog)
}

pub(super) fn step_pack_nodes_with_catalog(
    ctx: &BuildContext,
    importer_catalog: &acacia_asset::ImporterCatalog,
) -> Result<PackedNodeCapabilities, CliError> {
    let field_map = load_build_field_map(ctx)?;
    let mut script_references = ctx.script_reference_fields.clone();
    if let Some(field_map) = field_map.as_ref() {
        replace_script_reference_fields(&mut script_references, None, field_map).map_err(|error| {
            CliError::Other(format!(
                "compiled script metadata conflicts with another selected script host: {error}"
            ))
        })?;
    }
    let authoring = super::authoring_registry::authoring_components();
    let mut resolver = ProjectRegistryResolver::new(&ctx.project_dir, ctx.import_target()?)?;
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
    let inputs = PackInputs {
        ctx,
        field_map: field_map.as_ref(),
        script_references: &script_references,
        authoring: &authoring,
        registered_assets: &registered_assets,
    };
    let mut packed_outputs: HashSet<PathBuf> = HashSet::new();
    let mut capabilities = PackedNodeCapabilities::default();
    let mut count = 0;

    let trees_dir = ctx.asset_dir.join("worlds");
    if trees_dir.exists() {
        // Capabilities retain the first world carrying reference tables.
        for entry in walk_files(&trees_dir, WalkOptions::default())? {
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
        let startup_path = startup_world_source_path(ctx, startup_world)?;
        let out_path = pack_node_file(&inputs, &startup_path, &mut resolver, &mut capabilities)?;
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
    authoring: &'a super::authoring_registry::AuthoringComponents,
    registered_assets: &'a HashSet<acacia_core::AssetId>,
}

fn pack_node_file(
    inputs: &PackInputs<'_>,
    source_path: &Path,
    resolver: &mut ProjectRegistryResolver,
    capabilities: &mut PackedNodeCapabilities,
) -> Result<PathBuf, CliError> {
    let PackInputs {
        ctx,
        field_map,
        script_references,
        authoring,
        registered_assets,
    } = *inputs;
    let content = std::fs::read_to_string(source_path)?;
    let tree_file = acacia_node::parse_node_file(&content)
        .map_err(|e| CliError::Other(format!("failed to parse {}: {e}", source_path.display())))?;
    // Imported-model `#`-fragment instances resolve through the exact output
    // path recorded for the build's exact target in its import manifest.
    let schemas = acacia_node::ScriptSchemas {
        field_map,
        script_fields: script_references,
    };
    let (mut tree_file, instances) = acacia_node::expand_all_instances_with_schemas(tree_file, resolver, schemas)
        .map_err(|e| CliError::Other(format!("failed to expand {}: {e}", source_path.display())))?;
    acacia_node::remap_expanded_script_references(&mut tree_file, &instances, script_references).map_err(|error| {
        CliError::Other(format!(
            "failed to resolve authored script fields in {}: {error}",
            source_path.display()
        ))
    })?;
    // Read before canonicalization, while the emitters' values are plain
    // tables.
    capabilities.observe_particle_emitters(super::particle_validation::particle_emitters(
        source_path,
        &tree_file,
        &authoring.registry,
    ));
    // Players decode only descriptor-id component keys, so authored names
    // must leave the build in canonical form or fail here, not at boot.
    let (tree_file, issues) = acacia_node::canonicalize_node_components(&tree_file, &authoring.registry);
    if !issues.is_empty() {
        return Err(CliError::Other(format!(
            "failed to canonicalize components in {}: {}",
            source_path.display(),
            issues.join("; ")
        )));
    }
    // The authoring registry is a superset of every engine package, so a
    // component from a package this game disables canonicalizes fine but no
    // player could decode it. Fail the build here, naming the fix.
    let package_issues =
        authoring.validate_enabled_packages(&tree_file, |package| ctx.engine_packages.contains(package));
    if !package_issues.is_empty() {
        return Err(CliError::Other(format!(
            "unpackable components in {}: {}",
            source_path.display(),
            package_issues.join("; ")
        )));
    }
    let decode_issues =
        super::node_validation::validate_canonical_components(authoring, &tree_file, Some(&ctx.project_dir));
    if !decode_issues.is_empty() {
        return Err(CliError::Other(format!(
            "invalid component data in {}: {}",
            source_path.display(),
            decode_issues.join("; ")
        )));
    }
    validate_node_asset_references(source_path, &tree_file, authoring, registered_assets)?;
    let mut out_path = ctx.build_dir.join("data").join(asset_relative_path(ctx, source_path)?);
    out_path.set_extension("bin");
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Read after expansion and canonicalization: this tree is what write_binary
    // encodes, so what it needs is exactly what a player must decode.
    capabilities.observe(source_path, &tree_file);
    let bin = acacia_node::binary::write::write_binary(&tree_file)
        .map_err(|e| CliError::Other(format!("failed to pack {}: {e}", source_path.display())))?;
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
    authoring: &super::authoring_registry::AuthoringComponents,
    registered_assets: &HashSet<acacia_core::AssetId>,
) -> Result<(), CliError> {
    let references =
        acacia_node::collect_resolvable_node_asset_references(&authoring.registry, tree_file).map_err(|error| {
            CliError::Other(format!(
                "failed to read asset references in {}: {error}",
                source_path.display()
            ))
        })?;

    let mut unresolved: Vec<String> = Vec::new();
    let mut reported: HashSet<(String, acacia_core::AssetId)> = HashSet::new();
    for reference in references {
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
    Err(CliError::Other(format!(
        "unresolved asset references in {}:\n  - {}\n\
         every referenced id must name an entry in assets.registry; re-importing a \
         source mints a new root asset id, so re-point the field or restore the id",
        source_path.display(),
        unresolved.join("\n  - ")
    )))
}

fn load_build_field_map(ctx: &BuildContext) -> Result<Option<FieldMapResource>, CliError> {
    let output_dir = if ctx.target == crate::platform::TargetPlatform::Web {
        ctx.build_dir.join("scripts-web")
    } else {
        ctx.build_dir.join(acacia_paths::SCRIPTS_NATIVE_SUBDIR)
    };
    let field_map_path = output_dir.join("field_map.bin");
    let behavior_path = output_dir.join("behavior_manifest.json");
    let has_entry_project = match resolve_entry_csproj(
        &ctx.asset_dir.join("scripts/csharp"),
        ctx.manifest.scripting.entry_assembly.as_deref(),
    ) {
        Ok(_) => true,
        Err(EntryProjectError::NoCsproj(_)) => false,
        Err(err) => return Err(CliError::Other(err.to_string())),
    };

    if !has_entry_project {
        if field_map_path.exists() || behavior_path.exists() {
            return Err(CliError::Other(format!(
                "stale compiled script metadata exists in {} but the project has no C# entry assembly",
                output_dir.display()
            )));
        }
        return Ok(None);
    }
    load_named_field_map(&output_dir)
        .map(Some)
        .map_err(|err| CliError::Other(format!("invalid compiled script metadata: {err}")))
}

fn startup_world_source_path(ctx: &BuildContext, path: &str) -> Result<PathBuf, CliError> {
    let project_relative = validated_startup_world_path(path)?;
    let asset_relative = project_relative
        .strip_prefix("assets")
        .map_err(|_| CliError::Other("startup_world must be under assets/".to_string()))?;
    if asset_relative.as_os_str().is_empty() {
        return Err(CliError::Other(
            "startup_world must point to a .acacia file under assets/".to_string(),
        ));
    }
    Ok(ctx.project_dir.join(project_relative))
}

fn asset_relative_path(ctx: &BuildContext, source_path: &Path) -> Result<PathBuf, CliError> {
    source_path
        .strip_prefix(&ctx.asset_dir)
        .map(Path::to_path_buf)
        .map_err(|_| CliError::Other(format!("node file {} is outside assets/", source_path.display())))
}

/// Resolves node `instance` source paths against one project-import snapshot,
/// so registered imported Node assets expand from their exact packed output
/// while authored `.acacia` paths parse project TOML. All resolution and
/// security semantics live in [`ProjectNodeInstanceSourceResolver`]; this is
/// thin per-crate glue for the
/// acacia-node [`NodeInstanceResolver`] trait.
struct ProjectRegistryResolver {
    source_resolver: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
}

impl ProjectRegistryResolver {
    fn new(project_root: &Path, target: ImportTarget) -> Result<Self, std::io::Error> {
        Ok(Self {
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
) -> Result<Vec<String>, CliError> {
    Ok(importer_catalog.validate_registry_for_target(registry, &ctx.import_target()?, ctx.host_kind().is_no_std())?)
}

impl NodeInstanceResolver for ProjectRegistryResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        let source = self.source_resolver.resolve(source_path).map_err(NodeError::Io)?;
        let node_file = match source {
            ResolvedNodeInstanceSource::AuthoredToml(source) => acacia_node::parse_node_file(&source)?,
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => acacia_node::binary::read::read_binary(&bytes)?,
        };
        self.cache.insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}
