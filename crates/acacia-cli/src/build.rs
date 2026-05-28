use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_import::ImporterRegistry;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
use acacia_loader::BinaryCatalog;
use acacia_node::NodeFile;

use crate::error::CliError;
use crate::manifest::ProjectManifest;
use crate::platform::{BuildProfile, TargetPlatform};

pub struct BuildContext {
    pub project_dir: PathBuf,
    pub manifest: ProjectManifest,
    pub profile: BuildProfile,
    pub target: TargetPlatform,
    pub build_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub asset_dir: PathBuf,
    pub package_dirs: Vec<(String, PathBuf)>,
    /// W7: when true, propagate `--features server` to the cargo
    /// invocation that builds the Rust runtime. Set by the `--headless`
    /// CLI flag. See the design notes Build and Deployment.
    pub headless: bool,
}

impl BuildContext {
    pub fn new(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
    ) -> Result<Self, CliError> {
        Self::new_with_headless(project_dir, profile, target, false)
    }

    pub fn new_with_headless(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
        headless: bool,
    ) -> Result<Self, CliError> {
        let manifest = ProjectManifest::load(project_dir)?;
        let build_dir = project_dir
            .join("build")
            .join(target.as_str())
            .join(profile.cargo_profile());
        let cache_dir = project_dir.join(".acacia-cache");
        let asset_dir = project_dir.join("assets");

        Ok(Self {
            project_dir: project_dir.to_path_buf(),
            manifest,
            profile,
            target,
            build_dir,
            cache_dir,
            asset_dir,
            package_dirs: Vec::new(),
            headless,
        })
    }
}

pub fn cmd_build(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    headless: bool,
) -> Result<(), CliError> {
    let mut ctx = BuildContext::new_with_headless(project_dir, profile, target, headless)?;

    eprintln!(
        "building {} for {} ({}{})",
        ctx.manifest.project.name,
        ctx.target.as_str(),
        ctx.profile.cargo_profile(),
        if ctx.headless { ", headless" } else { "" },
    );

    step_resolve_packages(&mut ctx)?;
    step_import(&ctx)?;
    step_merge_package_assets(&ctx)?;
    step_pack_nodes(&ctx)?;
    step_pack_content_groups(&ctx)?;
    step_generate_catalog(&ctx)?;
    step_write_runtime_manifest(&ctx)?;
    step_generate_project_audio_buses(&ctx)?;
    let scripts_dir = step_compile_csharp(&ctx)?;
    let runtime_dir = step_compile_runtime(&ctx)?;
    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir)?;
    step_bundle(&ctx, &linked_dir)?;

    eprintln!("build output: {}", ctx.build_dir.display());
    Ok(())
}

fn step_generate_project_audio_buses(ctx: &BuildContext) -> Result<(), CliError> {
    let config_path = ctx.project_dir.join("ProjectSettings/audio_mixer.toml");
    if !config_path.exists() {
        eprintln!("step 2b: generating project audio buses... no audio_mixer.toml, skipping");
        return Ok(());
    }

    eprintln!("step 2b: generating project audio buses...");
    let namespace = csharp_namespace_from_project_name(&ctx.manifest.project.name);
    let output_path =
        acacia_project::scaffold::generate_project_audio_buses(&ctx.project_dir, &namespace)
            .map_err(|e| CliError::Other(e.to_string()))?;
    eprintln!("  wrote {}", output_path.display());
    Ok(())
}

fn csharp_namespace_from_project_name(name: &str) -> String {
    name.split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    upper + chars.as_str()
                }
            }
        })
        .collect()
}

