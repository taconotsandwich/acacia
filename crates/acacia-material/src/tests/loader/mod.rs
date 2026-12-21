use super::*;
use crate::engine::MaterialEngine as _;
use crate::material::{
    MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_SHEEN, MATERIAL_FLAG_SPECULAR,
    MATERIAL_FLAG_TRANSMISSION, Material, MaterialPassMask,
};

fn bake(source: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(source).expect("material fixture is UTF-8");
    let value = toml::from_str::<acacia_binary::Value>(text).expect("material fixture parses");
    acacia_binary::binary_value::encode(&value).unwrap()
}

mod core;
mod extensions;
mod models;
mod sampling;

mod subsurface;
