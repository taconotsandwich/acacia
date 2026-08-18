use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{encode_asset_group_v1, AssetGroupCompressionV1};
use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupId};

use crate::error::BuildError as CliError;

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

/// Write a single `.group` file and return catalog entries for the
/// assets it contains.
pub(super) fn write_group_file(
    group_id: GroupId,
    group_name: &str,
    compression: Compression,
    zstd_level: i32,
    assets: &[GroupAsset],
    output_dir: &Path,
    asset_labels: &HashMap<String, Vec<AssetId>>,
) -> Result<(PathBuf, Vec<CatalogEntry>), CliError> {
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
    Ok((out_path, entries))
}

fn group_compression_v1(compression: Compression) -> AssetGroupCompressionV1 {
    match compression {
        Compression::None => AssetGroupCompressionV1::None,
        Compression::Lz4 => AssetGroupCompressionV1::Lz4,
        Compression::Zstd => AssetGroupCompressionV1::Zstd,
    }
}