fn step_resolve_packages(ctx: &mut BuildContext) -> Result<(), CliError> {
    eprintln!("step 0: resolving packages...");

    if ctx.manifest.packages.is_empty() {
        eprintln!("  no packages declared, skipping");
        return Ok(());
    }

    // Ensure packages are installed
    crate::pkg::cmd_pkg_install(&ctx.project_dir)?;

    // Populate package_dirs from the lockfile
    let lockfile_path = ctx.project_dir.join("packages.lock");
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let lockfile = acacia_pkg::lockfile::Lockfile::from_toml(&content)
            .map_err(|e| CliError::Other(e.to_string()))?;
        for entry in &lockfile.packages {
            let checkout_dir = ctx.project_dir.join(".acacia-packages").join(&entry.name);
            if checkout_dir.exists() {
                ctx.package_dirs.push((entry.name.clone(), checkout_dir));
            }
        }
    }

    // Also add path dependencies directly
    let overrides = acacia_pkg::local_overrides::LocalOverrides::load(&ctx.project_dir)
        .map_err(|e| CliError::Other(e.to_string()))?;
    for (name, raw_dep) in &ctx.manifest.packages {
        if let Some(path) = overrides.get(name) {
            let abs_path = if path.is_absolute() {
                path.to_path_buf()
            } else {
                ctx.project_dir.join(path)
            };
            if abs_path.exists() {
                // Replace any existing entry for this name
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        } else if let Some(path_str) = &raw_dep.path {
            let abs_path = if Path::new(path_str).is_absolute() {
                PathBuf::from(path_str)
            } else {
                ctx.project_dir.join(path_str)
            };
            if abs_path.exists() {
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        }
    }

    eprintln!("  resolved {} packages", ctx.package_dirs.len());
    Ok(())
}

fn step_import(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 1: importing assets...");

    if !ctx.asset_dir.exists() {
        eprintln!("  no assets/ directory, skipping import");
        return Ok(());
    }

    let platform_profile = ctx.target.platform_profile();
    let mut pipeline = ImporterRegistry::with_profile(platform_profile.clone())
        .into_pipeline_with_profile(&ctx.asset_dir, &ctx.cache_dir, platform_profile);
    pipeline.load_state()?;
    let imported = pipeline.import_all()?;
    pipeline.save_state()?;
    eprintln!("  imported {} assets", imported.len());
    Ok(())
}

fn step_merge_package_assets(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 1.5: merging package assets...");

    if ctx.package_dirs.is_empty() {
        eprintln!("  no packages, skipping");
        return Ok(());
    }

    // Load the project's asset registry.
    let registry_path = ctx.project_dir.join("assets.registry");
    let mut project_registry = if registry_path.exists() {
        let contents = std::fs::read_to_string(&registry_path)?;
        acacia_asset::AssetRegistry::from_toml(&contents)
            .map_err(|e| CliError::Other(format!("failed to load asset registry: {e}")))?
    } else {
        acacia_asset::AssetRegistry::new()
    };

    let mut total_merged = 0;

    for (name, dir) in &ctx.package_dirs {
        // Load the package's asset registry.
        let pkg_registry = acacia_pkg::asset_merge::load_package_registry(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;

        // Validate cross-boundary asset references in the package's node files.
        let scenes_dir = dir.join("prefabs");
        let mut all_refs = Vec::new();
        if scenes_dir.exists() {
            for entry in walk_files(&scenes_dir)? {
                if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
                    let content = std::fs::read_to_string(&entry)?;
                    let tree_file: NodeFile = toml::from_str(&content).map_err(|e| {
                        CliError::Other(format!("failed to parse {}: {e}", entry.display()))
                    })?;
                    for node in &tree_file.nodes {
                        let refs = acacia_pkg::asset_merge::extract_asset_refs_from_node(
                            &node.name,
                            &node.components,
                        );
                        all_refs.extend(refs);

                        // Also check instance references.
                        if let Some(instance) = &node.instance {
                            all_refs.push((node.name.clone(), instance.clone()));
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
        acacia_pkg::asset_merge::merge_package_assets(&mut project_registry, name, &pkg_registry);
        total_merged += entry_count;

        eprintln!("  merged {entry_count} assets from package '{name}'");
    }

    // Write the merged registry to the staging area for downstream steps.
    if total_merged > 0 {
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

fn step_pack_nodes(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 2: packing nodes...");

    let trees_dir = ctx.asset_dir.join("scenes");
    if !trees_dir.exists() {
        eprintln!("  no scenes/ directory, skipping");
        return Ok(());
    }

    let data_trees_dir = ctx.build_dir.join("data/scenes");
    std::fs::create_dir_all(&data_trees_dir)?;

    let mut count = 0;
    for entry in walk_files(&trees_dir)? {
        if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
            let content = std::fs::read_to_string(&entry)?;
            let tree_file: NodeFile = toml::from_str(&content).map_err(|e| {
                CliError::Other(format!("failed to parse {}: {e}", entry.display()))
            })?;
            let relative = entry.strip_prefix(&trees_dir).unwrap_or(&entry);
            let mut out_path = data_trees_dir.join(relative);
            out_path.set_extension("bin");
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // ACND v1 binary cannot represent `[node.transform_2d]` (per
            // `acacia_node::binary::write_binary`). Fall back to writing the
            // source TOML bytes into the `.bin` slot; the runtime loader
            // detects the TOML prefix and re-parses accordingly.
            match acacia_node::binary::write_binary(&tree_file) {
                Ok(bin) => std::fs::write(&out_path, &bin)?,
                Err(_) => std::fs::write(&out_path, content.as_bytes())?,
            }
            count += 1;
        }
    }

    eprintln!("  packed {count} nodes");
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RuntimeManifest {
    project_name: String,
    startup_scene: Option<String>,
    startup_node_bin: Option<String>,
    max_save_slots: u32,
    #[serde(default = "default_persistence_encryption")]
    persistence_encryption: String,
    #[serde(default = "default_persistence_integrity")]
    persistence_integrity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    persistence_secret_key_env: Option<String>,
    #[serde(default)]
    plugins: Vec<String>,
    /// Project-configured isometric sort angle in degrees. When `Some`,
    /// the runtime installs `IsometricProjection::from_angle_degrees(angle)`
    /// before `SpritePlugin` runs. When `None`, the renderer falls back to
    /// the default `x + y` formula.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    isometric_angle: Option<f32>,
}

fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 2.7: writing runtime metadata...");

    let data_dir = ctx.build_dir.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let startup_scene = ctx.manifest.build.startup_scene.clone();
    let startup_node_bin = startup_scene
        .as_deref()
        .and_then(packed_node_path_for_startup_scene);
    let persistence_encryption = ctx
        .manifest
        .persistence
        .encryption
        .parse::<acacia_asset::persistence::PersistenceEncryption>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_integrity = ctx
        .manifest
        .persistence
        .integrity
        .parse::<acacia_asset::persistence::PersistenceIntegrity>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_secret_key_env = ctx
        .manifest
        .persistence
        .secret_key_env
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if (persistence_encryption != acacia_asset::persistence::PersistenceEncryption::None
        || persistence_integrity != acacia_asset::persistence::PersistenceIntegrity::None)
        && persistence_secret_key_env.is_none()
    {
        return Err(CliError::Other(
            "persistence protection requires secret_key_env".to_string(),
        ));
    }

    let manifest = RuntimeManifest {
        project_name: ctx.manifest.project.name.clone(),
        startup_scene,
        startup_node_bin,
        max_save_slots: ctx.manifest.persistence.max_save_slots,
        persistence_encryption: persistence_encryption.as_str().to_string(),
        persistence_integrity: persistence_integrity.as_str().to_string(),
        persistence_secret_key_env,
        plugins: ctx.manifest.plugins.resolved(),
        isometric_angle: ctx.manifest.rendering_2d.isometric_angle,
    };
    let toml = toml::to_string_pretty(&manifest)
        .map_err(|e| CliError::Other(format!("failed to serialize runtime metadata: {e}")))?;
    std::fs::write(data_dir.join("runtime.toml"), toml)?;
    Ok(())
}

fn packed_node_path_for_startup_scene(path: &str) -> Option<String> {
    let source = Path::new(path);
    if source.extension().and_then(|value| value.to_str()) != Some("acacia") {
        return None;
    }

    let relative = source
        .strip_prefix("assets/scenes")
        .or_else(|_| source.strip_prefix("Assets/Scenes"))
        .or_else(|_| source.strip_prefix("scenes"))
        .unwrap_or_else(|_| {
            source
                .file_name()
                .map(Path::new)
                .unwrap_or_else(|| Path::new("main.acacia"))
        });
    let mut packed = PathBuf::from("scenes").join(relative);
    packed.set_extension("bin");
    Some(packed.to_string_lossy().replace('\\', "/"))
}

fn default_persistence_encryption() -> String {
    "none".to_string()
}

fn default_persistence_integrity() -> String {
    "none".to_string()
}

// ---------------------------------------------------------------------------
// Content group file format
// ---------------------------------------------------------------------------

const GROUP_MAGIC: [u8; 4] = *b"AGRP";
const GROUP_VERSION: u32 = 1;

fn parse_compression(s: &str) -> Compression {
    match s.to_lowercase().as_str() {
        "none" => Compression::None,
        "zstd" => Compression::Zstd,
        _ => Compression::Lz4,
    }
}

/// Derive a simple type name from the file extension of the asset's source path.
fn type_name_from_path(path: &str) -> &str {
    let path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    match path.rsplit('.').next().unwrap_or("") {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" => "Texture",
        "glb" | "gltf" | "obj" | "fbx" => "Mesh",
        "wav" | "ogg" | "mp3" | "flac" => "AudioClip",
        "acmorph" | "morph" => "MorphTargetData",
        "acacia" => "Node",
        // `.acaciadata` carries its type in a `type = "..."` header, not
        // the extension. Fall through to `TextAsset` here — the registry
        // entry written by `copy_importer.rs` reads the header and
        // overrides this best-guess.
        "acaciadata" | "txt" | "json" | "toml" | "yaml" => "TextAsset",
        _ => "BinaryAsset",
    }
}

/// Index of cache files by [`AssetId`]. Built with one `read_dir` per
/// profile root so content-group packing does `O(1)` per-asset lookup
/// instead of repeatedly scanning large cache directories.
struct CacheFileIndex {
    by_id: std::collections::HashMap<AssetId, PathBuf>,
}

impl CacheFileIndex {
    fn build(cache_dir: &Path, primary_profile: &str) -> Result<Self, CliError> {
        let mut roots: Vec<PathBuf> = Vec::new();
        roots.push(cache_dir.join(primary_profile));
        if cache_dir.exists() {
            for entry in std::fs::read_dir(cache_dir)? {
                let entry = entry?;
                if entry.path().is_dir() && entry.file_name() != primary_profile {
                    roots.push(entry.path());
                }
            }
        }
        roots.push(cache_dir.to_path_buf());

        // Profile-precedence: later roots only fill in misses, so the target
        // profile wins. Within a single root, prefer `.bin` over sibling
        // outputs to preserve the legacy extension choice.
        let mut by_id: std::collections::HashMap<AssetId, PathBuf> =
            std::collections::HashMap::new();
        for root in roots {
            if !root.exists() {
                continue;
            }
            let read = match std::fs::read_dir(&root) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let mut root_entries: std::collections::HashMap<AssetId, PathBuf> =
                std::collections::HashMap::new();
            for entry in read {
                let Ok(entry) = entry else { continue };
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                // Filenames are `<asset_id>.<ext>` — the asset id is
                // the prefix up to the first `.`. UUIDs never contain
                // `.`, so a single split is enough.
                let Some((id_str, _ext)) = name.split_once('.') else {
                    continue;
                };
                let Ok(id) = id_str.parse::<AssetId>() else {
                    continue;
                };
                if by_id.contains_key(&id) {
                    continue;
                }
                // Prefer `.bin` over other extensions inside this root to
                // keep parity with the prior code that returned `.bin`
                // immediately on a hit.
                let prefer = name.ends_with(".bin");
                match root_entries.get(&id) {
                    Some(existing) if !prefer => {
                        let _ = existing;
                        continue;
                    }
                    _ => {
                        root_entries.insert(id, path);
                    }
                }
            }
            for (id, path) in root_entries {
                by_id.entry(id).or_insert(path);
            }
        }
        Ok(CacheFileIndex { by_id })
    }

    fn lookup(&self, asset_id: AssetId) -> Option<PathBuf> {
        self.by_id.get(&asset_id).cloned()
    }
}

/// Write a single `.group` file and return catalog entries for the
/// assets it contains.
fn write_group_file(
    group_id: GroupId,
    group_name: &str,
    compression: Compression,
    assets: &[(AssetId, String, String, Vec<u8>)],
    output_dir: &Path,
    asset_labels: &HashMap<String, Vec<AssetId>>,
) -> Result<(PathBuf, Vec<CatalogEntry>), CliError> {
    let filename = format!("{group_name}.group");
    let out_path = output_dir.join(&filename);

    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(&GROUP_MAGIC);
    buf.extend_from_slice(&GROUP_VERSION.to_le_bytes());
    buf.extend_from_slice(&(assets.len() as u32).to_le_bytes());
    buf.push(match compression {
        Compression::None => 0,
        Compression::Lz4 => 1,
        Compression::Zstd => 2,
    });

    let mut entries = Vec::new();
    let mut offset: u64 = 0;

    for (asset_id, source_path, type_name, raw_data) in assets {
        let compressed = acacia_loader::compress(raw_data, compression)?;
        let uncompressed_size = raw_data.len() as u32;
        let compressed_size = compressed.len() as u32;

        buf.extend_from_slice(asset_id.uuid().as_bytes());
        buf.extend_from_slice(&compressed_size.to_le_bytes());
        buf.extend_from_slice(&compressed);

        let mut labels_for_asset = Vec::new();
        for (label, ids) in asset_labels {
            if ids.contains(asset_id) {
                labels_for_asset.push(label.clone());
            }
        }
        labels_for_asset.sort();

        entries.push(CatalogEntry {
            asset_id: *asset_id,
            type_name: type_name.clone(),
            content_group: group_id,
            offset,
            compressed_size,
            uncompressed_size,
            dependencies: Vec::new(),
            keys: vec![source_path.clone()],
            labels: labels_for_asset,
        });

        offset += 16 + 4 + compressed_size as u64;
    }

    std::fs::write(&out_path, &buf)?;
    Ok((out_path, entries))
}

fn step_pack_content_groups(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 2.5: packing content groups...");

    let groups_dir = ctx.build_dir.join("data/groups");
    std::fs::create_dir_all(&groups_dir)?;

    let content_groups = &ctx.manifest.assets.content_groups;
    let label_map = &ctx.manifest.assets.labels;

    // Load the asset registry so we can look up source paths by AssetId.
    let registry_path = ctx.project_dir.join("assets.registry");
    let registry = if registry_path.exists() {
        let contents = std::fs::read_to_string(&registry_path)?;
        acacia_asset::AssetRegistry::from_toml(&contents)
            .map_err(|e| CliError::Other(format!("failed to load asset registry: {e}")))?
    } else {
        acacia_asset::AssetRegistry::new()
    };

    // Build the cache-file index once. A naive per-asset `read_dir`
    // scan is O(N*M) and dominates the build for projects with many
    // assets (Flare's catalog has ~86k entries × ~17k assets = ~1.5B
    // stat calls without the index).
    let platform_profile = ctx.target.platform_profile();
    let cache_index = CacheFileIndex::build(&ctx.cache_dir, &platform_profile.name)?;

    // Resolve which AssetIds belong to each content group.
    let mut assigned: HashSet<AssetId> = HashSet::new();
    let mut all_entries: Vec<CatalogEntry> = Vec::new();
    let mut all_groups: Vec<GroupDescriptor> = Vec::new();
    let mut next_group_id: u32 = 1;

    // Sort group names for deterministic output.
    let mut sorted_group_names: Vec<&String> = content_groups.keys().collect();
    sorted_group_names.sort();

    for group_name in &sorted_group_names {
        let config = &content_groups[*group_name];
        let compression = parse_compression(&config.compression);
        let group_id = GroupId(next_group_id);
        next_group_id += 1;

        // Collect asset IDs from all labels this group references.
        let mut group_asset_ids: Vec<AssetId> = Vec::new();
        for label_name in &config.labels {
            if let Some(ids) = label_map.get(label_name) {
                for id in ids {
                    if !group_asset_ids.contains(id) {
                        group_asset_ids.push(*id);
                    }
                }
            }
        }

        // Read imported bytes for each asset.
        let mut assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
        for asset_id in &group_asset_ids {
            if let Some(cache_file) = cache_index.lookup(*asset_id) {
                let data = std::fs::read(&cache_file)?;
                let (source_path, type_name) = registry
                    .lookup(*asset_id)
                    .map(|e| {
                        (
                            e.path.clone(),
                            e.type_name
                                .clone()
                                .unwrap_or_else(|| type_name_from_path(&e.path).to_string()),
                        )
                    })
                    .unwrap_or_default();
                assets.push((*asset_id, source_path, type_name, data));
                assigned.insert(*asset_id);
            }
        }

        if assets.is_empty() {
            continue;
        }

        let filename = format!("{group_name}.group");
        let (_, entries) = write_group_file(
            group_id,
            group_name,
            compression,
            &assets,
            &groups_dir,
            label_map,
        )?;

        all_groups.push(GroupDescriptor {
            id: group_id,
            file: format!("groups/{filename}"),
            compression,
            always_loaded: config.always_loaded,
        });
        all_entries.extend(entries);

        eprintln!(
            "  group '{}': {} assets, compression={:?}",
            group_name,
            assets.len(),
            compression,
        );
    }

    // Collect unassigned assets into `default` group.
    let mut default_assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
    for entry in registry.all_entries() {
        if assigned.contains(&entry.id) {
            continue;
        }
        if let Some(cache_file) = cache_index.lookup(entry.id) {
            let data = std::fs::read(&cache_file)?;
            let type_name = entry
                .type_name
                .clone()
                .unwrap_or_else(|| type_name_from_path(&entry.path).to_string());
            default_assets.push((entry.id, entry.path.clone(), type_name, data));
        }
    }

    if !default_assets.is_empty() {
        let group_id = GroupId(next_group_id);
        let filename = "default.group";

        let (_, entries) = write_group_file(
            group_id,
            "default",
            Compression::Lz4,
            &default_assets,
            &groups_dir,
            label_map,
        )?;

        all_groups.push(GroupDescriptor {
            id: group_id,
            file: format!("groups/{filename}"),
            compression: Compression::Lz4,
            always_loaded: false,
        });
        all_entries.extend(entries);

        eprintln!("  group 'default': {} assets", default_assets.len());
    }

    // Store entries and groups in the build dir for the catalog step to pick up.
    let catalog_staging = ctx.build_dir.join("data/.catalog_staging");
    std::fs::create_dir_all(&catalog_staging)?;

    let entries_toml = toml::to_string(&CatalogStaging {
        entries: all_entries,
        groups: all_groups,
    })
    .map_err(|e| CliError::Other(format!("failed to serialize catalog staging: {e}")))?;
    std::fs::write(catalog_staging.join("staging.toml"), entries_toml)?;

    eprintln!("  content group packing complete");
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CatalogStaging {
    #[serde(default)]
    entries: Vec<CatalogEntry>,
    #[serde(default)]
    groups: Vec<GroupDescriptor>,
}

fn step_generate_catalog(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 2.6: generating catalog...");

    let data_dir = ctx.build_dir.join("data");
    let staging_path = data_dir.join(".catalog_staging/staging.toml");

    if !staging_path.exists() {
        eprintln!("  no catalog staging data, skipping");
        return Ok(());
    }

    let staging_content = std::fs::read_to_string(&staging_path)?;
    let staging: CatalogStaging = toml::from_str(&staging_content)
        .map_err(|e| CliError::Other(format!("failed to parse catalog staging: {e}")))?;

    // Write binary catalog.
    let catalog_bytes = BinaryCatalog::encode(&staging.entries, &staging.groups);
    std::fs::write(data_dir.join("catalog.bin"), &catalog_bytes)?;

    // For debug builds, also write a human-readable TOML catalog.
    if ctx.profile == BuildProfile::Dev {
        let toml_content = toml::to_string_pretty(&staging)
            .map_err(|e| CliError::Other(format!("failed to serialize catalog TOML: {e}")))?;
        std::fs::write(data_dir.join("catalog.toml"), toml_content)?;
        eprintln!("  wrote catalog.toml (debug)");
    }

    // Clean up staging.
    let _ = std::fs::remove_dir_all(data_dir.join(".catalog_staging"));

    eprintln!(
        "  catalog generated: {} entries, {} groups",
        staging.entries.len(),
        staging.groups.len(),
    );
    Ok(())
}

fn step_compile_csharp(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    eprintln!("step 3: compiling C#...");

    let output_dir = if ctx.target.is_web() {
        ctx.build_dir.join("scripts-wasm")
    } else {
        ctx.build_dir.join("scripts-native")
    };

    let scripts_dir = ctx.asset_dir.join("scripts");
    let csproj = find_csproj(&scripts_dir);

    let Some(csproj) = csproj else {
        eprintln!("  no .csproj found in assets/scripts/, skipping");
        std::fs::create_dir_all(&output_dir)?;
        return Ok(output_dir);
    };

    if !ctx.profile.uses_nativeaot() {
        build_coreclr_project(
            &csproj,
            &output_dir,
            "Debug",
            &ctx.cache_dir.join("field-scanner/project"),
        )?;
        eprintln!("  CoreCLR script build complete");
    } else if ctx.target.is_web() {
        ensure_source_generator_dll()?;
        let injected_targets = inject_source_generator_targets(&csproj)?;
        let builder = acacia_scripting_build::WasmAotBuilder::new(&csproj)
            .output_dir(&output_dir)
            .configuration("Release");
        let result = builder.build();
        injected_targets.cleanup()?;
        result?;
        eprintln!("  WASM AOT compilation complete");
    } else {
        // Inject Directory.Build.targets so the user game csproj gets the
        // Acacia source generator (and thus GeneratedRuntimeBootstrap with the
        // FFI exports). Without this the user assembly has no [UnmanagedCallersOnly]
        // surface and `dlsym(library, "acacia_managed_init")` from the Rust
        // host returns null.
        ensure_source_generator_dll()?;
        let injected_targets = inject_source_generator_targets(&csproj)?;
        let builder = acacia_scripting_build::NativeAotBuilder::new(&csproj)
            .output_dir(&output_dir)
            .configuration("Release")
            .runtime_identifier(ctx.target.dotnet_rid());
        let result = builder.build();
        injected_targets.cleanup()?;
        result?;
        // The NativeAOT publish emits only the native GameAssembly.dylib into
        // `output_dir`; there is no IL assembly there for Acacia.FieldScanner to
        // reflect over. Produce one with a lightweight CoreCLR build of the same
        // csproj (mirroring `build_coreclr_project`) and scan it so `field_map.bin`
        // lands in `output_dir` for step_link to stage. Unlike the browser path,
        // the NativeAOT runtime loader hard-requires field_map.bin, so this is
        // required, not best-effort.
        generate_field_map_for_nativeaot(
            &csproj,
            &output_dir,
            &ctx.cache_dir.join("field-scanner/il"),
            &ctx.cache_dir.join("field-scanner/project"),
        )?;
        eprintln!("  NativeAOT compilation complete");
    }

    // Compile package scripts
    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;

        let patterns = &manifest.exports.scripts;
        if patterns.is_empty() {
            continue;
        }

        let scripts = acacia_pkg::csharp::collect_package_scripts(dir, patterns);
        if scripts.is_empty() {
            eprintln!("  package '{name}': no C# scripts found, skipping");
            continue;
        }

        let assembly_name = acacia_pkg::csharp::package_assembly_name(name);
        eprintln!(
            "  package '{name}': compiling {} scripts -> {assembly_name}.dll",
            scripts.len()
        );

        // Find .csproj in the package's dotnet directory
        let dotnet_dir = dir.join(format!("dotnet/{assembly_name}"));
        let pkg_csproj = find_csproj(&dotnet_dir);

        let Some(pkg_csproj) = pkg_csproj else {
            eprintln!(
                "  package '{name}': no .csproj found in {}, skipping",
                dotnet_dir.display()
            );
            continue;
        };

        if !ctx.profile.uses_nativeaot() {
            let package_output_dir = output_dir.join(&assembly_name);
            build_coreclr_project(
                &pkg_csproj,
                &package_output_dir,
                "Debug",
                &ctx.cache_dir
                    .join("field-scanner/packages")
                    .join(&assembly_name),
            )?;
        } else if ctx.target.is_web() {
            let builder = acacia_scripting_build::WasmAotBuilder::new(&pkg_csproj)
                .output_dir(&output_dir)
                .configuration("Release");
            builder.build()?;
        } else {
            let builder = acacia_scripting_build::NativeAotBuilder::new(&pkg_csproj)
                .output_dir(&output_dir)
                .configuration("Release")
                .runtime_identifier(ctx.target.dotnet_rid());
            builder.build()?;
            run_field_scanner_if_assembly_exists(
                &pkg_csproj,
                &output_dir,
                &ctx.cache_dir
                    .join("field-scanner/packages")
                    .join(&assembly_name),
            )?;
        }

        eprintln!("  package '{name}': compiled {assembly_name}.dll");
    }

    Ok(output_dir)
}

fn build_coreclr_project(
    csproj: &Path,
    output_dir: &Path,
    configuration: &str,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    std::fs::create_dir_all(output_dir)?;

    // The script csproj only needs to reference Acacia.Engine -- we silently
    // attach the source generator here so the user's project doesn't have
    // to know about engine-internal analyzers. Without this the FieldScanner
    // step downstream fails with "Generated ECS field manifest not found".
    let injected_targets = inject_source_generator_targets(csproj)?;

    let build_status = std::process::Command::new("dotnet")
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(output_dir)
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .output();

    // Always tear down the injected targets file before propagating errors.
    let _ = injected_targets.cleanup();

    let output =
        build_status.map_err(|e| CliError::Other(format!("failed to run dotnet build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet build failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner(csproj, output_dir, field_scan_output_dir, true)
}

/// Side-effect guard returned from [`inject_source_generator_targets`]. Wraps
/// the targets-file path so the caller can clean it up after `dotnet build`
/// runs, regardless of exit status.
struct InjectedTargets {
    path: Option<PathBuf>,
    generated_main: Option<PathBuf>,
    generated_bridge: Option<PathBuf>,
}

impl InjectedTargets {
    fn cleanup(self) -> std::io::Result<()> {
        if let Some(path) = self.path {
            std::fs::remove_file(&path)?;
        }
        if let Some(path) = self.generated_main {
            std::fs::remove_file(&path)?;
        }
        if let Some(path) = self.generated_bridge {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }
}

/// Write a temporary `Directory.Build.targets` next to the user's script
/// csproj that injects the Acacia source generator as an analyzer. This
/// matches what `Acacia.FieldScanner/TestFixtures.csproj` does explicitly
/// and unblocks user projects that only reference the engine.
/// Ensure the Roslyn analyzer DLL we reference from the AOT publish paths'
/// `Directory.Build.targets` is built and current. Both WASM AOT and Native
/// AOT use a prebuilt `<Analyzer Include="…dll" />` rather than a
/// `<ProjectReference>` because the ProjectReference graph trips
/// `PublishTrimmed=true` / `PublishAot=true` against the netstandard2.0
/// generator csproj (NETSDK1124 / NETSDK1207). That means the source generator
/// output ships only as fresh as the last manual build of the SourceGenerator
/// csproj. Run `dotnet build -c Release` once per build so edits to
/// `BehaviourRegistrationGenerator.cs` actually surface. The build is
/// incremental (~1s when up-to-date).
fn ensure_source_generator_dll() -> Result<(), CliError> {
    let csproj =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Release")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke `dotnet build` for the Acacia source generator: {err}"
            ))
        })?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "Acacia source generator build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }
    Ok(())
}

///
/// If the user already supplied a `Directory.Build.targets`, leave it
/// alone -- their project knows what it's doing.
fn inject_source_generator_targets(csproj: &Path) -> Result<InjectedTargets, CliError> {
    let Some(scripts_dir) = csproj.parent() else {
        return Ok(InjectedTargets {
            path: None,
            generated_main: None,
            generated_bridge: None,
        });
    };
    let targets_path = scripts_dir.join("Directory.Build.targets");
    if targets_path.exists() {
        return Ok(InjectedTargets {
            path: None,
            generated_main: None,
            generated_bridge: None,
        });
    }

    let generator_csproj =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    let generator_dll = workspace_root().join(
        "dotnet/Acacia/SourceGenerator/bin/Release/netstandard2.0/Acacia.SourceGenerator.dll",
    );
    let browser_ffi = workspace_root().join("dotnet/Acacia/Engine/Web/acacia_ffi.c");
    let generated_main_path = scripts_dir.join("AcaciaBrowserProgram.g.cs");
    let generated_bridge_path = scripts_dir.join("AcaciaBrowserBridge.g.cs");

    // For AOT publishes (browser-wasm and Native AOT) we use a pre-built
    // analyzer DLL (`<Analyzer>`) rather than `<ProjectReference>`: both
    // PublishTrimmed (browser-wasm) and PublishAot (Native AOT) walk the
    // project-reference graph and choke on the analyzer csproj's
    // netstandard2.0 target framework (NETSDK1124 / NETSDK1207). CoreCLR
    // builds use the ProjectReference path so the analyzer source-of-truth
    // stays one csproj that MSBuild builds on demand.
    let body = format!(
        r#"<Project>
  <!-- Auto-generated by acacia build. Removed at the end of the build. -->
  <PropertyGroup>
    <!-- The generated ScriptSync.g.cs uses `fixed` pointers; user csproj
         may omit AllowUnsafeBlocks, so enable it here. -->
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <!-- Marks this assembly as the game's leaf assembly. The Acacia source
         generator emits GeneratedRuntimeBootstrap (FFI surface) only in
         assemblies that set this. Acacia.Engine.csproj does not set it,
         so the engine library stops emitting duplicate FFI symbols. -->
    <AcaciaGameAssembly>true</AcaciaGameAssembly>
  </PropertyGroup>
  <ItemGroup>
    <CompilerVisibleProperty Include="AcaciaGameAssembly" />
  </ItemGroup>
  <PropertyGroup Condition="'$(AcaciaBrowserWasm)' == 'true'">
    <DefineConstants>$(DefineConstants);ACACIA_BROWSER_WASM</DefineConstants>
    <!-- StartupObject is only valid when producing an Exe (the WASM AOT
         publish sets -p:OutputType=Exe). Plain `dotnet build` against the
         user csproj keeps OutputType=Library, so suppress it there. -->
    <StartupObject Condition="'$(OutputType)' == 'Exe'">Acacia.Engine.AcaciaBrowserProgram</StartupObject>
  </PropertyGroup>
  <PropertyGroup Condition="'$(AcaciaNativeAot)' == 'true'">
    <!-- Native AOT publish: produce a shared library so the Rust host's
         dlsym(library, "acacia_managed_init") can find the entry point.
         Default OutputType for the user game csproj is Library; combined
         with NativeLib=Shared the AOT compiler emits libGameAssembly.dylib
         with [UnmanagedCallersOnly] methods as exported symbols. -->
    <NativeLib>Shared</NativeLib>
  </PropertyGroup>
  <ItemGroup Condition="'$(AcaciaNativeAot)' == 'true'">
    <!-- Without these, the trimmer drops [UnmanagedCallersOnly] methods in
         Acacia.Engine.dll (NativeEntry, DataBridge, etc.) because nothing
         in the user assembly statically references them — they bind via
         FFI at runtime. Rooting both assemblies keeps the entire FFI
         surface in the published dylib. -->
    <TrimmerRootAssembly Include="$(AssemblyName)" />
    <TrimmerRootAssembly Include="Acacia.Engine" />
  </ItemGroup>
  <ItemGroup Condition="'$(AcaciaBrowserWasm)' != 'true' and '$(AcaciaNativeAot)' != 'true'">
    <ProjectReference Include="{generator_csproj}"
                      OutputItemType="Analyzer"
                      ReferenceOutputAssembly="false" />
  </ItemGroup>
  <ItemGroup Condition="'$(AcaciaBrowserWasm)' == 'true' or '$(AcaciaNativeAot)' == 'true'">
    <Analyzer Include="{generator_dll}" />
  </ItemGroup>
  <ItemGroup Condition="'$(AcaciaBrowserWasm)' == 'true'">
    <NativeFileReference Include="{browser_ffi}" />
  </ItemGroup>
</Project>
"#,
        generator_csproj = generator_csproj.display(),
        generator_dll = generator_dll.display(),
        browser_ffi = browser_ffi.display()
    );

    std::fs::write(&targets_path, body)?;
    std::fs::write(
        &generated_main_path,
        r#"#if ACACIA_BROWSER_WASM
namespace Acacia.Engine;

internal static class AcaciaBrowserProgram
{
    public static int Main() => 0;
}
#endif
"#,
    )?;
    std::fs::write(&generated_bridge_path, ACACIA_BROWSER_BRIDGE_SOURCE)?;
    Ok(InjectedTargets {
        path: Some(targets_path),
        generated_main: Some(generated_main_path),
        generated_bridge: Some(generated_bridge_path),
    })
}

/// User-source `[JSExport]` bridge written next to the user csproj so the
/// in-tree `Microsoft.Interop.JavaScriptImportGenerator` (which only scans user
/// syntax trees, not output of other generators) picks up the attributes and
/// emits the JS marshaling stubs that `getAssemblyExports` looks up.
///
/// Keep in sync with `loader.js`'s `findManagedBrowserExports` + `bindManagedExports`
/// in `bundle.rs`: every `Browser*` name here is what the JS bridge calls into.
const ACACIA_BROWSER_BRIDGE_SOURCE: &str = r#"// <auto-generated/>
// Written by acacia-cli alongside AcaciaBrowserProgram.g.cs. Lives in the user
// game assembly as ordinary source so JSImportGenerator emits marshaling stubs
// (it only scans user syntax trees, not output of other source generators).
#if ACACIA_BROWSER_WASM
#nullable enable
using System.Runtime.InteropServices.JavaScript;

namespace Acacia.Engine
{
    internal static partial class AcaciaBrowserBridge
    {
        [JSExport]
        public static int BrowserInit() => GeneratedRuntimeBootstrap.InitializeForAcaciaHostManaged();

        [JSExport]
        public static int BrowserVersion() => 1;

        [JSExport]
        public static void BrowserOnAwake([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) => ScriptBridge.InvokeAwake(unchecked((ulong)gcHandle), unchecked((ulong)entityBits));

        [JSExport]
        public static void BrowserOnEnable([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) => ScriptBridge.InvokeEnable(unchecked((ulong)gcHandle), unchecked((ulong)entityBits));

        [JSExport]
        public static void BrowserOnDisable([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) => ScriptBridge.InvokeDisable(unchecked((ulong)gcHandle), unchecked((ulong)entityBits));

        [JSExport]
        public static void BrowserOnStart([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) => ScriptBridge.InvokeStart(unchecked((ulong)gcHandle), unchecked((ulong)entityBits));

        [JSExport]
        public static void BrowserOnUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float deltaTime) => ScriptBridge.InvokeUpdate(unchecked((ulong)gcHandle), unchecked((ulong)entityBits), deltaTime);

        [JSExport]
        public static void BrowserOnFixedUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float fixedDeltaTime) => ScriptBridge.InvokeFixedUpdate(unchecked((ulong)gcHandle), unchecked((ulong)entityBits), fixedDeltaTime);

        [JSExport]
        public static void BrowserOnLateUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float deltaTime) => ScriptBridge.InvokeLateUpdate(unchecked((ulong)gcHandle), unchecked((ulong)entityBits), deltaTime);

        [JSExport]
        public static void BrowserOnDestroy([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) => ScriptBridge.InvokeDestroy(unchecked((ulong)gcHandle), unchecked((ulong)entityBits));

        [JSExport]
        public static void BrowserOnCollision([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, [JSMarshalAs<JSType.BigInt>] long otherEntityBits, int kind, int contactsPtr, int contactsLen, float totalImpulse) => ScriptBridge.InvokeCollision(unchecked((ulong)gcHandle), unchecked((ulong)entityBits), unchecked((ulong)otherEntityBits), checked((byte)kind), (nint)contactsPtr, contactsLen, totalImpulse);

        [JSExport]
        public static void BrowserOnTrigger([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, [JSMarshalAs<JSType.BigInt>] long otherEntityBits, int kind) => ScriptBridge.InvokeTrigger(unchecked((ulong)gcHandle), unchecked((ulong)entityBits), unchecked((ulong)otherEntityBits), checked((byte)kind));

        [JSExport]
        public static void BrowserSyncToEcs([JSMarshalAs<JSType.BigInt>] long gcHandle, int blobPtr, int blobSize, int builtinOffset) => ScriptBridge.InvokeSyncToEcs(unchecked((ulong)gcHandle), (nint)blobPtr, checked((uint)blobSize), checked((uint)builtinOffset));

        [JSExport]
        public static void BrowserSyncFromEcs([JSMarshalAs<JSType.BigInt>] long gcHandle, int blobPtr, int blobSize, int builtinOffset) => ScriptBridge.InvokeSyncFromEcs(unchecked((ulong)gcHandle), (nint)blobPtr, checked((uint)blobSize), checked((uint)builtinOffset));

        [JSExport]
        public static void BrowserSwapEvents() => ScriptBridge.InvokeSwapEvents();

        [JSExport]
        public static int BrowserPlayEnter(int bufPtr, int bufLen, int outBufPtrPtr, int outBufLenPtr) => PlayModeRuntime.InvokeEnter((nint)bufPtr, bufLen, (nint)outBufPtrPtr, (nint)outBufLenPtr);

        [JSExport]
        public static void BrowserPlayExit() => PlayModeRuntime.InvokeExit();

        [JSExport]
        public static void BrowserPlayFree(int ptr) => PlayModeRuntime.InvokeFree((nint)ptr);

        [JSExport]
        public static int BrowserDataLoad(int assetIdPtr, int assetIdLen, [JSMarshalAs<JSType.BigInt>] long typeId, int tomlPtr, int tomlLen) => DataBridge.InvokeLoadDataAsset((nint)assetIdPtr, assetIdLen, unchecked((ulong)typeId), (nint)tomlPtr, tomlLen);

        [JSExport]
        public static int BrowserDataEvict(int assetIdPtr, int assetIdLen) => DataBridge.InvokeEvictDataAsset((nint)assetIdPtr, assetIdLen);

        [JSExport]
        public static int BrowserDataReload(int assetIdPtr, int assetIdLen, int tomlPtr, int tomlLen) => DataBridge.InvokeReloadDataAsset((nint)assetIdPtr, assetIdLen, (nint)tomlPtr, tomlLen);
    }
}
#endif
"#;

fn run_field_scanner_if_assembly_exists(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    run_field_scanner(csproj, output_dir, field_scan_output_dir, false)
}

fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    required: bool,
) -> Result<(), CliError> {
    let assembly_name = managed_assembly_name(csproj);
    let assembly = output_dir.join(format!("{assembly_name}.dll"));
    if !assembly.exists() {
        if required {
            return Err(CliError::Other(format!(
                "compiled script assembly {} was not found",
                assembly.display()
            )));
        }
        return Ok(());
    }

    std::fs::create_dir_all(field_scan_output_dir)?;
    let scanner_project = workspace_root().join("dotnet/Acacia/FieldScanner/FieldScanner.csproj");
    let output = std::process::Command::new("dotnet")
        .arg("run")
        .arg("--project")
        .arg(&scanner_project)
        .arg("--")
        .arg("--assembly")
        .arg(&assembly)
        .arg("--rust-output")
        .arg(field_scan_output_dir)
        .arg("--bin-output")
        .arg(output_dir)
        .output()
        .map_err(|e| CliError::Other(format!("failed to run Acacia.FieldScanner: {e}")))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    Err(CliError::Other(format!(
        "Acacia.FieldScanner failed: stdout: {}\nstderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Generate `field_map.bin` for a NativeAOT build.
///
/// The NativeAOT publish only emits the native shared library into
/// `output_dir`; the IL assembly that `Acacia.FieldScanner` reflects over lives
/// transiently in the project's redirected `obj` tree and never alongside its
/// `Acacia.Engine` dependency. Rather than guess the obj sub-path
/// (configuration/TFM/RID-dependent), do a lightweight CoreCLR `dotnet build`
/// of the same csproj into a temp directory — exactly what
/// `build_coreclr_project` does for the dev profile — which produces an IL
/// `GameAssembly.dll` next to `Acacia.Engine.dll`, then point the scanner at it
/// with `--bin-output` set to `output_dir` so `field_map.bin` lands where
/// `step_link` stages it.
fn generate_field_map_for_nativeaot(
    csproj: &Path,
    output_dir: &Path,
    il_build_dir: &Path,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    std::fs::create_dir_all(il_build_dir)?;

    // Attach the Acacia source generator (without AcaciaNativeAot/PublishAot, so
    // it stays a plain Library IL build) so the generated EcsFieldManifest the
    // scanner reads is present, matching `build_coreclr_project`.
    let injected_targets = inject_source_generator_targets(csproj)?;

    let build_status = std::process::Command::new("dotnet")
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg("Release")
        .arg("-o")
        .arg(il_build_dir)
        .output();

    let _ = injected_targets.cleanup();

    let output =
        build_status.map_err(|e| CliError::Other(format!("failed to run dotnet build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet build (field map IL) failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    // Scan the freshly-built IL assembly and write field_map.bin into the
    // NativeAOT output dir (scripts-native) so step_link stages it. Required:
    // the NativeAOT runtime loader throws if field_map.bin is missing.
    run_field_scanner(csproj, il_build_dir, field_scan_output_dir, true)?;
    let generated = il_build_dir.join("field_map.bin");
    if !generated.exists() {
        return Err(CliError::Other(format!(
            "Acacia.FieldScanner did not produce {}",
            generated.display()
        )));
    }
    std::fs::copy(&generated, output_dir.join("field_map.bin"))?;
    Ok(())
}

fn managed_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn step_compile_runtime(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    let target_triple = ctx.target.rust_target();
    eprintln!(
        "step 4: compiling Rust runtime for {}{}...",
        target_triple,
        if ctx.headless { " (headless)" } else { "" }
    );

    let output_dir = ctx.build_dir.join("runtime");
    std::fs::create_dir_all(&output_dir)?;

    let mut command = std::process::Command::new("cargo");
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(workspace_root().join("Cargo.toml"))
        .arg("-p")
        .arg("acacia-runtime")
        .args(runtime_cargo_target_args(ctx.target))
        .arg("--target")
        .arg(target_triple)
        .arg("--profile")
        .arg(ctx.profile.cargo_profile())
        .arg("--target-dir")
        .arg(&output_dir);
    // W7: propagate the workspace-level `server` feature through to the
    // cargo invocation when `--headless` was passed on the CLI. The
    // feature gate cascades from `acacia-runtime/server` to
    // `acacia-net/server`, `acacia-window/server`, `acacia-render/server`,
    // etc., matching the ServerPlugins exclusion list in
    // the design notes. Client-only paths drop out via
    // `#[cfg(not(feature = "server"))]`.
    if ctx.headless {
        command.arg("--features").arg("server");
    }
    configure_runtime_build_env(ctx.target, &mut command)?;

    let output = command
        .output()
        .map_err(|e| CliError::Other(format!("failed to run cargo build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "cargo build failed: {}",
            stderr.trim()
        )));
    }

    let profile_dir = if ctx.profile.cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.profile.cargo_profile()
    };
    let artifact_dir = output_dir.join(target_triple).join(profile_dir);

    eprintln!("  runtime compiled to {}", artifact_dir.display());
    Ok(artifact_dir)
}

fn step_link(
    ctx: &BuildContext,
    runtime_dir: &Path,
    scripts_dir: &Path,
) -> Result<PathBuf, CliError> {
    eprintln!(
        "step 5: staging runtime + scripts for {}...",
        ctx.target.as_str()
    );

    let output_dir = ctx.build_dir.join("linked");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let app_name = &ctx.manifest.project.name;
    copy_payload_dir(&ctx.build_dir.join("data"), &output_dir.join("data"))?;
    copy_payload_dir(scripts_dir, &output_dir.join("scripts"))?;
    prune_non_runtime_script_artifacts(&output_dir.join("scripts"))?;

    // Stage field_map.bin next to the executable as well as under scripts/.
    // Under NativeAOT single-file, ScriptRuntime's Assembly.Location is empty,
    // so the loader relies on AppContext.BaseDirectory (the executable dir).
    // Belt-and-braces with the loader's `scripts/field_map.bin` candidate.
    if !ctx.target.is_web() {
        let staged_field_map = output_dir.join("scripts").join("field_map.bin");
        if staged_field_map.exists() {
            std::fs::copy(&staged_field_map, output_dir.join("field_map.bin"))?;
        }
    }

    match ctx.target {
        TargetPlatform::Windows => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let exe_path = output_dir.join(format!("{app_name}.exe"));
            std::fs::copy(runtime, &exe_path)?;
            eprintln!("  staged executable: {}", exe_path.display());
        }
        TargetPlatform::Linux | TargetPlatform::MacOS => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let exe_path = output_dir.join(app_name);
            std::fs::copy(runtime, &exe_path)?;
            make_executable(&exe_path)?;
            eprintln!("  staged executable: {}", exe_path.display());
        }
        TargetPlatform::Web => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let wasm_path = output_dir.join(
                runtime
                    .file_name()
                    .unwrap_or_else(|| std::ffi::OsStr::new("acacia-runtime.wasm")),
            );
            std::fs::copy(runtime, &wasm_path)?;
            copy_artifacts(scripts_dir, &output_dir, "wasm")?;
            copy_artifacts(scripts_dir, &output_dir, "js")?;
            eprintln!("  staged WebGPU wasm: {}", wasm_path.display());
        }
        TargetPlatform::Android => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let lib_path = output_dir.join("libacacia_runtime.so");
            std::fs::copy(runtime, &lib_path)?;
            eprintln!("  staged Android native library: {}", lib_path.display());
        }
        TargetPlatform::Ios => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let lib_path = output_dir.join("libacacia_runtime.a");
            std::fs::copy(runtime, &lib_path)?;
            eprintln!("  staged iOS static library: {}", lib_path.display());
        }
    }
    Ok(output_dir)
}

fn step_bundle(ctx: &BuildContext, linked_dir: &Path) -> Result<PathBuf, CliError> {
    eprintln!("step 6: bundling for {}...", ctx.target.as_str());

    let output_dir = ctx.build_dir.join("bundle");
    std::fs::create_dir_all(&output_dir)?;

    let app_name = &ctx.manifest.project.name;

    let executable = match ctx.target {
        TargetPlatform::Windows => linked_dir.join(format!("{}.exe", app_name)),
        _ => linked_dir.join(app_name),
    };

    match ctx.target {
        TargetPlatform::MacOS => {
            crate::bundle::bundle_macos(&output_dir, app_name, &executable)?;
            eprintln!("  bundled macOS .app to {}", output_dir.display());
        }
        TargetPlatform::Windows => {
            crate::bundle::bundle_windows(&output_dir, app_name, &executable)?;
            eprintln!("  bundled Windows package to {}", output_dir.display());
        }
        TargetPlatform::Linux => {
            crate::bundle::bundle_linux(&output_dir, app_name, &executable)?;
            eprintln!("  bundled Linux package to {}", output_dir.display());
        }
        TargetPlatform::Web => {
            crate::bundle::bundle_webgpu(&output_dir, app_name, linked_dir)?;
            let web_overlay = ctx.project_dir.join("web");
            if web_overlay.exists() {
                crate::bundle::copy_web_overlay(&web_overlay, &output_dir)?;
                eprintln!("  copied web overlay from {}", web_overlay.display());
            }
            eprintln!("  bundled WebGPU package to {}", output_dir.display());
        }
        TargetPlatform::Android => {
            crate::bundle::bundle_android(&output_dir, app_name, linked_dir)?;
            eprintln!(
                "  bundled Android Gradle project to {}",
                output_dir.display()
            );
        }
        TargetPlatform::Ios => {
            crate::bundle::bundle_ios(&output_dir, app_name, linked_dir)?;
            eprintln!(
                "  bundled iOS Xcode-ready project to {}",
                output_dir.display()
            );
        }
    }

    Ok(output_dir)
}

fn runtime_cargo_target_args(target: TargetPlatform) -> Vec<&'static str> {
    if target.is_mobile() || target.is_web() {
        // Mobile targets need the cdylib/staticlib for JNI/Frameworks linkage,
        // and the web target needs the cdylib because all `#[wasm_bindgen]`
        // exports live in the library crate. Building --bin against the wasm
        // target produces an artifact stripped of wasm-bindgen symbols, which
        // wasm-bindgen-cli then rejects.
        vec!["--lib"]
    } else {
        vec!["--bin", "acacia-runtime"]
    }
}

fn configure_runtime_build_env(
    target: TargetPlatform,
    command: &mut std::process::Command,
) -> Result<(), CliError> {
    if target != TargetPlatform::Android {
        return Ok(());
    }

    let ndk = resolve_android_ndk().ok_or_else(|| {
        CliError::Other(
            "Android build requires the Android NDK. Set ANDROID_NDK_HOME or install an NDK under ANDROID_HOME/ndk.".to_string(),
        )
    })?;
    let bin_dir = android_prebuilt_bin_dir(&ndk).ok_or_else(|| {
        CliError::Other(format!(
            "Android NDK at {} does not contain an LLVM prebuilt toolchain",
            ndk.display()
        ))
    })?;
    let clang = bin_dir.join("aarch64-linux-android26-clang");
    let ar = bin_dir.join("llvm-ar");
    if !clang.exists() {
        return Err(CliError::Other(format!(
            "Android NDK is missing {}",
            clang.display()
        )));
    }
    if !ar.exists() {
        return Err(CliError::Other(format!(
            "Android NDK is missing {}",
            ar.display()
        )));
    }

    command.env("ANDROID_NDK_HOME", &ndk);
    command.env("CC_aarch64_linux_android", &clang);
    command.env("AR_aarch64_linux_android", &ar);
    command.env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", &clang);
    Ok(())
}

fn resolve_android_ndk() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("ANDROID_NDK_HOME") {
        let path = PathBuf::from(value);
        if path.exists() {
            return Some(path);
        }
    }

    let mut sdk_roots = Vec::new();
    if let Some(value) = std::env::var_os("ANDROID_HOME") {
        sdk_roots.push(PathBuf::from(value));
    }
    if let Some(value) = std::env::var_os("ANDROID_SDK_ROOT") {
        sdk_roots.push(PathBuf::from(value));
    }
    if let Some(home) = std::env::var_os("HOME") {
        sdk_roots.push(PathBuf::from(home).join("Library/Android/sdk"));
    }

    for sdk in sdk_roots {
        let ndk_dir = sdk.join("ndk");
        if !ndk_dir.exists() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&ndk_dir) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        versions.sort();
        if let Some(path) = versions.pop() {
            return Some(path);
        }
    }

    None
}

fn android_prebuilt_bin_dir(ndk: &Path) -> Option<PathBuf> {
    let prebuilt = ndk.join("toolchains/llvm/prebuilt");
    let entries = std::fs::read_dir(prebuilt).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs.pop().map(|path| path.join("bin"))
}

fn collect_files_with_ext(dir: &Path, ext: &str) -> Result<Vec<PathBuf>, CliError> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let files = walk_files(dir)?;
    Ok(files
        .into_iter()
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
        .collect())
}

fn copy_artifacts(src_dir: &Path, dst_dir: &Path, ext: &str) -> Result<(), CliError> {
    if !src_dir.exists() {
        return Ok(());
    }
    for file in collect_files_with_ext(src_dir, ext)? {
        if let Some(name) = file.file_name() {
            std::fs::copy(&file, dst_dir.join(name))?;
        }
    }
    Ok(())
}

fn find_runtime_artifact(target: TargetPlatform, runtime_dir: &Path) -> Result<PathBuf, CliError> {
    let files = walk_files(runtime_dir)?;
    let mut candidates: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| match target {
                    TargetPlatform::Windows => name == "acacia-runtime.exe",
                    TargetPlatform::Linux | TargetPlatform::MacOS => name == "acacia-runtime",
                    // The cdylib output is `acacia_runtime.wasm` (underscore).
                    // Cargo also emits a `--bin` artifact named
                    // `acacia-runtime.wasm` (dash) that does not contain the
                    // `#[wasm_bindgen]` exports. Match the underscore name
                    // exactly so wasm-bindgen sees the right module.
                    TargetPlatform::Web => name == "acacia_runtime.wasm",
                    TargetPlatform::Android => name == "libacacia_runtime.so",
                    TargetPlatform::Ios => name == "libacacia_runtime.a",
                })
                .unwrap_or(false)
        })
        .collect();
    // Prefer top-level cargo target outputs over `deps/<hash>.wasm` copies.
    candidates.sort_by_key(|p| {
        let depth = p.components().count();
        (depth, p.clone())
    });
    candidates.into_iter().next().ok_or_else(|| {
        CliError::Other(format!(
            "runtime artifact for {} not found in {}",
            target.as_str(),
            runtime_dir.display()
        ))
    })
}

fn copy_payload_dir(src: &Path, dst: &Path) -> Result<(), CliError> {
    if !src.exists() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)?;
    Ok(())
}

/// Remove script-staging artefacts that the CoreCLR runtime should not see:
///   * Source-generator analyzer assemblies (`Acacia.SourceGenerator.*`) — these
///     are netstandard2.0 build-time analyzers, never used at runtime.
///   * Any `*.runtimeconfig.json` whose stem is not the entry assembly. The
///     runtime's loader picks the first `*.runtimeconfig.json` alphabetically;
///     if the engine's runtimeconfig is left in place, GameAssembly never loads.
///     Acacia.Engine.dll itself is fine to leave behind — it's pulled in via
///     GameAssembly.deps.json.
fn prune_non_runtime_script_artifacts(scripts_dir: &Path) -> Result<(), CliError> {
    if !scripts_dir.exists() {
        return Ok(());
    }
    let mut entry_stem: Option<String> = None;
    for entry in std::fs::read_dir(scripts_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        // Identify the project's entry assembly by looking for the runtimeconfig
        // that is *not* one of the engine's own stems.
        if name.ends_with(".runtimeconfig.json")
            && !name.starts_with("Acacia.Engine.")
            && !name.starts_with("Acacia.SourceGenerator.")
        {
            let stem = name.trim_end_matches(".runtimeconfig.json").to_string();
            entry_stem = Some(stem);
            break;
        }
    }
    for entry in std::fs::read_dir(scripts_dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };

        // Match the analyzer assembly stem with a trailing dot so we only
        // drop `Acacia.SourceGenerator.dll`/`.pdb`/`.runtimeconfig.json`/
        // `.runtimeconfig.dev.json`/`.deps.json` and never an unrelated
        // assembly that happens to share the prefix.
        let drop = if name.starts_with("Acacia.SourceGenerator.") {
            true
        } else if name.ends_with(".runtimeconfig.json") || name.ends_with(".runtimeconfig.dev.json")
        {
            if let Some(stem) = entry_stem.as_deref() {
                !name.starts_with(stem)
            } else {
                // No entry runtimeconfig found — keep everything (don't break the build).
                false
            }
        } else {
            false
        };

        if drop {
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn make_executable(path: &Path) -> Result<(), CliError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn find_csproj(dir: &Path) -> Option<PathBuf> {
    if !dir.exists() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("csproj") {
            return Some(path);
        }
    }
    None
}

fn walk_files(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    walk_files_inner(dir, &mut files)?;
    Ok(files)
}

fn walk_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_loader::Catalog;
    use std::str::FromStr;

    #[test]
    fn build_context_construction() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test-game"

[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        assert_eq!(ctx.manifest.project.name, "test-game");
        assert_eq!(
            ctx.build_dir,
            project_dir.join("build/x86_64-unknown-linux-gnu/dev")
        );
        assert_eq!(ctx.cache_dir, project_dir.join(".acacia-cache"));
        assert_eq!(ctx.asset_dir, project_dir.join("assets"));
    }

    #[test]
    fn empty_import_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_import(&ctx).unwrap();
    }

    #[test]
    fn import_preserves_preassigned_asset_ids() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        let fixed_id = AssetId::from_uuid(uuid::Uuid::from_u128(
            0x11111111_2222_3333_4444_555555555555,
        ));

        std::fs::create_dir_all(project_dir.join("assets/data")).unwrap();
        std::fs::write(project_dir.join("assets/data/payload.txt"), b"payload").unwrap();
        std::fs::write(
            project_dir.join("assets.registry"),
            format!(
                r#"
[[assets]]
id = "{fixed_id}"
path = "assets/data/payload.txt"
type_name = "TextAsset"
"#
            ),
        )
        .unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_import(&ctx).unwrap();

        // Step 1 keys the cache directory by platform profile: the default
        // profile name is `"desktop"`.
        assert!(ctx
            .cache_dir
            .join("desktop")
            .join(format!("{fixed_id}.bin"))
            .exists());
        let registry_source = std::fs::read_to_string(project_dir.join("assets.registry")).unwrap();
        let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();
        assert!(registry.lookup(fixed_id).is_some());
    }

    #[test]
    fn web_import_uses_web_profile_cache() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        let fixed_id = AssetId::from_uuid(uuid::Uuid::from_u128(
            0xaaaaaaaa_bbbb_cccc_dddd_eeeeeeeeeeee,
        ));

        std::fs::create_dir_all(project_dir.join("assets/data")).unwrap();
        std::fs::write(project_dir.join("assets/data/payload.txt"), b"payload").unwrap();
        std::fs::write(
            project_dir.join("assets.registry"),
            format!(
                r#"
[[assets]]
id = "{fixed_id}"
path = "assets/data/payload.txt"
type_name = "TextAsset"
"#
            ),
        )
        .unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Web).unwrap();
        step_import(&ctx).unwrap();

        assert!(ctx
            .cache_dir
            .join("web")
            .join(format!("{fixed_id}.bin"))
            .exists());
        assert!(!ctx
            .cache_dir
            .join("desktop")
            .join(format!("{fixed_id}.bin"))
            .exists());
    }

    #[test]
    fn cache_file_index_prefers_target_profile_over_desktop() {
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().join(".acacia-cache");
        let id = AssetId::new();

        std::fs::create_dir_all(cache_dir.join("web")).unwrap();
        std::fs::create_dir_all(cache_dir.join("desktop")).unwrap();
        let web_path = cache_dir.join("web").join(format!("{id}.tex"));
        let desktop_path = cache_dir.join("desktop").join(format!("{id}.bin"));
        std::fs::write(&web_path, b"web").unwrap();
        std::fs::write(&desktop_path, b"desktop").unwrap();

        let index = CacheFileIndex::build(&cache_dir, "web").unwrap();
        assert_eq!(index.lookup(id).as_deref(), Some(web_path.as_path()));
    }

    #[test]
    fn build_step_generates_project_audio_buses() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("ProjectSettings")).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();
        std::fs::write(
            project_dir.join("ProjectSettings/audio_mixer.toml"),
            r#"
[[buses]]
name = "Master"
id = 0

[[buses]]
name = "Music"
id = 1
parent = "Master"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_generate_project_audio_buses(&ctx).unwrap();

        let generated =
            std::fs::read_to_string(project_dir.join("assets/scripts/ProjectAudioBuses.g.cs"))
                .unwrap();
        assert!(generated.contains("namespace TestGame.Scripts;"));
        assert!(generated.contains("public static AudioBusId Music => new(1u);"));
    }

    #[test]
    fn audio_core_sample_registry_and_scene_refs_are_valid() {
        let repo_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .unwrap();
        let sample_dir = repo_dir.join("samples/audio-core");
        let registry_path = sample_dir.join("assets.registry");
        let registry_source = std::fs::read_to_string(&registry_path).unwrap();
        let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();

        for entry in registry.all_entries() {
            let asset_path = sample_dir.join("assets").join(&entry.path);
            assert!(
                asset_path.exists(),
                "missing sample asset {} for {}",
                asset_path.display(),
                entry.id
            );
        }

        let scenes_dir = sample_dir.join("Scenes");
        for scene_path in walk_files(&scenes_dir).unwrap() {
            if scene_path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
                continue;
            }
            let source = std::fs::read_to_string(&scene_path).unwrap();
            let value = toml::from_str::<toml::Value>(&source).unwrap();
            let mut refs = Vec::new();
            collect_asset_ids_from_toml(&value, &mut refs);
            assert!(
                !refs.is_empty(),
                "sample scene {} should reference registered assets",
                scene_path.display()
            );
            for asset_id in refs {
                assert!(
                    registry.lookup(asset_id).is_some(),
                    "sample scene {} references unregistered asset {}",
                    scene_path.display(),
                    asset_id
                );
            }
        }
    }

    fn collect_asset_ids_from_toml(value: &toml::Value, out: &mut Vec<AssetId>) {
        match value {
            toml::Value::String(value) => {
                if let Ok(id) = AssetId::from_str(value) {
                    out.push(id);
                }
            }
            toml::Value::Array(values) => {
                for value in values {
                    collect_asset_ids_from_toml(value, out);
                }
            }
            toml::Value::Table(values) => {
                for value in values.values() {
                    collect_asset_ids_from_toml(value, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn pack_complex_tree_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets/scenes")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let tree_toml = r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "complex-tree"
format_version = 1

[node_file.settings]
ambient_color = [0.2, 0.2, 0.3]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "environment"
order = 0

[node.transform]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "player"
order = 1
parent = "00000000-0000-0000-0000-000000000010"

[node.transform]
position = [5.0, 0.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.MeshRenderer]
mesh = "assets://meshes/character.glb"
material = "assets://materials/default.material"

[node.components.Rigidbody]
mass = 80.0
use_gravity = true

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "enemy-instance"
order = 2
instance = "assets://scenes/prefabs/enemy_grunt.acacia"

[node.transform]
position = [10.0, 0.0, -5.0]
rotation = [0.0, 0.7071, 0.0, 0.7071]
scale = [1.0, 1.0, 1.0]

[node.overrides.components.Health]
max_hp = 50
"#;
        std::fs::write(project_dir.join("assets/scenes/complex.acacia"), tree_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_nodes(&ctx).unwrap();

        let bin_path = ctx.build_dir.join("data/scenes/complex.bin");
        assert!(bin_path.exists());

        let bin_data = std::fs::read(&bin_path).unwrap();
        let roundtrip = acacia_node::binary::read_binary(&bin_data).unwrap();
        assert_eq!(roundtrip.header.name, "complex-tree");
        assert_eq!(roundtrip.header.settings.ambient_color, [0.2, 0.2, 0.3]);
        assert_eq!(roundtrip.nodes.len(), 3);

        assert_eq!(roundtrip.nodes[0].name, "environment");
        assert!(roundtrip.nodes[0].parent.is_none());

        assert_eq!(roundtrip.nodes[1].name, "player");
        assert!(roundtrip.nodes[1].parent.is_some());
        assert!(roundtrip.nodes[1].components.contains_key("MeshRenderer"));
        assert!(roundtrip.nodes[1].components.contains_key("Rigidbody"));

        assert_eq!(roundtrip.nodes[2].name, "enemy-instance");
        assert_eq!(
            roundtrip.nodes[2].instance.as_deref(),
            Some("assets://scenes/prefabs/enemy_grunt.acacia")
        );
        assert!(roundtrip.nodes[2].overrides.is_some());
    }

    #[test]
    fn runtime_manifest_points_to_packed_startup_node() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets/scenes/levels")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
[build]
startup_scene = "assets/scenes/levels/start.acacia"
"#,
        )
        .unwrap();
        std::fs::write(
            project_dir.join("assets/scenes/levels/start.acacia"),
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "start"
format_version = 1
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::MacOS).unwrap();
        step_pack_nodes(&ctx).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        assert!(ctx.build_dir.join("data/scenes/levels/start.bin").exists());
        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(
            manifest.startup_node_bin.as_deref(),
            Some("scenes/levels/start.bin")
        );
        assert_eq!(manifest.max_save_slots, 10);
        assert_eq!(manifest.persistence_encryption, "none");
        assert_eq!(manifest.persistence_integrity, "none");
        assert_eq!(manifest.persistence_secret_key_env, None);
    }

    #[test]
    fn runtime_manifest_serialises_isometric_angle_when_set() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "iso-game"
[engine]
version = "0.1.0"
[rendering_2d]
isometric_angle = 30.0

[persistence]
max_save_slots = 7
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        assert!(
            manifest_text.contains("isometric_angle"),
            "runtime.toml should contain isometric_angle when set"
        );
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(manifest.isometric_angle, Some(30.0));
        assert_eq!(manifest.max_save_slots, 7);
        assert_eq!(manifest.persistence_encryption, "none");
        assert_eq!(manifest.persistence_integrity, "none");
    }

    #[test]
    fn runtime_manifest_omits_isometric_angle_when_not_set() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "plain-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        assert!(
            !manifest_text.contains("isometric_angle"),
            "runtime.toml should NOT contain isometric_angle when not set"
        );
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(manifest.isometric_angle, None);
    }

    #[test]
    fn runtime_manifest_serialises_persistence_protection() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "protected-game"
