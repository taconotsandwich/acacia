use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
use acacia_loader::BinaryCatalog;
use acacia_project::manifest::{BuildReleaseSection, PackCompression};

use super::authoring_registry::{authoring_components, AuthoringComponents};
use super::content_group_assets::{editor_only_graph_view_asset_ids, ImportOutputIndex};
use super::content_group_format::{write_group_file, GroupAsset};
use super::shader_validation::ProjectShaders;
use crate::build::BuildContext;
use crate::error::BuildError as CliError;
use crate::platform::BuildProfile;

const CATALOG_STAGING_SCHEMA: u32 = 1;

/// Catalog type name the node importer stamps on imported `.acacia` outputs.
/// Their staged bytes are canonicalized before grouping; every other type
/// passes through untouched (mirrors `shader_validation::SHADER_TYPE_NAME`).
const NODE_TYPE_NAME: &str = "acacia.node.nodeasset";

pub(super) fn parse_compression(
    group_name: &str,
    s: &str,
    default: Compression,
) -> Result<Compression, CliError> {
    // An empty/unset setting takes the profile-derived `default`; any explicit
    // value is always honored exactly as written.
    match s.trim().to_lowercase().as_str() {
        "" => Ok(default),
        "lz4" => Ok(Compression::Lz4),
        "none" => Ok(Compression::None),
        "zstd" => Ok(Compression::Zstd),
        other => Err(CliError::Other(format!(
            "content group '{group_name}' has invalid compression '{other}'; expected 'lz4', 'zstd', 'none', or empty for the default"
        ))),
    }
}

