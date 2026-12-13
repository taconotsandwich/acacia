use std::collections::{HashMap, HashSet};

use acacia_core::{AssetId, PackCompression};
use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use acacia_loader::{BinaryCatalog, Catalog};
use acacia_project::manifest::BuildReleaseSection;

use super::authoring_registry::{AuthoringComponents, authoring_components};
use super::content_group_assets::{ImportOutputIndex, editor_only_asset_ids, validate_ui_payload};
use super::content_group_format::{GroupAsset, STORED_GROUP_SUFFIX, StagedGroup, write_staged_group};
use super::shader_validation::ProjectShaders;
use super::zone_validation::{
    PackedZoneProfile, build_zone_registry, validate_zone_profile_dependencies, validate_zone_profile_payload,
};
use crate::build::BuildContext;
use crate::error::BuildError as CliError;
use crate::platform::BuildProfile;

#[cfg(feature = "acacia-input")]
#[path = "content_groups/input_validation.rs"]
mod input_validation;

const CATALOG_STAGING_SCHEMA: u32 = 0;

/// Catalog type name the node importer stamps on imported `.acacia` outputs.
/// Their staged bytes are canonicalized before grouping; every other type
/// passes through untouched (mirrors `shader_validation::SHADER_TYPE_NAME`).
const NODE_TYPE_NAME: &str = "acacia.node.nodeasset";

pub(super) fn parse_compression(
    group_name: &str,
    s: &str,
    default: PackCompression,
) -> Result<PackCompression, CliError> {
    // An empty/unset setting takes the profile-derived `default`; any explicit
    // value is always honored exactly as written.
    match s.trim().to_lowercase().as_str() {
        "" => Ok(default),
        "lz4" => Ok(PackCompression::Lz4),
        "none" => Ok(PackCompression::None),
        "zstd" => Ok(PackCompression::Zstd),
        other => Err(CliError::Other(format!(
            "content group '{group_name}' has invalid compression '{other}'; expected 'lz4', 'zstd', 'none', or empty for the default"
        ))),
    }
}

/// Compression applied to a content group whose setting is empty/unset. Dev
/// keeps Lz4 for fastest load; release takes the project's
/// `[build.release].pack_compression` knob, whose default (zstd) is the
/// smaller shipping pack.
fn default_compression_for(profile: BuildProfile, release: &BuildReleaseSection) -> PackCompression {
    match profile {
        BuildProfile::Dev => PackCompression::Lz4,
        BuildProfile::Release => release.pack_compression,
    }
}

/// Zstd encode level applied when packing under `profile`. Release spends
/// more encode time for the smallest packs; decode is level-agnostic either
/// way.
fn zstd_level_for(profile: BuildProfile) -> i32 {
    match profile {
        BuildProfile::Dev => acacia_loader::DEFAULT_ZSTD_LEVEL,
        BuildProfile::Release => acacia_loader::MAX_ZSTD_LEVEL,
    }
}