[engine]
version = "0.1.0"

[persistence]
max_save_slots = 5
encryption = "aes_256_gcm"
integrity = "hmac_sha256"
secret_key_env = "ACACIA_SAVE_KEY"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(manifest.max_save_slots, 5);
        assert_eq!(manifest.persistence_encryption, "aes-256-gcm");
        assert_eq!(manifest.persistence_integrity, "hmac-sha256");
        assert_eq!(
            manifest.persistence_secret_key_env.as_deref(),
            Some("ACACIA_SAVE_KEY")
        );
    }

    #[test]
    fn runtime_manifest_rejects_unknown_persistence_protection() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "bad-protection-game"
[engine]
version = "0.1.0"

[persistence]
encryption = "rot13"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let err = step_write_runtime_manifest(&ctx).unwrap_err();
        assert!(err.to_string().contains("unknown persistence encryption"));
    }

    #[test]
    fn runtime_manifest_rejects_protection_without_secret_env() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "missing-secret-game"
[engine]
version = "0.1.0"

[persistence]
integrity = "hmac-sha256"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let err = step_write_runtime_manifest(&ctx).unwrap_err();
        assert!(err.to_string().contains("requires secret_key_env"));
    }

    #[test]
    fn missing_csharp_project_still_creates_scripts_dir() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let scripts_dir = step_compile_csharp(&ctx).unwrap();
        assert!(scripts_dir.exists());
    }

    #[test]
    fn missing_manifest_fails() {
        let dir = tempfile::tempdir().unwrap();
        let result = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux);
        assert!(result.is_err());
    }

    #[test]
    fn step4_compile_runtime_uses_expected_cargo_targets() {
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Linux),
            vec!["--bin", "acacia-runtime"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Windows),
            vec!["--bin", "acacia-runtime"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::MacOS),
            vec!["--bin", "acacia-runtime"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Web),
            vec!["--lib"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Android),
            vec!["--lib"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Ios),
            vec!["--lib"]
        );
    }

    #[test]
    fn step4_compile_runtime_artifact_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let runtime_base = ctx.build_dir.join("runtime");
        let expected_artifact = runtime_base.join("x86_64-unknown-linux-gnu").join("debug");
        assert_eq!(
            expected_artifact,
            runtime_base.join(ctx.target.rust_target()).join("debug"),
        );

        let ctx =
            BuildContext::new(dir.path(), BuildProfile::Release, TargetPlatform::MacOS).unwrap();
        let runtime_base = ctx.build_dir.join("runtime");
        let expected_artifact = runtime_base.join("aarch64-apple-darwin").join("release");
        assert_eq!(
            expected_artifact,
            runtime_base.join(ctx.target.rust_target()).join("release"),
        );
    }

    #[test]
    fn step5_link_web_copies_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Web).unwrap();
        let runtime_dir = ctx.build_dir.join("runtime");
        let scripts_dir = ctx.build_dir.join("scripts-wasm");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::create_dir_all(&scripts_dir).unwrap();

        // Mirror the cdylib output name that `cargo build --lib` produces for
        // wasm32-unknown-unknown; the bin/dashed artifact is intentionally
        // ignored by `find_runtime_artifact` for the Web target.
        std::fs::write(runtime_dir.join("acacia_runtime.wasm"), "fake-wasm").unwrap();
        std::fs::write(scripts_dir.join("scripts.wasm"), "fake-scripts").unwrap();

        let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
        assert!(linked_dir.exists());
        assert!(linked_dir.join("acacia_runtime.wasm").exists());
        assert!(linked_dir.join("scripts.wasm").exists());
    }

    #[test]
    fn step5_link_android_stages_native_library() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Android).unwrap();
        let runtime_dir = ctx.build_dir.join("runtime");
        let scripts_dir = ctx.build_dir.join("scripts-native");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::create_dir_all(ctx.build_dir.join("data")).unwrap();
        std::fs::write(runtime_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();
        std::fs::write(ctx.build_dir.join("data/catalog.bin"), "fake-catalog").unwrap();

        let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
        assert!(linked_dir.join("libacacia_runtime.so").exists());
        assert!(linked_dir.join("data/catalog.bin").exists());
    }

    #[test]
    fn step5_link_ios_stages_static_library() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Ios).unwrap();
        let runtime_dir = ctx.build_dir.join("runtime");
        let scripts_dir = ctx.build_dir.join("scripts-native");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::write(runtime_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

        let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
        assert!(linked_dir.join("libacacia_runtime.a").exists());
    }

    #[test]
    fn prune_drops_source_generator_artifacts_and_keeps_entry_assembly() {
        let dir = tempfile::tempdir().unwrap();
        let scripts_dir = dir.path();

        // Files the source generator emits as part of its netstandard2.0
        // build (analyzer payload + a stray runtimeconfig from its
        // host project) — these must all be pruned.
        std::fs::write(scripts_dir.join("Acacia.SourceGenerator.dll"), "fake").unwrap();
        std::fs::write(scripts_dir.join("Acacia.SourceGenerator.pdb"), "fake").unwrap();
        std::fs::write(scripts_dir.join("Acacia.SourceGenerator.deps.json"), "fake").unwrap();
        std::fs::write(
            scripts_dir.join("Acacia.SourceGenerator.runtimeconfig.json"),
            "fake",
        )
        .unwrap();
        std::fs::write(
            scripts_dir.join("Acacia.SourceGenerator.runtimeconfig.dev.json"),
            "fake",
        )
        .unwrap();

        // Engine + game-assembly payload — kept.
        std::fs::write(scripts_dir.join("Acacia.Engine.dll"), "fake").unwrap();
        std::fs::write(scripts_dir.join("GameAssembly.dll"), "fake").unwrap();
        std::fs::write(scripts_dir.join("GameAssembly.runtimeconfig.json"), "fake").unwrap();
        // Unrelated assembly that happens to share the SourceGenerator
        // prefix without a trailing dot — must NOT be pruned.
        std::fs::write(
            scripts_dir.join("Acacia.SourceGeneratorRuntime.dll"),
            "fake",
        )
        .unwrap();

        prune_non_runtime_script_artifacts(scripts_dir).unwrap();

        assert!(!scripts_dir.join("Acacia.SourceGenerator.dll").exists());
        assert!(!scripts_dir.join("Acacia.SourceGenerator.pdb").exists());
        assert!(!scripts_dir
            .join("Acacia.SourceGenerator.deps.json")
            .exists());
        assert!(!scripts_dir
            .join("Acacia.SourceGenerator.runtimeconfig.json")
            .exists());
        assert!(!scripts_dir
            .join("Acacia.SourceGenerator.runtimeconfig.dev.json")
            .exists());

        assert!(scripts_dir.join("Acacia.Engine.dll").exists());
        assert!(scripts_dir.join("GameAssembly.dll").exists());
        assert!(scripts_dir.join("GameAssembly.runtimeconfig.json").exists());
        assert!(scripts_dir
            .join("Acacia.SourceGeneratorRuntime.dll")
            .exists());
    }

    #[test]
    fn step6_bundle_macos_creates_app_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::MacOS).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir.exists());
        assert!(bundle_dir
            .join("my-game.app/Contents/MacOS/my-game")
            .exists());
        assert!(bundle_dir.join("my-game.app/Contents/Info.plist").exists());
    }

    #[test]
    fn step6_bundle_linux_creates_launch_script() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir.join("my-game/my-game").exists());
        assert!(bundle_dir.join("my-game/launch.sh").exists());
    }

    #[test]
    fn step6_bundle_web_copies_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Web).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        // Non-WASM-magic bytes so bundle_webgpu falls through its test-friendly
        // copy path instead of invoking the wasm-bindgen CLI.
        std::fs::write(linked_dir.join("app.wasm"), "fake").unwrap();
        std::fs::write(linked_dir.join("loader.js"), "fake").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir.join("app.wasm").exists());
        assert!(bundle_dir.join("loader.js").exists());
        assert!(bundle_dir.join("index.html").exists());
    }

    #[test]
    fn step6_bundle_web_applies_project_overlay() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();
        std::fs::create_dir_all(project_dir.join("web/assets")).unwrap();
        std::fs::write(project_dir.join("web/index.html"), "custom index").unwrap();
        std::fs::write(project_dir.join("web/assets/shell.css"), "body{}").unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Web).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("app.wasm"), "fake").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(bundle_dir.join("index.html")).unwrap(),
            "custom index"
        );
        assert_eq!(
            std::fs::read_to_string(bundle_dir.join("assets/shell.css")).unwrap(),
            "body{}"
        );
        assert!(bundle_dir.join("loader.js").exists());
    }

    #[test]
    fn step6_bundle_android_creates_gradle_project() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Android).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir.join("my-game-android/settings.gradle").exists());
        assert!(bundle_dir
            .join("my-game-android/app/src/main/AndroidManifest.xml")
            .exists());
        assert!(bundle_dir
            .join("my-game-android/app/src/main/jniLibs/arm64-v8a/libacacia_runtime.so")
            .exists());
    }

    #[test]
    fn step6_bundle_ios_creates_xcode_ready_project() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Ios).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir
            .join("my-game-ios/Libraries/libacacia_runtime.a")
            .exists());
        assert!(bundle_dir.join("my-game-ios/Sources/main.m").exists());
        assert!(bundle_dir.join("my-game-ios/App/Info.plist").exists());
        assert!(bundle_dir
            .join("my-game-ios/my-game.xcodeproj/project.pbxproj")
            .exists());
    }

    fn write_registry_toml(entries: &[(AssetId, &str)]) -> String {
        let mut s = String::new();
        for (id, path) in entries {
            s.push_str(&format!("[[assets]]\nid = \"{id}\"\npath = \"{path}\"\n\n",));
        }
        s
    }

    #[test]
    fn pack_content_groups_writes_group_files() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id_a = AssetId::new();
        let id_b = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
