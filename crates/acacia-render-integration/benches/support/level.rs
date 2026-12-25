//! The content of a 3D level: meshes, textures, materials and the nodes that
//! draw them.

use acacia_binary::{Table, Value};
use acacia_core::{Asset as _, AssetId};
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat, Texture};
use acacia_material::PbrMaterial;
use acacia_mesh::{Mesh, encode_mesh, primitives::sphere_mesh};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D};
use uuid::Uuid;

use super::packed_game::Asset;

/// The meshes and the materials a level shares between its nodes.
const SHARED: usize = 16;
/// The parts of one prop: a node that groups them and the nodes it draws.
const PROP: usize = 10;

/// The meshes, materials and albedo and normal textures every level uses.
pub fn shared_assets() -> Vec<Asset> {
    let mut assets = Vec::new();
    for index in 0..SHARED {
        assets.push(mesh(mesh_id(index), 32));
        let textures = [2 * index, 2 * index + 1].map(texture_id);
        assets.extend(textures.map(|id| texture(id, 256)));
        assets.push(material(material_id(index), textures));
    }
    assets
}

/// A level of `nodes` nodes, one in ten of them a group over nine that each
/// draw one of the shared meshes with one of the shared materials.
pub fn level(id: u128, nodes: usize) -> NodeFile {
    let node_id = |index: usize| Uuid::from_u128((id << 64) | (index as u128 + 1));
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(id << 64),
            name: format!("Level {id}"),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: (0..nodes)
            .map(|index| {
                let part = index % PROP;
                let mut node = NodeData::general(node_id(index), format!("Part {index}"));
                node.dimension = Some("3d".into());
                node.order = part as i32;
                node.parent = (part != 0).then(|| node_id(index - part));
                node.transform_3d = Some(TransformData3D {
                    position: [index as f32, part as f32, 0.5],
                    ..TransformData3D::default()
                });
                if part != 0 {
                    let mesh = table([("Mesh", mesh_id(index % SHARED))]);
                    let material = table([("Material", material_id(index / PROP % SHARED))]);
                    node.components.insert("MeshFilter".to_owned(), mesh);
                    node.components.insert("MeshRenderer".to_owned(), material);
                }
                node
            })
            .collect(),
    }
}

/// A sphere of `rings` rings and twice as many sectors.
pub fn mesh(id: AssetId, rings: u32) -> Asset {
    Asset {
        id,
        type_name: Mesh::TYPE_NAME,
        key: format!("project://meshes/{id}.glb"),
        dependencies: Vec::new(),
        bytes: encode_mesh(&sphere_mesh(rings * 2, rings)).expect("the mesh encodes"),
    }
}

/// A square BC7 texture with its whole mip chain. One block in two repeats the
/// one before it, so the texture compresses about as an authored one does.
pub fn texture(id: AssetId, size: u32) -> Asset {
    let format = ImageFormat::Bc7;
    let mips = size.ilog2() + 1;
    let mut bytes = ATEX_MAGIC.to_vec();
    for value in [ATEX_VERSION, size, size, format.stable_id(), mips] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut block = [0_u8; 16];
    for level in 0..mips {
        let extent = (size >> level).max(1);
        let length = format.data_len_for_extent(extent, extent);
        bytes.extend_from_slice(&(length as u32).to_le_bytes());
        for _ in 0..length / block.len() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            if state & 1 == 0 {
                block[..8].copy_from_slice(&state.to_le_bytes());
                block[8..].copy_from_slice(&state.rotate_left(29).to_le_bytes());
            }
            bytes.extend_from_slice(&block);
        }
    }
    Asset {
        id,
        type_name: Texture::TYPE_NAME,
        key: format!("project://textures/{id}.png"),
        dependencies: Vec::new(),
        bytes,
    }
}

/// A PBR material with an albedo and a normal texture.
pub fn material(id: AssetId, [albedo, normal]: [AssetId; 2]) -> Asset {
    let mut definition = Table::new();
    for (name, value) in [
        ("type", Value::String(PbrMaterial::TYPE_NAME.to_owned())),
        (
            "base_color",
            Value::Array([1.0, 0.9, 0.8, 1.0].map(Value::Float).to_vec()),
        ),
        ("metallic", Value::Float(0.1)),
        ("roughness", Value::Float(0.6)),
        ("albedo_texture", Value::String(albedo.to_string())),
        ("normal_texture", Value::String(normal.to_string())),
    ] {
        definition.insert(name.to_owned(), value);
    }
    Asset {
        id,
        type_name: PbrMaterial::TYPE_NAME,
        key: format!("project://materials/{id}.acaciadata"),
        dependencies: vec![albedo, normal],
        bytes: acacia_binary::binary_value::encode(&Value::Table(definition)).expect("the material encodes"),
    }
}

fn mesh_id(index: usize) -> AssetId {
    AssetId::from_uuid(Uuid::from_u128(0x1000 + index as u128))
}

fn material_id(index: usize) -> AssetId {
    AssetId::from_uuid(Uuid::from_u128(0x2000 + index as u128))
}

fn texture_id(index: usize) -> AssetId {
    AssetId::from_uuid(Uuid::from_u128(0x3000 + index as u128))
}

fn table<const N: usize>(fields: [(&str, AssetId); N]) -> Value {
    let mut table = Table::new();
    for (name, id) in fields {
        table.insert(name.to_owned(), Value::String(id.to_string()));
    }
    Value::Table(table)
}
