use serde_json::json;
use std::path::{Path, PathBuf};

/// Generated geometry and motion; no external character or animation content.
pub(crate) fn write_rig(directory: &Path, name: &str, rest_y: f32) -> PathBuf {
    let mut bytes = Vec::new();
    let mut views = Vec::new();
    let mut append = |data: Vec<u8>| {
        while bytes.len() % 4 != 0 {
            bytes.push(0);
        }
        views.push(json!({"buffer": 0, "byteOffset": bytes.len(), "byteLength": data.len()}));
        bytes.extend(data);
    };
    let floats = |data: &[f32]| {
        data.iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>()
    };
    append(floats(&[-0.1, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 1.0, 0.0]));
    append(
        [1u16, 0, 0, 0]
            .repeat(3)
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect(),
    );
    append(floats(&[1.0, 0.0, 0.0, 0.0].repeat(3)));
    let mut inverse_bind = glam::Mat4::IDENTITY.to_cols_array().to_vec();
    inverse_bind.extend(glam::Mat4::from_translation(-glam::Vec3::X * rest_y).to_cols_array());
    append(floats(&inverse_bind));
    append(floats(&[0.0, 1.0]));
    append(floats(&[0.0, rest_y, 0.0, 0.0, rest_y + 1.0, 0.0]));
    let binary = format!("{name}.bin");
    let gltf = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0, 1]}],
        "nodes": [{"name": "mesh", "mesh": 0, "skin": 0}, {"name": "root", "children": [2]}, {"name": "joint", "translation": [0.0, rest_y, 0.0]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2}}]}],
        "skins": [{"name": "rig", "joints": [1, 2], "inverseBindMatrices": 3}],
        "animations": [{"name": "reach", "samplers": [{"input": 4, "output": 5, "interpolation": "LINEAR"}], "channels": [{"sampler": 0, "target": {"node": 2, "path": "translation"}}]}],
        "buffers": [{"uri": binary, "byteLength": bytes.len()}], "bufferViews": views,
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [-0.1, 0.0, 0.0], "max": [0.1, 1.0, 0.0]},
            {"bufferView": 1, "componentType": 5123, "count": 3, "type": "VEC4"},
            {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4"},
            {"bufferView": 3, "componentType": 5126, "count": 2, "type": "MAT4"},
            {"bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0.0], "max": [1.0]},
            {"bufferView": 5, "componentType": 5126, "count": 2, "type": "VEC3"}
        ]
    });
    std::fs::write(directory.join(binary), bytes).unwrap();
    let path = directory.join(format!("{name}.gltf"));
    std::fs::write(&path, serde_json::to_vec_pretty(&gltf).unwrap()).unwrap();
    path
}
