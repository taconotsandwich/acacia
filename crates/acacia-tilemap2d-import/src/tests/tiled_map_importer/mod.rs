use super::*;
use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::ImportExecuteRequest;
use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_node::file::NodeFile;
use acacia_tilemap::tile_data::{TileCell2D, TileData2DLoader};
use image::ImageEncoder;
use std::fs;
use std::path::PathBuf;

mod embedded_tilesets;
mod external_tilesets;
mod multiple_tilesets;
mod object_layers;
mod projection;
mod reimport;
mod support;
mod tile_data;
mod tint;
#[path = "validation.rs"]
mod validation;

fn read_packed_node(path: &std::path::Path) -> NodeFile {
    let bytes = fs::read(path).expect("read packed Node output");
    acacia_node::binary::read::read_binary(&bytes).expect("decode packed Node output")
}
