use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{encode_asset_group_v1, AssetGroupCompressionV1};
use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupId};

use crate::error::BuildError as CliError;

/// Write a single `.group` file and return catalog entries for the
/// assets it contains.
pub(super) fn write_group_file(
    group_id: GroupId,
    group_name: &str,
    compression: Compression,
    zstd_level: i32,
    assets: &[(AssetId, String, String, Vec<u8>)],
    output_dir: &Path,
    asset_labels: &HashMap<String, Vec<AssetId>>,
) -> Result<(PathBuf, Vec<CatalogEntry>), CliError> {
    let filename = format!("{group_name}.group");
    let out_path = output_dir.join(&filename);

    let compressed_assets = assets
        .iter()
        .map(|(_, _, _, raw_data)| {
            acacia_loader::compress_with_level(raw_data, compression, zstd_level)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let encoded_inputs = assets
        .iter()
        .zip(&compressed_assets)
        .map(|((asset_id, _, _, _), compressed)| (*asset_id, compressed.as_slice()))
        .collect::<Vec<_>>();
    let encoded_group = encode_asset_group_v1(group_compression_v1(compression), &encoded_inputs)?;

    let mut entries = Vec::with_capacity(assets.len());
    for ((asset_id, source_path, type_name, raw_data), record) in
        assets.iter().zip(encoded_group.records())
    {
        let uncompressed_size = u32::try_from(raw_data.len()).map_err(|_| {
            CliError::Other(format!(
                "asset {asset_id} is too large for an asset group V1 catalog entry"
            ))
        })?;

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
            offset: record.offset,
            compressed_size: record.compressed_size,
            uncompressed_size,
            dependencies: Vec::new(),
            keys: vec![source_path.clone()],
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