pub(super) fn step_pack_content_groups(ctx: &BuildContext, project_shaders: &ProjectShaders) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::build", "step_pack_content_groups").entered();
    let groups_dir = ctx.build_dir.join("data/groups");
    std::fs::create_dir_all(&groups_dir)?;

    let content_groups = &ctx.manifest.assets.content_groups;
    let label_map = &ctx.manifest.assets.labels;

    let import_target = ctx.import_target()?;
    let output_index = ImportOutputIndex::load(&ctx.project_dir, &import_target)?;
    let registry = output_index.registry().clone();

    // Editor-folder assets and Graph authoring node-views (with the
    // stylesheets they link) are editor-only source presentation, never
    // runtime content. Exclude them from every group, including any project
    // label that explicitly names them.
    let editor_only = editor_only_asset_ids(&registry, &output_index)?;
    #[cfg(feature = "acacia-input")]
    input_validation::validate_input_assets(ctx, &output_index, &editor_only)?;

    let default_compression = default_compression_for(ctx.profile, &ctx.manifest.build.release);
    let zstd_level = zstd_level_for(ctx.profile);

    // Assembled once: imported node bytes are rewritten from name-form to
    // descriptor-id component keys as they stage into a group.
    let components = authoring_components();
    let zone_registry = build_zone_registry(ctx)?;

    let mut assigned: HashSet<AssetId> = HashSet::new();
    let mut all_entries: Vec<CatalogEntry> = Vec::new();
    let mut all_groups: Vec<GroupDescriptor> = Vec::new();
    let mut packed_asset_types: HashMap<AssetId, String> = HashMap::new();
    let mut packed_zone_profiles: Vec<PackedZoneProfile> = Vec::new();
    let mut next_group_id: u32 = 1;

    let mut sorted_group_names: Vec<&String> = content_groups.keys().collect();
    sorted_group_names.sort();

    // A group that compresses writes its stored assets to a sibling named for
    // it, so the suffix is reserved. Refused by name here rather than caught as
    // a file collision at write time, because the name is the only thing the
    // author can act on.
    for group_name in &sorted_group_names {
        if group_name.ends_with(STORED_GROUP_SUFFIX) {
            return Err(CliError::Other(format!(
                "content group '{group_name}' ends with '{STORED_GROUP_SUFFIX}', which is reserved: \
a group that compresses writes the assets it cannot shrink -- video containers -- to a sibling of \
that name. Rename the group"
            )));
        }
    }

    for group_name in &sorted_group_names {
        let config = &content_groups[*group_name];
        let compression = parse_compression(group_name.as_str(), &config.compression, default_compression)?;
        // Two ids, because a group that compresses gets a sibling that stores
        // the assets a compression pass would not shrink. Taken as a pair
        // whether or not the sibling turns out to hold anything: ids are
        // opaque and need not be contiguous, and an id reserved for a group
        // that stays empty costs nothing, where one handed out later would
        // have to be threaded back out of the writer.
        let group_id = GroupId(next_group_id);
        let stored_group_id = GroupId(next_group_id + 1);
        next_group_id += 2;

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

        let mut assets: Vec<GroupAsset> = Vec::new();
        for asset_id in &group_asset_ids {
            if editor_only.contains(asset_id) {
                // Consume the label reference without packing: mark assigned so
                // the default group also skips it.
                assigned.insert(*asset_id);
                continue;
            }
            let Some(imported) = output_index.read(*asset_id)? else {
                return Err(CliError::Other(format!(
                    "content group '{group_name}' references asset {asset_id} but the import manifest has no output for target '{}'",
                    import_target.cache_key()
                )));
            };
            let entry = registry.lookup(*asset_id).ok_or_else(|| {
                CliError::Other(format!(
                    "content group '{group_name}' references asset {asset_id} but the project import store registry has no matching entry"
                ))
            })?;
            let type_name = entry.type_name().to_owned();
            validate_ui_payload(entry.path(), &type_name, &imported)?;
            let key = entry.key();
            let Some(data) = project_shaders.packed_data(*asset_id, &type_name, imported)? else {
                assigned.insert(*asset_id);
                continue;
            };
            let data = staged_node_data(&components, ctx, entry.path(), &type_name, data)?;
            if let Some(profile) = validate_zone_profile_payload(&zone_registry, entry.path(), &type_name, &data)? {
                packed_zone_profiles.push(profile);
            }
            packed_asset_types.insert(*asset_id, type_name.clone());
            assets.push(GroupAsset {
                asset_id: *asset_id,
                source_path: key.to_string(),
                type_name,
                dependencies: output_index.dependencies(*asset_id),
                data,
            });
            assigned.insert(*asset_id);
        }

        if assets.is_empty() {
            continue;
        }

        let (groups, entries) = write_staged_group(
            StagedGroup {
                id: group_id,
                name: group_name,
                compression,
                always_loaded: config.always_loaded,
                assets,
            },
            stored_group_id,
            zstd_level,
            &groups_dir,
            label_map,
        )?;
        all_groups.extend(groups);
        all_entries.extend(entries);
    }

    let mut default_assets: Vec<GroupAsset> = Vec::new();
    for entry in registry.all_entries() {
        if assigned.contains(&entry.id()) || editor_only.contains(&entry.id()) {
            continue;
        }
        if let Some(imported) = output_index.read(entry.id())? {
            let type_name = entry.type_name().to_owned();
            validate_ui_payload(entry.path(), &type_name, &imported)?;
            let key = entry.key();
            let Some(data) = project_shaders.packed_data(entry.id(), &type_name, imported)? else {
                continue;
            };
            let data = staged_node_data(&components, ctx, entry.path(), &type_name, data)?;
            if let Some(profile) = validate_zone_profile_payload(&zone_registry, entry.path(), &type_name, &data)? {
                packed_zone_profiles.push(profile);
            }
            packed_asset_types.insert(entry.id(), type_name.clone());
            default_assets.push(GroupAsset {
                asset_id: entry.id(),
                source_path: key.to_string(),
                type_name,
                dependencies: output_index.dependencies(entry.id()),
                data,
            });
        }
    }

    if !default_assets.is_empty() {
        let (groups, entries) = write_staged_group(
            StagedGroup {
                id: GroupId(next_group_id),
                name: "default",
                compression: default_compression,
                always_loaded: false,
                assets: default_assets,
            },
            GroupId(next_group_id + 1),
            zstd_level,
            &groups_dir,
            label_map,
        )?;
        all_groups.extend(groups);
        all_entries.extend(entries);
    }

    ensure_dependencies_are_packed(&all_entries, &import_target.cache_key())?;
    validate_zone_profile_dependencies(ctx, &zone_registry, &packed_zone_profiles, &packed_asset_types)?;

    let catalog_staging = ctx.build_dir.join("data/.catalog_staging");
    std::fs::create_dir_all(&catalog_staging)?;

    let entries_toml = toml::to_string(&CatalogStaging {
        schema: CATALOG_STAGING_SCHEMA,
        entries: all_entries,
        groups: all_groups,
    })
    .map_err(|e| CliError::Other(format!("failed to serialize catalog staging: {e}")))?;
    std::fs::write(catalog_staging.join("staging.toml"), entries_toml)?;

    eprintln!("  content group packing complete");
    Ok(())
}

