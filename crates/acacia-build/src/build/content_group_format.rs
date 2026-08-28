use std::collections::HashMap;
use std::path::Path;

use acacia_asset::{encode_asset_group_v1, AssetGroupCompressionV1};
use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};

use crate::error::BuildError as CliError;

/// Catalog type names whose bytes are already a compressed container.
///
/// Compressing one again is a full pass over the payload for close to nothing
/// -- at release that pass is zstd level 19 over the whole clip -- and the
/// player pays a second pass on load, because a group is decompressed as it is
/// read. AV1 video in Matroska or MP4 is the case that ships; this is a list
/// rather than one name because a second such type would be the same fact
/// stated again rather than a second policy.
///
/// `acacia-build` does not link `acacia-video`, so the name is a literal here.
/// The source of truth for its value is
/// `<acacia_video::VideoClip as acacia_core::Asset>::TYPE_NAME`.
const STORED_TYPE_NAMES: &[&str] = &["acacia.video.videoclip"];

fn is_stored_type(type_name: &str) -> bool {
    STORED_TYPE_NAMES.contains(&type_name)
}

/// Suffix that names a group's stored sibling. Reserved: a project group
/// carrying it would write over a sibling's file.
pub(super) const STORED_GROUP_SUFFIX: &str = ".stored";

/// The name of the sibling group a compressed group's stored assets go to.
fn stored_group_name(group_name: &str) -> String {
    format!("{group_name}{STORED_GROUP_SUFFIX}")
}

/// One asset staged into a content group: everything the group encoder needs
/// to write its bytes and describe it in the catalog. Named rather than
/// positional because the catalog entry mirrors these fields one for one, and
/// a five-element tuple is exactly where a field goes missing unnoticed.
pub(super) struct GroupAsset {
    pub(super) asset_id: AssetId,
    /// The asset's catalog key: the `project://` path it was imported from.
    pub(super) source_path: String,
    pub(super) type_name: String,
    /// Assets this one declares in the import manifest.
    pub(super) dependencies: Vec<AssetId>,
    pub(super) data: Vec<u8>,
}

/// Write a single `.group` file and return its file name -- the catalog's own
/// name for the group -- plus catalog entries for the assets it contains.
///
/// The name is returned rather than reconstructed by the caller because the
/// rule that turns a group name into a file name lives here, and a second
/// copy of it elsewhere is a catalog that points at a file this never wrote.
pub(super) fn write_group_file(
    group_id: GroupId,
    group_name: &str,
    compression: Compression,
    zstd_level: i32,
    assets: &[GroupAsset],
    output_dir: &Path,
    asset_labels: &HashMap<String, Vec<AssetId>>,
) -> Result<(String, Vec<CatalogEntry>), CliError> {
    let filename = format!("{group_name}.group");
    let out_path = output_dir.join(&filename);

    let compressed_assets = assets
        .iter()
        .map(|asset| acacia_loader::compress_with_level(&asset.data, compression, zstd_level))
        .collect::<Result<Vec<_>, _>>()?;
    let encoded_inputs = assets
        .iter()
        .zip(&compressed_assets)
        .map(|(asset, compressed)| (asset.asset_id, compressed.as_slice()))
        .collect::<Vec<_>>();
    let encoded_group = encode_asset_group_v1(group_compression_v1(compression), &encoded_inputs)?;

    let mut entries = Vec::with_capacity(assets.len());
    for (asset, record) in assets.iter().zip(encoded_group.records()) {
        let asset_id = asset.asset_id;
        let uncompressed_size = u32::try_from(asset.data.len()).map_err(|_| {
            CliError::Other(format!(
                "asset {asset_id} is too large for an asset group V1 catalog entry"
            ))
        })?;

        let mut labels_for_asset = Vec::new();
        for (label, ids) in asset_labels {
            if ids.contains(&asset_id) {
                labels_for_asset.push(label.clone());
            }
        }
        labels_for_asset.sort();

        entries.push(CatalogEntry {
            asset_id,
            type_name: asset.type_name.clone(),
            content_group: group_id,
            offset: record.offset,
            compressed_size: record.compressed_size,
            uncompressed_size,
            dependencies: asset.dependencies.clone(),
            keys: vec![asset.source_path.clone()],
            labels: labels_for_asset,
        });
    }

    std::fs::write(&out_path, encoded_group.as_bytes())?;
    Ok((filename, entries))
}

/// One content group as it stands before anything is written: the assets that
/// reached it, and what the project said about how they are stored.
pub(super) struct StagedGroup<'a> {
    pub(super) id: GroupId,
    pub(super) name: &'a str,
    pub(super) compression: Compression,
    pub(super) always_loaded: bool,
    pub(super) assets: Vec<GroupAsset>,
}

/// Write a staged group, putting the assets a compression pass would not
/// shrink into a sibling group that stores them.
///
/// A sibling rather than a per-asset flag, because compression is a property
/// of the group file: `AssetGroupV1` carries one tag for the whole file, and
/// the player refuses a group whose tag disagrees with the catalog, so an
/// uncompressed record inside a compressed group is not something the format
/// can say. The sibling inherits `always_loaded`, and every asset keeps its
/// labels -- which is what `load_label` and the residency policy actually read.
/// What does not survive the split is `AssetServer::load_group` by raw id,
/// which nothing can reach on purpose in any case: group names are not in the
/// catalog, so there is no name to resolve an id from.
///
/// A group the project already asked to store is left whole. There is nothing
/// to split out of it, and a sibling holding everything would be the same
/// group under a second name.
pub(super) fn write_staged_group(
    staged: StagedGroup<'_>,
    stored_id: GroupId,
    zstd_level: i32,
    output_dir: &Path,
    asset_labels: &HashMap<String, Vec<AssetId>>,
) -> Result<(Vec<GroupDescriptor>, Vec<CatalogEntry>), CliError> {
    let (stored, compressible): (Vec<GroupAsset>, Vec<GroupAsset>) =
        if staged.compression == Compression::None {
            (Vec::new(), staged.assets)
        } else {
            staged
                .assets
                .into_iter()
                .partition(|asset| is_stored_type(&asset.type_name))
        };

    let mut groups = Vec::new();
    let mut entries = Vec::new();
    for (id, name, compression, assets) in [
        (
            staged.id,
            staged.name.to_string(),
            staged.compression,
            compressible,
        ),
        (
            stored_id,
            stored_group_name(staged.name),
            Compression::None,
            stored,
        ),
    ] {
        if assets.is_empty() {
            continue;
        }
        let (file, written) = write_group_file(
            id,
            &name,
            compression,
            zstd_level,
            &assets,
            output_dir,
            asset_labels,
        )?;
        groups.push(GroupDescriptor {
            id,
            file: format!("groups/{file}"),
            compression,
            always_loaded: staged.always_loaded,
        });
        entries.extend(written);
        eprintln!(
            "  group '{name}': {} assets, compression={compression:?}",
            assets.len(),
        );
    }
    Ok((groups, entries))
}

fn group_compression_v1(compression: Compression) -> AssetGroupCompressionV1 {
    match compression {
        Compression::None => AssetGroupCompressionV1::None,
        Compression::Lz4 => AssetGroupCompressionV1::Lz4,
        Compression::Zstd => AssetGroupCompressionV1::Zstd,
    }
}