/// Compression applied to a content group whose setting is empty/unset. Dev
/// keeps Lz4 for fastest load; release takes the project's
/// `[build.release].pack_compression` knob, whose default (zstd) is the
/// smaller shipping pack.
fn default_compression_for(profile: BuildProfile, release: &BuildReleaseSection) -> Compression {
    match profile {
        BuildProfile::Dev => Compression::Lz4,
        BuildProfile::Release => match release.pack_compression {
            PackCompression::None => Compression::None,
            PackCompression::Lz4 => Compression::Lz4,
            PackCompression::Zstd => Compression::Zstd,
        },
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

pub(super) fn step_pack_content_groups(
    ctx: &BuildContext,
    project_shaders: &ProjectShaders,
) -> Result<(), CliError> {
    eprintln!("step 11/14: packing content groups...");

    let groups_dir = ctx.build_dir.join("data/groups");
    std::fs::create_dir_all(&groups_dir)?;

    let content_groups = &ctx.manifest.assets.content_groups;
    let label_map = &ctx.manifest.assets.labels;

    let import_target = ctx.target.import_target(ctx.role);
    let output_index = ImportOutputIndex::load(&ctx.project_dir, &import_target)?;
    let registry = output_index.registry().clone();

    // Graph authoring node-views (and the stylesheets they link) are editor-only
    // source presentation, never runtime UI. Exclude them from every group,
    // including any project label that explicitly names them.
    let editor_only_graph_views = editor_only_graph_view_asset_ids(&registry, &output_index)?;

    let default_compression = default_compression_for(ctx.profile, &ctx.manifest.build.release);
    let zstd_level = zstd_level_for(ctx.profile);

    // Assembled once: imported node bytes are rewritten from name-form to
    // descriptor-id component keys as they stage into a group.
    let components = authoring_components();

    let mut assigned: HashSet<AssetId> = HashSet::new();
    let mut all_entries: Vec<CatalogEntry> = Vec::new();
    let mut all_groups: Vec<GroupDescriptor> = Vec::new();
    let mut next_group_id: u32 = 1;

    let mut sorted_group_names: Vec<&String> = content_groups.keys().collect();
    sorted_group_names.sort();

    for group_name in &sorted_group_names {
        let config = &content_groups[*group_name];
        let compression = parse_compression(
            group_name.as_str(),
            &config.compression,
            default_compression,
        )?;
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

        let mut assets: Vec<GroupAsset> = Vec::new();
        for asset_id in &group_asset_ids {
            if editor_only_graph_views.contains(asset_id) {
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
            let key = entry.key();
            let Some(data) = project_shaders.packed_data(*asset_id, &type_name, imported)? else {
                assigned.insert(*asset_id);
                continue;
            };
            let data = staged_node_data(&components, ctx, entry.path(), &type_name, data)?;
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

        let filename = format!("{group_name}.group");
        let (_, entries) = write_group_file(
            group_id,
            group_name,
            compression,
            zstd_level,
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

    let mut default_assets: Vec<GroupAsset> = Vec::new();
    for entry in registry.all_entries() {
        if assigned.contains(&entry.id()) || editor_only_graph_views.contains(&entry.id()) {
            continue;
        }
        if let Some(imported) = output_index.read(entry.id())? {
            let type_name = entry.type_name().to_owned();
            let key = entry.key();
            let Some(data) = project_shaders.packed_data(entry.id(), &type_name, imported)? else {
                continue;
            };
            let data = staged_node_data(&components, ctx, entry.path(), &type_name, data)?;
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
        let group_id = GroupId(next_group_id);
        let filename = "default.group";

        let (_, entries) = write_group_file(
            group_id,
            "default",
            default_compression,
            zstd_level,
            &default_assets,
            &groups_dir,
            label_map,
        )?;

        all_groups.push(GroupDescriptor {
            id: group_id,
            file: format!("groups/{filename}"),
            compression: default_compression,
            always_loaded: false,
        });
        all_entries.extend(entries);

        eprintln!("  group 'default': {} assets", default_assets.len());
    }

    ensure_dependencies_are_packed(&all_entries, &import_target.cache_key())?;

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
fn ensure_dependencies_are_packed(
    entries: &[CatalogEntry],
    target_cache_key: &str,
) -> Result<(), CliError> {
    let packed: HashSet<AssetId> = entries.iter().map(|entry| entry.asset_id).collect();
    for entry in entries {
        for dependency in &entry.dependencies {
            if packed.contains(dependency) {
                continue;
            }
            let key = entry
                .keys
                .first()
                .map(String::as_str)
                .unwrap_or("<no catalog key>");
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
    let (canonical, issues) =
        acacia_node::canonicalize_node_components(&node_file, &components.registry);
    if !issues.is_empty() {
        return Err(CliError::Other(format!(
            "failed to canonicalize components in {asset_path}: {}",
            issues.join("; ")
        )));
    }
    let package_issues = components
        .validate_enabled_packages(&canonical, |package| ctx.engine_packages.contains(package));
    if !package_issues.is_empty() {
        return Err(CliError::Other(format!(
            "unpackable components in {asset_path}: {}",
            package_issues.join("; ")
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
    eprintln!("step 12/14: generating catalog...");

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
            "unsupported catalog staging schema version: {}; expected 1",
            staging.schema
        )));
    }

    let catalog_bytes = BinaryCatalog::encode(&staging.entries, &staging.groups);
    std::fs::write(data_dir.join("catalog.bin"), &catalog_bytes)?;

    let _ = std::fs::remove_dir_all(data_dir.join(".catalog_staging"));

    eprintln!(
        "  catalog generated: {} entries, {} groups",
        staging.entries.len(),
        staging.groups.len(),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Empty/unset content-group compression: dev is pinned to Lz4 for load
    /// speed; release follows the `[build.release].pack_compression` knob,
    /// whose default is zstd (the former dist behavior).
    #[test]
    fn unset_default_is_profile_and_knob_driven() {
        let default_knobs = BuildReleaseSection::default();
        assert_eq!(
            default_compression_for(BuildProfile::Dev, &default_knobs),
            Compression::Lz4
        );
        assert_eq!(
            default_compression_for(BuildProfile::Release, &default_knobs),
            Compression::Zstd
        );

        for (knob, expected) in [
            (PackCompression::None, Compression::None),
            (PackCompression::Lz4, Compression::Lz4),
            (PackCompression::Zstd, Compression::Zstd),
        ] {
            let release = BuildReleaseSection {
                pack_compression: knob,
                ..BuildReleaseSection::default()
            };
            assert_eq!(
                default_compression_for(BuildProfile::Release, &release),
                expected
            );
            // Dev packing ignores the release knob entirely.
            assert_eq!(
                default_compression_for(BuildProfile::Dev, &release),
                Compression::Lz4
            );
        }
    }

    /// The full matrix: {dev, release} x {unset, lz4, zstd, none}. Only the
    /// unset column tracks the profile; explicit settings are always honored
    /// verbatim regardless of profile.
    #[test]
    fn parse_compression_matrix() {
        for profile in [BuildProfile::Dev, BuildProfile::Release] {
            let default = default_compression_for(profile, &BuildReleaseSection::default());

            // Unset follows the profile default.
            assert_eq!(
                parse_compression("g", "", default).unwrap(),
                default,
                "unset should follow profile {profile:?}"
            );
            // Whitespace/case-only settings are treated as unset.
            assert_eq!(parse_compression("g", "  ", default).unwrap(), default);

            // Explicit settings ignore the profile default entirely.
            assert_eq!(
                parse_compression("g", "lz4", default).unwrap(),
                Compression::Lz4
            );
            assert_eq!(
                parse_compression("g", "ZSTD", default).unwrap(),
                Compression::Zstd
            );
            assert_eq!(
                parse_compression("g", "none", default).unwrap(),
                Compression::None
            );

            // Unknown values still error.
            assert!(parse_compression("g", "brotli", default).is_err());
        }
    }

    /// Zstd encode level is level 19 for `release`, level 3 for `dev`.
    #[test]
    fn zstd_level_is_profile_driven() {
        assert_eq!(
            zstd_level_for(BuildProfile::Dev),
            acacia_loader::DEFAULT_ZSTD_LEVEL
        );
        assert_eq!(
            zstd_level_for(BuildProfile::Release),
            acacia_loader::MAX_ZSTD_LEVEL
        );
        assert_eq!(acacia_loader::MAX_ZSTD_LEVEL, 19);
        assert_eq!(acacia_loader::DEFAULT_ZSTD_LEVEL, 3);
    }
}