/// Every dependency a catalog entry declares must itself be an entry in the
/// same catalog. Naming a dependency that lives in another content group is
/// fine — the player resolves it through the catalog, not through the group
/// file — so only an id that is in no group at all fails here. Shipping such
/// an entry would hand the player a graph edge it can never follow, and the
/// asset that depends on it would fail to load at runtime instead of at build
/// time.
fn ensure_dependencies_are_packed(entries: &[CatalogEntry], target_cache_key: &str) -> Result<(), CliError> {
    let packed: HashSet<AssetId> = entries.iter().map(|entry| entry.asset_id).collect();
    for entry in entries {
        for dependency in &entry.dependencies {
            if packed.contains(dependency) {
                continue;
            }
            let key = entry.keys.first().map(String::as_str).unwrap_or("<no catalog key>");
            return Err(CliError::Other(format!(
                "asset {} ('{key}') depends on asset {dependency}, but {dependency} was not packed into any content group. \
A dependency may live in a different group, but it must be in the catalog: check that {dependency} is still listed in the project asset registry, \
that it imported successfully for target '{target_cache_key}', and that it is not a build-only asset excluded from packing",
                entry.asset_id
            )));
        }
    }
    Ok(())
}

/// Canonicalize an imported node's staged bytes before it enters a content
/// group. Imported `.acacia` outputs ship verbatim, preserving the name-form
/// component keys the node importer writes, but players decode ids only. The
/// bytes are rewritten to the stable descriptor-id form here — failing the
/// build with the asset path on an unknown component or one whose owning
/// engine package the project disabled — while the import cache is untouched.
/// Every non-node type, and an already-canonical node, passes through
/// unchanged. Mirrors `pack_node_file`'s canonicalize-then-validate order.
fn staged_node_data(
    components: &AuthoringComponents,
    ctx: &BuildContext,
    asset_path: &str,
    type_name: &str,
    data: Vec<u8>,
) -> Result<Vec<u8>, CliError> {
    if type_name != NODE_TYPE_NAME {
        return Ok(data);
    }
    let node_file = acacia_node::binary::read_binary(&data)
        .map_err(|e| CliError::Other(format!("failed to read imported node {asset_path}: {e}")))?;
    let (canonical, issues) = acacia_node::canonicalize_node_components(&node_file, &components.registry);
    if !issues.is_empty() {
        return Err(CliError::Other(format!(
            "failed to canonicalize components in {asset_path}: {}",
            issues.join("; ")
        )));
    }
    let package_issues =
        components.validate_enabled_packages(&canonical, |package| ctx.engine_packages.contains(package));
    if !package_issues.is_empty() {
        return Err(CliError::Other(format!(
            "unpackable components in {asset_path}: {}",
            package_issues.join("; ")
        )));
    }
    let decode_issues =
        super::node_validation::validate_canonical_components(components, &canonical, Some(&ctx.project_dir));
    if !decode_issues.is_empty() {
        return Err(CliError::Other(format!(
            "invalid component data in {asset_path}: {}",
            decode_issues.join("; ")
        )));
    }
    acacia_node::binary::write_binary(&canonical)
        .map_err(|e| CliError::Other(format!("failed to pack imported node {asset_path}: {e}")))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CatalogStaging {
    schema: u32,
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
}

pub(super) fn step_generate_catalog(ctx: &BuildContext) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::build", "step_generate_catalog").entered();
    let data_dir = ctx.build_dir.join("data");
    let staging_path = data_dir.join(".catalog_staging/staging.toml");

    if !staging_path.exists() {
        eprintln!("  no catalog staging data, skipping");
        return Ok(());
    }

    let staging_content = std::fs::read_to_string(&staging_path)?;
    let staging: CatalogStaging = toml::from_str(&staging_content)
        .map_err(|e| CliError::Other(format!("failed to parse catalog staging: {e}")))?;
    if staging.schema != CATALOG_STAGING_SCHEMA {
        return Err(CliError::Other(format!(
            "catalog staging: unsupported version {}; expected {CATALOG_STAGING_SCHEMA}",
            staging.schema
        )));
    }

    let catalog_bytes = BinaryCatalog::encode(&staging.entries, &staging.groups)?;
    std::fs::write(data_dir.join("catalog.bin"), &catalog_bytes)?;

    let _ = std::fs::remove_dir_all(data_dir.join(".catalog_staging"));

    eprintln!(
        "  catalog generated: {} entries, {} groups",
        staging.entries.len(),
        staging.groups.len(),
    );
    Ok(())
}

pub(super) fn content_compression_cargo_features(ctx: &BuildContext) -> Result<Vec<String>, CliError> {
    let path = ctx.build_dir.join("data/catalog.bin");
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::Other(format!("read packed content catalog {}: {error}", path.display())))?;
    let catalog = BinaryCatalog::from_bytes(&bytes)
        .map_err(|error| CliError::Other(format!("decode packed content catalog {}: {error}", path.display())))?;
    let mut lz4 = false;
    let mut zstd = false;
    for entry in catalog.all_entries() {
        let group = catalog.group_descriptor(entry.content_group).ok_or_else(|| {
            CliError::Other(format!(
                "packed asset {} references missing content group {}",
                entry.asset_id, entry.content_group.0,
            ))
        })?;
        match group.compression {
            PackCompression::None => {}
            PackCompression::Lz4 => lz4 = true,
            PackCompression::Zstd => zstd = true,
        }
    }
    Ok([("content-lz4", lz4), ("content-zstd", zstd)]
        .into_iter()
        .filter(|(_, required)| *required)
        .map(|(feature, _)| feature.to_owned())
        .collect())
}

#[cfg(test)]
#[path = "../tests/build/content_groups/mod.rs"]
mod tests;
