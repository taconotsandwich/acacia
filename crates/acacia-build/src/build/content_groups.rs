use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_asset::AssetRegistry;
use acacia_core::{AssetId, PackCompression};
use acacia_engine_packages::{NODE_ASSET_TYPE, RoleAssetType, RoleAssetTypes};
use acacia_import::{AuthoringComponents, authoring_components};
use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use acacia_loader::{BinaryCatalog, Catalog};
use acacia_project::manifest::BuildReleaseSection;

use super::content_group_assets::{ImportOutputIndex, editor_only_asset_ids, validate_ui_payload};
use super::content_group_format::{GroupAsset, STORED_GROUP_SUFFIX, StagedGroup, write_staged_group};
use super::role_nodes::filter_nodes_for_role;
use super::terrain_validation::{PackedTerrainData, collect_packed_terrain_data, validate_packed_terrain_tiles};
use super::zone_validation::{
    PackedZoneProfile, build_zone_registry, validate_zone_profile_dependencies, validate_zone_profile_payload,
};
use crate::build::BuildContext;
use crate::error::{AssetBuildError, BuildError, ContentGroupBuildError};
use crate::platform::BuildProfile;

#[cfg(feature = "acacia-input")]
#[path = "content_groups/input_validation.rs"]
mod input_validation;

const CATALOG_STAGING_SCHEMA: u32 = 0;