ui = ["{id_a}"]
common = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui", "common"]
always_loaded = true
compression = "lz4"
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"asset-a-data").unwrap();
        std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"asset-b-data").unwrap();

        let registry_toml =
            write_registry_toml(&[(id_a, "textures/ui_button.png"), (id_b, "audio/click.wav")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();

        let group_file = ctx.build_dir.join("data/groups/core.group");
        assert!(group_file.exists(), "group file should exist");

        let group_data = std::fs::read(&group_file).unwrap();
        assert_eq!(&group_data[..4], b"AGRP", "magic bytes should be AGRP");

        let version = u32::from_le_bytes(group_data[4..8].try_into().unwrap());
        assert_eq!(version, 1, "version should be 1");

        let asset_count = u32::from_le_bytes(group_data[8..12].try_into().unwrap());
        assert_eq!(asset_count, 2, "should contain 2 assets");

        let compression_byte = group_data[12];
        assert_eq!(compression_byte, 1, "compression byte 1 = lz4");
    }

    #[test]
    fn pack_content_groups_default_group_for_unassigned() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id_assigned = AssetId::new();
        let id_unassigned = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
core_label = ["{id_assigned}"]

[assets.content_groups.core]
labels = ["core_label"]
always_loaded = true
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id_assigned}.bin")), b"assigned").unwrap();
        std::fs::write(
            cache_dir.join(format!("{id_unassigned}.bin")),
            b"unassigned",
        )
        .unwrap();

        let registry_toml = write_registry_toml(&[
            (id_assigned, "meshes/hero.glb"),
            (id_unassigned, "textures/grass.png"),
        ]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();

        assert!(
            ctx.build_dir.join("data/groups/core.group").exists(),
            "core group should exist"
        );
        assert!(
            ctx.build_dir.join("data/groups/default.group").exists(),
            "default group should exist for unassigned assets"
        );
    }

    #[test]
    fn generate_catalog_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id_a = AssetId::new();
        let id_b = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
