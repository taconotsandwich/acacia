use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
use acacia_loader::BinaryCatalog;
use acacia_project::manifest::{BuildReleaseSection, PackCompression};

use super::content_group_assets::{editor_only_graph_view_asset_ids, CacheFileIndex};
use super::content_group_format::write_group_file;
use super::shader_validation::PackedShaderAssets;
use crate::build::BuildContext;
use crate::error::BuildError as CliError;
use crate::platform::BuildProfile;

const CATALOG_STAGING_SCHEMA_V1: u32 = 1;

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

pub(super) fn step_pack_content_groups(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 7/14: packing content groups...");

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

    // Graph authoring node-views (and the stylesheets they link) are editor-only
    // source presentation, never runtime UI. Exclude them from every group,
    // including any project label that explicitly names them.
    let editor_only_graph_views =
        editor_only_graph_view_asset_ids(&ctx.project_dir, &registry, &cache_index)?;

    let default_compression = default_compression_for(ctx.profile, &ctx.manifest.build.release);
    let zstd_level = zstd_level_for(ctx.profile);

    let mut assigned: HashSet<AssetId> = HashSet::new();
    let mut all_entries: Vec<CatalogEntry> = Vec::new();
    let mut all_groups: Vec<GroupDescriptor> = Vec::new();
    let mut next_group_id: u32 = 1;
    let mut shader_assets = PackedShaderAssets::default();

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

        let mut assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
        for asset_id in &group_asset_ids {
            if editor_only_graph_views.contains(asset_id) {
                // Consume the label reference without packing: mark assigned so
                // the default group also skips it.
                assigned.insert(*asset_id);
                continue;
            }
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
            let type_name = entry.type_name.clone().ok_or_else(|| {
                CliError::Other(format!(
                    "asset {} has no canonical type identifier",
                    entry.id
                ))
            })?;
            let key = entry.key.as_ref().ok_or_else(|| {
                CliError::Other(format!("asset {} has no canonical asset key", entry.id))
            })?;
            shader_assets.observe(*asset_id, key.as_str(), &type_name, &data)?;
            assets.push((*asset_id, key.to_string(), type_name, data));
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

    let mut default_assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
    for entry in registry.all_entries() {
        if assigned.contains(&entry.id) || editor_only_graph_views.contains(&entry.id) {
            continue;
        }
        if let Some(cache_file) = cache_index.lookup(entry.id) {
            let data = std::fs::read(&cache_file)?;
            let type_name = entry.type_name.clone().ok_or_else(|| {
                CliError::Other(format!(
                    "asset {} has no canonical type identifier",
                    entry.id
                ))
            })?;
            let key = entry.key.as_ref().ok_or_else(|| {
                CliError::Other(format!("asset {} has no canonical asset key", entry.id))
            })?;
            shader_assets.observe(entry.id, key.as_str(), &type_name, &data)?;
            default_assets.push((entry.id, key.to_string(), type_name, data));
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

    // Validate the packed shader surface as a whole: `#import` between packed
    // shaders may cross group boundaries, so this runs only after every group
    // (including the default group) has been collected.
    shader_assets.validate()?;

    let catalog_staging = ctx.build_dir.join("data/.catalog_staging");
    std::fs::create_dir_all(&catalog_staging)?;

    let entries_toml = toml::to_string(&CatalogStaging {
        schema: CATALOG_STAGING_SCHEMA_V1,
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
    schema: u32,
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
}

pub(super) fn step_generate_catalog(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 8/14: generating catalog...");

    let data_dir = ctx.build_dir.join("data");
    let staging_path = data_dir.join(".catalog_staging/staging.toml");

    if !staging_path.exists() {
        eprintln!("  no catalog staging data, skipping");
        return Ok(());
    }

    let staging_content = std::fs::read_to_string(&staging_path)?;
    let staging: CatalogStaging = toml::from_str(&staging_content)
        .map_err(|e| CliError::Other(format!("failed to parse catalog staging: {e}")))?;
    if staging.schema != CATALOG_STAGING_SCHEMA_V1 {
        return Err(CliError::Other(format!(
            "unsupported catalog staging schema version: {}; expected v1",
            staging.schema
        )));
    }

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