pub(super) fn parse_compression(
    group_name: &str,
    s: &str,
    default: PackCompression,
) -> Result<PackCompression, BuildError> {
    // An empty/unset setting takes the profile-derived `default`; any explicit
    // value is always honored exactly as written.
    match s.trim().to_lowercase().as_str() {
        "" => Ok(default),
        "lz4" => Ok(PackCompression::Lz4),
        "none" => Ok(PackCompression::None),
        "zstd" => Ok(PackCompression::Zstd),
        other => Err(ContentGroupBuildError::InvalidCompression {
            group: group_name.to_owned(),
            compression: other.to_owned(),
        }
        .into()),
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

/// Fails the build on a bad input scheme or input action map asset. Runs with
/// the project-data checks, before scripts compile, on the assets a group
/// would pack for this role.
#[cfg(feature = "acacia-input")]
pub(super) fn step_validate_input_maps(ctx: &BuildContext) -> Result<(), BuildError> {
    let import_target = ctx.import_target()?;
    let output_index = ImportOutputIndex::load_with_ignore(&ctx.project_dir, &import_target, &ctx.project_ignore)?;
    let registry = output_index.registry().clone();
    let editor_only = editor_only_asset_ids(&registry, &output_index)?;
    let role_types = RoleAssetTypes::new(&ctx.engine_packages, ctx.role.is_server());
    let mut not_packed = role_excluded_asset_ids(&role_types, &registry, &output_index, &editor_only)?;
    not_packed.extend(&editor_only);
    input_validation::validate_input_assets(ctx, &output_index, &not_packed)
}

#[cfg(not(feature = "acacia-input"))]
pub(super) fn step_validate_input_maps(_ctx: &BuildContext) -> Result<(), BuildError> {
    Ok(())
}

pub(super) fn step_pack_content_groups(ctx: &BuildContext) -> Result<(), BuildError> {
    let _span = tracing::info_span!(target: "acacia::build", "step_pack_content_groups").entered();
    let groups_dir = ctx.paths.data_dir().join("groups");
    std::fs::create_dir_all(&groups_dir)?;

    let content_groups = &ctx.manifest.assets.content_groups;
    let label_map = &ctx.manifest.assets.labels;

    let import_target = ctx.import_target()?;
    let output_index = ImportOutputIndex::load_with_ignore(&ctx.project_dir, &import_target, &ctx.project_ignore)?;
    let registry = output_index.registry().clone();

    // Editor-folder assets and Graph authoring node-views (with the
    // stylesheets they link) are editor-only source presentation, never
    // runtime content. Exclude them from every group, including any project
    // label that explicitly names them.
    let editor_only = editor_only_asset_ids(&registry, &output_index)?;
    let role_types = RoleAssetTypes::new(&ctx.engine_packages, ctx.role.is_server());
    let role_excluded = role_excluded_asset_ids(&role_types, &registry, &output_index, &editor_only)?;
    report_role_excluded(ctx, &registry, &role_excluded);

    let default_compression = default_compression_for(ctx.profile, &ctx.manifest.build.release);
    let zstd_level = zstd_level_for(ctx.profile);

    // Assembled once: imported node bytes are checked against the project's
    // engine packages and the runtime decoders as they stage into a group.
    let components = authoring_components();
    let zone_registry = build_zone_registry(ctx)?;

    let mut assigned: HashSet<AssetId> = HashSet::new();
    let mut all_entries: Vec<CatalogEntry> = Vec::new();
    let mut all_groups: Vec<GroupDescriptor> = Vec::new();
    let mut group_names: HashMap<GroupId, String> = HashMap::new();
    let mut packed_asset_types: HashMap<AssetId, String> = HashMap::new();
    let mut packed_zone_profiles: Vec<PackedZoneProfile> = Vec::new();
    let mut packed_terrains: Vec<PackedTerrainData> = Vec::new();
    let mut next_group_id: u32 = 1;

    let mut sorted_group_names: Vec<&String> = content_groups.keys().collect();
    sorted_group_names.sort();

    // A group that compresses writes its stored assets to a sibling named for
    // it, so the suffix is reserved. Refused by name here rather than caught as
    // a file collision at write time, because the name is the only thing the
    // author can act on.
    for group_name in &sorted_group_names {
        if group_name.ends_with(STORED_GROUP_SUFFIX) {
            return Err(ContentGroupBuildError::ReservedGroupSuffix {
                group: (*group_name).clone(),
                suffix: STORED_GROUP_SUFFIX,
            }
            .into());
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
            if editor_only.contains(asset_id)
                || role_excluded.contains(asset_id)
                || output_index.is_build_only(*asset_id)
            {
                // Consume the label reference without packing: mark assigned so
                // the default group also skips it.
                assigned.insert(*asset_id);
                continue;
            }
            let Some(imported) = output_index.read(*asset_id)? else {
                return Err(ContentGroupBuildError::MissingImportOutput {
                    group: (*group_name).clone(),
                    asset_id: *asset_id,
                    target: import_target.cache_key().to_owned(),
                }
                .into());
            };
            let entry = registry
                .lookup(*asset_id)
                .ok_or_else(|| ContentGroupBuildError::MissingRegistryEntry {
                    group: (*group_name).clone(),
                    asset_id: *asset_id,
                })?;
            let type_name = entry.type_name().to_owned();
            validate_ui_payload(entry.path(), &type_name, &imported)?;
            let key = entry.key();
            let data = staged_node_data(&components, ctx, entry.path(), &type_name, imported)?;
            if let Some(profile) = validate_zone_profile_payload(&zone_registry, entry.path(), &type_name, &data)? {
                packed_zone_profiles.push(profile);
            }
            if let Some(terrain) = collect_packed_terrain_data(entry.path(), *asset_id, group_name, &type_name, &data)?
            {
                packed_terrains.push(terrain);
            }
            let dependencies = role_dependencies(
                ctx,
                &role_types,
                &registry,
                &role_excluded,
                entry.path(),
                &type_name,
                output_index.dependencies(*asset_id),
            )?;
            packed_asset_types.insert(*asset_id, type_name.clone());
            assets.push(GroupAsset {
                asset_id: *asset_id,
                source_path: key.to_string(),
                type_name,
                dependencies,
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
        for group in &groups {
            group_names.insert(group.id, (*group_name).clone());
        }
        all_groups.extend(groups);
        all_entries.extend(entries);
    }

    let mut default_assets: Vec<GroupAsset> = Vec::new();
    for entry in registry.all_entries() {
        if assigned.contains(&entry.id())
            || editor_only.contains(&entry.id())
            || role_excluded.contains(&entry.id())
            || output_index.is_build_only(entry.id())
        {
            continue;
        }
        if let Some(imported) = output_index.read(entry.id())? {
            let type_name = entry.type_name().to_owned();
            validate_ui_payload(entry.path(), &type_name, &imported)?;
            let key = entry.key();
            let data = staged_node_data(&components, ctx, entry.path(), &type_name, imported)?;
            if let Some(profile) = validate_zone_profile_payload(&zone_registry, entry.path(), &type_name, &data)? {
                packed_zone_profiles.push(profile);
            }
            if let Some(terrain) = collect_packed_terrain_data(entry.path(), entry.id(), "default", &type_name, &data)?
            {
                packed_terrains.push(terrain);
            }
            let dependencies = role_dependencies(
                ctx,
                &role_types,
                &registry,
                &role_excluded,
                entry.path(),
                &type_name,
                output_index.dependencies(entry.id()),
            )?;
            packed_asset_types.insert(entry.id(), type_name.clone());
            default_assets.push(GroupAsset {
                asset_id: entry.id(),
                source_path: key.to_string(),
                type_name,
                dependencies,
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
        for group in &groups {
            group_names.insert(group.id, "default".to_owned());
        }
        all_groups.extend(groups);
        all_entries.extend(entries);
    }

    ensure_dependencies_are_packed(&all_entries, &import_target.cache_key())?;
    validate_zone_profile_dependencies(ctx, &zone_registry, &packed_zone_profiles, &packed_asset_types)?;
    validate_packed_terrain_tiles(&packed_terrains, &all_entries, &all_groups, &group_names)?;

    let catalog_staging = ctx.paths.data_dir().join(".catalog_staging");
    std::fs::create_dir_all(&catalog_staging)?;

    let entries_toml = toml::to_string(&CatalogStaging {
        schema: CATALOG_STAGING_SCHEMA,
        entries: all_entries,
        groups: all_groups,
    })
    .map_err(ContentGroupBuildError::SerializeCatalogStaging)?;
    std::fs::write(catalog_staging.join("staging.toml"), entries_toml)?;

    eprintln!("  content group packing complete");
    Ok(())
}

/// The ids of the registry entries the role's catalog leaves out: those whose
/// type the role does not load, and those nothing it packs asks for
/// ([`unrequested_asset_ids`]). A type that only disabled packages load fails
/// the build: nothing in the project could load the asset in any role.
fn role_excluded_asset_ids(
    role_types: &RoleAssetTypes,
    registry: &AssetRegistry,
    output_index: &ImportOutputIndex,
    editor_only: &HashSet<AssetId>,
) -> Result<HashSet<AssetId>, BuildError> {
    let mut excluded = HashSet::new();
    for entry in registry.all_entries() {
        if editor_only.contains(&entry.id()) || output_index.is_build_only(entry.id()) {
            continue;
        }
        match role_types.classify(entry.type_name()) {
            RoleAssetType::Kept => {}
            RoleAssetType::OutsideRole => {
                excluded.insert(entry.id());
            }
            RoleAssetType::NeedsPackage(packages) => {
                return Err(ContentGroupBuildError::AssetTypeNeedsPackage {
                    path: entry.path().to_owned(),
                    type_name: entry.type_name().to_owned(),
                    packages: packages.into_iter().map(str::to_owned).collect(),
                }
                .into());
            }
        }
    }
    let unrequested = unrequested_asset_ids(role_types, registry, output_index, |id| {
        !excluded.contains(&id) && !editor_only.contains(&id) && !output_index.is_build_only(id)
    })?;
    excluded.extend(unrequested);
    Ok(excluded)
}

/// The packed assets of the types the role's nodes do without that no other
/// packed asset asks for, by a dependency or by a reference in its data
/// ([`data_references`]). A dedicated server loads a mesh for the tileset
/// whose tiles collide with it, never for the node that draws it.
fn unrequested_asset_ids(
    role_types: &RoleAssetTypes,
    registry: &AssetRegistry,
    output_index: &ImportOutputIndex,
    is_packed: impl Fn(AssetId) -> bool,
) -> Result<HashSet<AssetId>, BuildError> {
    let (dropped_by_nodes, mut requesting): (Vec<_>, Vec<_>) = registry
        .all_entries()
        .iter()
        .filter(|entry| is_packed(entry.id()))
        .partition(|entry| role_types.drops_dependency(NODE_ASSET_TYPE, entry.type_name()));
    let mut unrequested: HashSet<AssetId> = dropped_by_nodes.iter().map(|entry| entry.id()).collect();
    if unrequested.is_empty() {
        return Ok(unrequested);
    }
    while let Some(entry) = requesting.pop() {
        let mut requests = output_index.dependencies(entry.id());
        requests.extend(data_references(output_index, entry)?);
        for dependency in requests {
            let Some(requested) = registry.lookup(dependency) else {
                continue;
            };
            if !role_types.drops_dependency(entry.type_name(), requested.type_name()) && unrequested.remove(&dependency)
            {
                requesting.push(requested);
            }
        }
    }
    Ok(unrequested)
}

/// The asset ids the published data of `entry` names, when that data is a
/// binary value: what a data asset's `AssetRef` fields hold. The value has no
/// schema, so every string that reads as an asset id counts, and the caller
/// keeps those the registry holds. A node asset names none here: the role's
/// rule for node dependencies already covers what its components reference.
fn data_references(
    output_index: &ImportOutputIndex,
    entry: &acacia_asset::RegistryEntry,
) -> Result<Vec<AssetId>, BuildError> {
    let mut references = Vec::new();
    if entry.type_name() != NODE_ASSET_TYPE
        && let Some(bytes) = output_index.read(entry.id())?
        && let Ok(value) = acacia_binary::binary_value::decode(&bytes)
    {
        acacia_node::collect_value_asset_ids(&value, &mut references);
    }
    Ok(references)
}

fn report_role_excluded(ctx: &BuildContext, registry: &AssetRegistry, excluded: &HashSet<AssetId>) {
    if excluded.is_empty() {
        return;
    }
    let mut skipped_by_type: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in excluded.iter().filter_map(|id| registry.lookup(*id)) {
        *skipped_by_type.entry(entry.type_name()).or_default() += 1;
    }
    let types: Vec<String> = skipped_by_type
        .iter()
        .map(|(type_name, count)| format!("{type_name} x{count}"))
        .collect();
    eprintln!(
        "  skipped {} assets the {} runtime does not load: {}",
        excluded.len(),
        ctx.role.as_str(),
        types.join(", ")
    );
}

/// The dependencies a packed asset keeps: all but those the role does without
/// ([`RoleAssetTypes::drops_dependency`]). The asset's loader asks for the
/// others, so one the role leaves out fails the build.
fn role_dependencies(
    ctx: &BuildContext,
    role_types: &RoleAssetTypes,
    registry: &AssetRegistry,
    role_excluded: &HashSet<AssetId>,
    asset_path: &str,
    asset_type: &str,
    dependencies: Vec<AssetId>,
) -> Result<Vec<AssetId>, BuildError> {
    let mut kept = Vec::with_capacity(dependencies.len());
    for dependency in dependencies {
        let Some(entry) = registry.lookup(dependency) else {
            kept.push(dependency);
            continue;
        };
        if role_types.drops_dependency(asset_type, entry.type_name()) {
            continue;
        }
        if role_excluded.contains(&dependency) {
            return Err(ContentGroupBuildError::RoleExcludedDependency {
                asset: asset_path.to_owned(),
                asset_type: asset_type.to_owned(),
                dependency: entry.path().to_owned(),
                dependency_type: entry.type_name().to_owned(),
                role: ctx.role.as_str(),
            }
            .into());
        }
        kept.push(dependency);
    }
    Ok(kept)
}

/// Every dependency a catalog entry declares must itself be an entry in the
/// same catalog. Naming a dependency that lives in another content group is
/// fine — the player resolves it through the catalog, not through the group
/// file — so only an id that is in no group at all fails here. Shipping such
/// an entry would hand the player a graph edge it can never follow, and the
/// asset that depends on it would fail to load at runtime instead of at build
/// time.
fn ensure_dependencies_are_packed(entries: &[CatalogEntry], target_cache_key: &str) -> Result<(), BuildError> {
    let packed: HashSet<AssetId> = entries.iter().map(|entry| entry.asset_id).collect();
    for entry in entries {
        for dependency in &entry.dependencies {
            if packed.contains(dependency) {
                continue;
            }
            let key = entry.keys.first().map(String::as_str).unwrap_or("<no catalog key>");
            return Err(ContentGroupBuildError::UnpackedDependency {
                asset_id: entry.asset_id,
                key: key.to_owned(),
                dependency: *dependency,
                target: target_cache_key.to_owned(),
            }
            .into());
        }
    }
    Ok(())
}

/// Validate an imported node's staged bytes before they enter a content group.
/// The node importer already wrote every component in the descriptor-id form
/// players decode, so the bytes ship verbatim unless the role leaves a node or
/// component out ([`filter_nodes_for_role`]). The build still fails with the
/// asset path on a component whose owning engine package the project disabled,
/// or one the runtime would refuse to decode (a name-form key among them).
/// Every non-node type passes through unchecked.
fn staged_node_data(
    components: &AuthoringComponents,
    ctx: &BuildContext,
    asset_path: &str,
    type_name: &str,
    data: Vec<u8>,
) -> Result<Vec<u8>, BuildError> {
    if type_name != NODE_ASSET_TYPE {
        return Ok(data);
    }
    let node_file =
        acacia_node::binary::read::read_binary(&data).map_err(|source| ContentGroupBuildError::ReadImportedNode {
            asset_path: asset_path.to_owned(),
            source,
        })?;
    if node_file.is_ui_document() {
        if !ctx.engine_packages.contains("acacia-ui") {
            return Err(ContentGroupBuildError::AssetTypeNeedsPackage {
                path: asset_path.to_owned(),
                type_name: type_name.to_owned(),
                packages: vec!["acacia-ui".to_owned()],
            }
            .into());
        }
        return Ok(data);
    }
    let mut node_file = node_file;
    let package_issues =
        components.validate_enabled_packages(&node_file, |package| ctx.engine_packages.contains(package));
    if !package_issues.is_empty() {
        return Err(ContentGroupBuildError::UnpackableImportedNode {
            asset_path: asset_path.to_owned(),
            issues: package_issues,
        }
        .into());
    }
    let removed = filter_nodes_for_role(ctx, components, &mut node_file).map_err(|issues| {
        ContentGroupBuildError::UnpackableImportedNode {
            asset_path: asset_path.to_owned(),
            issues,
        }
    })?;
    let decode_issues =
        super::node_validation::validate_canonical_components(components, &node_file, Some(&ctx.project_dir));
    if !decode_issues.is_empty() {
        return Err(ContentGroupBuildError::InvalidImportedNodeComponents {
            asset_path: asset_path.to_owned(),
            issues: decode_issues,
        }
        .into());
    }
    if removed.is_empty() {
        return Ok(data);
    }
    acacia_node::binary::write::write_binary(&node_file).map_err(|source| {
        AssetBuildError::PackNodeFile {
            path: asset_path.into(),
            source,
        }
        .into()
    })
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CatalogStaging {
    schema: u32,
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
}

pub(super) fn step_generate_catalog(ctx: &BuildContext) -> Result<(), BuildError> {
    let _span = tracing::info_span!(target: "acacia::build", "step_generate_catalog").entered();
    let data_dir = ctx.paths.data_dir();
    let staging_path = data_dir.join(".catalog_staging/staging.toml");

    if !staging_path.exists() {
        eprintln!("  no catalog staging data, skipping");
        return Ok(());
    }

    let staging_content = std::fs::read_to_string(&staging_path)?;
    let staging: CatalogStaging =
        toml::from_str(&staging_content).map_err(ContentGroupBuildError::ParseCatalogStaging)?;
    if staging.schema != CATALOG_STAGING_SCHEMA {
        return Err(ContentGroupBuildError::UnsupportedCatalogStagingSchema {
            actual: staging.schema,
            expected: CATALOG_STAGING_SCHEMA,
        }
        .into());
    }

    let catalog_bytes = BinaryCatalog::encode(&staging.entries, &staging.groups)?;
    ensure_catalog_types_are_loaded_by_role(ctx, &catalog_bytes)?;
    std::fs::write(data_dir.join("catalog.bin"), &catalog_bytes)?;

    let _ = std::fs::remove_dir_all(data_dir.join(".catalog_staging"));

    eprintln!(
        "  catalog generated: {} entries, {} groups",
        staging.entries.len(),
        staging.groups.len(),
    );
    Ok(())
}

/// No entry of the encoded catalog may have a type the role's runtime does not
/// load: its loader would fail with `NoLoader` on first use.
fn ensure_catalog_types_are_loaded_by_role(ctx: &BuildContext, catalog_bytes: &[u8]) -> Result<(), BuildError> {
    let role_types = RoleAssetTypes::new(&ctx.engine_packages, ctx.role.is_server());
    let path = ctx.paths.data_dir().join("catalog.bin");
    let catalog = BinaryCatalog::from_bytes(catalog_bytes)
        .map_err(|source| ContentGroupBuildError::DecodePackedCatalog { path, source })?;
    for entry in catalog.all_entries() {
        if role_types.classify(&entry.type_name) != RoleAssetType::Kept {
            return Err(ContentGroupBuildError::RoleExcludedTypePacked {
                key: entry
                    .keys
                    .first()
                    .cloned()
                    .unwrap_or_else(|| entry.asset_id.to_string()),
                type_name: entry.type_name.clone(),
                role: ctx.role.as_str(),
            }
            .into());
        }
    }
    Ok(())
}

pub(super) fn content_compression_cargo_features(ctx: &BuildContext) -> Result<Vec<String>, BuildError> {
    let path = ctx.paths.data_dir().join("catalog.bin");
    let bytes = std::fs::read(&path).map_err(|source| ContentGroupBuildError::ReadPackedCatalog {
        path: path.clone(),
        source,
    })?;
    let catalog = BinaryCatalog::from_bytes(&bytes).map_err(|source| ContentGroupBuildError::DecodePackedCatalog {
        path: path.clone(),
        source,
    })?;
    let mut lz4 = false;
    let mut zstd = false;
    for entry in catalog.all_entries() {
        let group =
            catalog
                .group_descriptor(entry.content_group)
                .ok_or(ContentGroupBuildError::PackedAssetMissingGroup {
                    asset_id: entry.asset_id,
                    group_id: entry.content_group.0,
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