ui = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui"]
always_loaded = true
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"data-a-contents").unwrap();
        std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"data-b-contents").unwrap();

        let registry_toml =
            write_registry_toml(&[(id_a, "textures/button.png"), (id_b, "audio/click.wav")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        let catalog_path = ctx.build_dir.join("data/catalog.bin");
        assert!(catalog_path.exists(), "catalog.bin should exist");

        let catalog_bytes = std::fs::read(&catalog_path).unwrap();
        let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("should parse catalog");

        let entry_a = catalog.resolve_id(id_a).expect("should find asset A");
        assert_eq!(entry_a.type_name, "Texture");
        assert_eq!(entry_a.keys, vec!["textures/button.png"]);
        assert!(entry_a.labels.contains(&"ui".to_string()));

        let entry_b = catalog.resolve_id(id_b).expect("should find asset B");
        assert_eq!(entry_b.type_name, "AudioClip");
        assert_eq!(entry_b.keys, vec!["audio/click.wav"]);

        let toml_path = ctx.build_dir.join("data/catalog.toml");
        assert!(
            toml_path.exists(),
            "catalog.toml should exist for Dev builds"
        );
    }

    #[test]
    fn generate_catalog_no_toml_in_release() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

        let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        assert!(ctx.build_dir.join("data/catalog.bin").exists());
        assert!(
            !ctx.build_dir.join("data/catalog.toml").exists(),
            "catalog.toml should NOT exist for Release builds"
        );
    }

    /// Release builds must emit a `catalog.bin` whose group descriptors list
    /// the on-disk `.group` files, because the web loader fetches the group
    /// blobs by reading those filenames out of `catalog.bin`. If this
    /// regresses (e.g. groups disappear from `catalog.bin` in release, or the
    /// release catalog stops being emitted at all), the browser loader boots
    /// with no playable content.
    #[test]
    fn generate_catalog_release_bin_lists_group_files() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

        let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        let catalog_path = ctx.build_dir.join("data/catalog.bin");
        let catalog_bytes = std::fs::read(&catalog_path).expect("catalog.bin should exist");
        let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("catalog.bin should decode");

        let entry = catalog.resolve_id(id).expect("asset should be cataloged");
        let group = catalog
            .group_descriptor(entry.content_group)
            .expect("group descriptor should be present");
        assert!(
            group.file.ends_with(".group"),
            "group file should be a .group blob, got {:?}",
            group.file
        );
        assert!(
            ctx.build_dir.join("data").join(&group.file).exists(),
            "group blob {} should exist on disk for the loader to fetch",
            group.file
        );
    }

    #[test]
    fn pack_content_groups_empty_project() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        let staging_path = ctx.build_dir.join("data/.catalog_staging/staging.toml");
        assert!(
            !staging_path.exists(),
            "staging should be cleaned up after catalog generation"
        );
    }

    #[test]
    fn type_name_from_path_covers_extensions() {
        assert_eq!(type_name_from_path("hero.png"), "Texture");
        assert_eq!(type_name_from_path("hero.jpg"), "Texture");
        assert_eq!(type_name_from_path("hero.webp"), "Texture");
        assert_eq!(type_name_from_path("hero.tiff"), "Texture");
        assert_eq!(type_name_from_path("hero.glb"), "Mesh");
        assert_eq!(type_name_from_path("hero.fbx"), "Mesh");
        assert_eq!(type_name_from_path("click.wav"), "AudioClip");
        assert_eq!(type_name_from_path("click.ogg"), "AudioClip");
        assert_eq!(type_name_from_path("face.acmorph"), "MorphTargetData");
        assert_eq!(type_name_from_path("main.acacia"), "Node");
        assert_eq!(type_name_from_path("data.json"), "TextAsset");
        // `.acaciadata` is the unified envelope; the actual type comes
        // from the file's `type = "..."` header, which is read by
        // copy_importer.rs. This path fallback returns TextAsset.
        assert_eq!(type_name_from_path("project.acaciadata"), "TextAsset");
        assert_eq!(type_name_from_path("unknown.xyz"), "BinaryAsset");
    }

    #[test]
    fn parse_compression_variants() {
        assert_eq!(parse_compression("lz4"), Compression::Lz4);
        assert_eq!(parse_compression("LZ4"), Compression::Lz4);
        assert_eq!(parse_compression("zstd"), Compression::Zstd);
        assert_eq!(parse_compression("Zstd"), Compression::Zstd);
        assert_eq!(parse_compression("none"), Compression::None);
        assert_eq!(parse_compression(""), Compression::Lz4);
        assert_eq!(parse_compression("invalid"), Compression::Lz4);
    }
}
