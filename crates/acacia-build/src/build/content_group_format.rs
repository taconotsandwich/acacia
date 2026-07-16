use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupId};

use crate::error::BuildError as CliError;

const GROUP_MAGIC: [u8; 4] = *b"AGRP";
const GROUP_VERSION: u32 = 1;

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
        let compressed = acacia_loader::compress_with_level(raw_data, compression, zstd_level)?;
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
