use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
use acacia_loader::BinaryCatalog;

use crate::build::BuildContext;
use crate::error::BuildError as CliError;
use crate::platform::BuildProfile;

const GROUP_MAGIC: [u8; 4] = *b"AGRP";
const GROUP_VERSION: u32 = 1;

pub(super) fn parse_compression(group_name: &str, s: &str) -> Result<Compression, CliError> {
    match s.trim().to_lowercase().as_str() {
        "" | "lz4" => Ok(Compression::Lz4),
        "none" => Ok(Compression::None),
        "zstd" => Ok(Compression::Zstd),
        other => Err(CliError::Other(format!(
            "content group '{group_name}' has invalid compression '{other}'; expected 'lz4', 'zstd', 'none', or empty for the default"
        ))),
    }
}

/// Derive a simple type name from the file extension of the asset's source path.
pub(super) fn type_name_from_path(path: &str) -> &str {
    let path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    match path.rsplit('.').next().unwrap_or("") {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" => "Texture",
        "glb" | "gltf" | "obj" | "fbx" => "Mesh",
        "wav" | "ogg" | "mp3" | "flac" => "AudioClip",
        "acmorph" | "morph" => "MorphTargetData",
        "acacia" => "Node",
        "txt" | "json" | "toml" | "yaml" => "TextAsset",
        _ => "BinaryAsset",
    }
}

pub(super) fn type_name_for_registry_entry(
    path: &str,
    explicit: Option<&str>,
    cache_file: &Path,
) -> Result<String, CliError> {
    if let Some(type_name) = explicit {
        if type_name.trim().is_empty() {
            return Err(CliError::Other(format!(
                "asset '{path}' has an empty registry type_name"
            )));
        }
        return Ok(type_name.to_string());
    }
    if path
        .split_once('#')
        .map(|(path, _)| path)
        .unwrap_or(path)
        .ends_with(".acaciadata")
    {
        // A registry entry may predate type_name capture (e.g. scaffold-written
        // path-only entries). The authoritative type is the `.acaciadata`
        // `type = "..."` header, which the copy importer also reads; the cache
        // file is a verbatim copy, so derive the type from it rather than failing.
        if let Some(type_name) = acacia_asset::read_acaciadata_type_header(cache_file) {
            if !type_name.trim().is_empty() {
                return Ok(type_name);
            }
        }
        return Err(CliError::Other(format!(
            "asset '{path}' is .acaciadata but has no registry type_name and no `type` header"
        )));
    }
    Ok(type_name_from_path(path).to_string())
}

/// Index of cache files by [`AssetId`]. Built with one `read_dir` per
/// profile root so content-group packing does `O(1)` per-asset lookup
/// instead of repeatedly scanning large cache directories.
pub(super) struct CacheFileIndex {
    by_id: std::collections::HashMap<AssetId, PathBuf>,
}

impl CacheFileIndex {
    pub(super) fn build(cache_dir: &Path, primary_profile: &str) -> Result<Self, CliError> {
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
                // Filenames are `<asset_id>.<ext>` - the asset id is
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

    pub(super) fn lookup(&self, asset_id: AssetId) -> Option<PathBuf> {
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

pub(super) fn step_pack_content_groups(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 5/14: packing content groups...");

    let groups_dir = ctx.build_dir.join("data/groups");
    std::fs::create_dir_all(&groups_dir)?;

    let content_groups = &ctx.manifest.assets.content_groups;
    let label_map = &ctx.manifest.assets.labels;

    let registry_path = ctx.project_dir.join("assets.registry");
    let registry = if registry_path.exists() {
        let contents = std::fs::read_to_string(&registry_path)?;
        acacia_asset::AssetRegistry::from_toml(&contents)
            .map_err(|e| CliError::Other(format!("failed to load asset registry: {e}")))?
    } else {
        acacia_asset::AssetRegistry::new()
    };

    let platform_profile = ctx.target.platform_profile();
    let cache_index = CacheFileIndex::build(&ctx.cache_dir, &platform_profile.name)?;

    let mut assigned: HashSet<AssetId> = HashSet::new();
    let mut all_entries: Vec<CatalogEntry> = Vec::new();
    let mut all_groups: Vec<GroupDescriptor> = Vec::new();
    let mut next_group_id: u32 = 1;

    let mut sorted_group_names: Vec<&String> = content_groups.keys().collect();
    sorted_group_names.sort();

    for group_name in &sorted_group_names {
        let config = &content_groups[*group_name];
        let compression = parse_compression(group_name.as_str(), &config.compression)?;
        let group_id = GroupId(next_group_id);
        next_group_id += 1;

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

        let mut assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
        for asset_id in &group_asset_ids {
            let Some(cache_file) = cache_index.lookup(*asset_id) else {
                return Err(CliError::Other(format!(
                    "content group '{group_name}' references asset {asset_id} but no imported cache file exists"
                )));
            };
            let entry = registry.lookup(*asset_id).ok_or_else(|| {
                CliError::Other(format!(
                    "content group '{group_name}' references asset {asset_id} but assets.registry has no matching entry"
                ))
            })?;
            let data = std::fs::read(&cache_file)?;
            let type_name =
                type_name_for_registry_entry(&entry.path, entry.type_name.as_deref(), &cache_file)?;
            assets.push((*asset_id, entry.path.clone(), type_name, data));
            assigned.insert(*asset_id);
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

    let mut default_assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
    for entry in registry.all_entries() {
        if assigned.contains(&entry.id) {
            continue;
        }
        if let Some(cache_file) = cache_index.lookup(entry.id) {
            let data = std::fs::read(&cache_file)?;
            let type_name =
                type_name_for_registry_entry(&entry.path, entry.type_name.as_deref(), &cache_file)?;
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

pub(super) fn step_generate_catalog(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 6/14: generating catalog...");

    let data_dir = ctx.build_dir.join("data");
    let staging_path = data_dir.join(".catalog_staging/staging.toml");

    if !staging_path.exists() {
        eprintln!("  no catalog staging data, skipping");
        return Ok(());
    }

    let staging_content = std::fs::read_to_string(&staging_path)?;
    let staging: CatalogStaging = toml::from_str(&staging_content)
        .map_err(|e| CliError::Other(format!("failed to parse catalog staging: {e}")))?;

    let catalog_bytes = BinaryCatalog::encode(&staging.entries, &staging.groups);
    std::fs::write(data_dir.join("catalog.bin"), &catalog_bytes)?;

    if ctx.profile == BuildProfile::Dev {
        let toml_content = toml::to_string_pretty(&staging)
            .map_err(|e| CliError::Other(format!("failed to serialize catalog TOML: {e}")))?;
        std::fs::write(data_dir.join("catalog.toml"), toml_content)?;
        eprintln!("  wrote catalog.toml (debug)");
    }

    let _ = std::fs::remove_dir_all(data_dir.join(".catalog_staging"));

    eprintln!(
        "  catalog generated: {} entries, {} groups",
        staging.entries.len(),
        staging.groups.len(),
    );
    Ok(())
}
