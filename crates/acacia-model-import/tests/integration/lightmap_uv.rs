use acacia_asset::{AssetKey, ImportTarget, ImporterSettings};
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_mesh::{Mesh, MeshLoader, encode_mesh};
use acacia_model_import::{
    ModelDocument, ModelImportCapabilities, ModelMesh, PassthroughEncoder, decode_model_import_settings, emit_model,
    model_import_settings_schema,
};

use super::support;

fn tetrahedron() -> ModelMesh {
    ModelMesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uv_sets: vec![vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]],
        colors: (0..4)
            .map(|i| acacia_core::Color::new(i as f32 / 4.0, 0.5, 1.0, 1.0))
            .collect(),
        tangents: vec![[1.0, 0.0, 0.0, -1.0]; 4],
        indices: vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
        ..ModelMesh::default()
    }
}

fn emit(source: &ModelMesh, enabled: bool) -> (Mesh, Vec<u8>) {
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join("fixture.gltf");
    let capabilities = ModelImportCapabilities::full();
    let mut values = model_import_settings_schema(capabilities).defaults().values().clone();
    values.insert("generate_lightmap_uvs".into(), acacia_binary::Value::Boolean(enabled));
    values.insert("lightmap_uv_padding".into(), acacia_binary::Value::Integer(4));
    values.insert("lightmap_uv_resolution".into(), acacia_binary::Value::Integer(128));
    values
        .get_mut("lod")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .insert("enabled".into(), acacia_binary::Value::Boolean(false));
    let settings = ImporterSettings::new(values).unwrap();
    let decoded = decode_model_import_settings(&settings, capabilities).unwrap();
    let id = AssetId::new();
    let context = support::execute_request(
        id,
        AssetKey::project("assets/fixture.gltf").unwrap(),
        source_path.to_str().unwrap(),
        temp.path().to_str().unwrap(),
        settings,
        ImportTarget::default(),
        temp.path(),
    );
    let result = emit_model(
        &context,
        &ModelDocument {
            meshes: vec![source.clone()],
            ..ModelDocument::default()
        },
        &decoded,
        &PassthroughEncoder,
    )
    .unwrap();
    let bytes = std::fs::read(&result.outputs[0].output_path).unwrap();
    let mesh = MeshLoader.load(&bytes, &mut LoadContext::new(id)).unwrap();
    (mesh, bytes)
}

fn positive_overlap(a: [[f32; 2]; 3], b: [[f32; 2]; 3]) -> bool {
    for triangle in [a, b] {
        for edge in 0..3 {
            let p = triangle[edge];
            let q = triangle[(edge + 1) % 3];
            let axis = [p[1] - q[1], q[0] - p[0]];
            let project = |points: [[f32; 2]; 3]| points.map(|v| v[0] * axis[0] + v[1] * axis[1]);
            let pa = project(a);
            let pb = project(b);
            let lo = |v: [f32; 3]| v.into_iter().fold(f32::INFINITY, f32::min);
            let hi = |v: [f32; 3]| v.into_iter().fold(f32::NEG_INFINITY, f32::max);
            if hi(pa) <= lo(pb) + 1e-7 || hi(pb) <= lo(pa) + 1e-7 {
                return false;
            }
        }
    }
    true
}

#[test]
fn generated_lightmap_uvs_cover_split_vertices_without_triangle_overlap() {
    let source = tetrahedron();
    let (mesh, _) = emit(&source, true);
    let uv = acacia_mesh::engine::lightmap_uvs(&mesh).expect("generated second UV set");
    assert_eq!(uv.len(), mesh.vertex_count());
    assert!(mesh.vertex_count() > source.positions.len(), "closed mesh needs seams");
    assert!(uv.iter().flatten().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
    let triangles: Vec<[[f32; 2]; 3]> = acacia_mesh::engine::indices(&mesh)
        .as_chunks::<3>()
        .0
        .iter()
        .map(|i| [uv[i[0] as usize], uv[i[1] as usize], uv[i[2] as usize]])
        .collect();
    for (index, a) in triangles.iter().enumerate() {
        let area = (a[1][0] - a[0][0]) * (a[2][1] - a[0][1]) - (a[1][1] - a[0][1]) * (a[2][0] - a[0][0]);
        assert!(area.abs() > 1e-7, "UV triangle must have positive area");
        for b in &triangles[index + 1..] {
            assert!(!positive_overlap(*a, *b), "UV triangle interiors overlap");
        }
    }
    let mesh_positions = acacia_mesh::engine::positions(&mesh);
    let mesh_normals = acacia_mesh::engine::normals(&mesh);
    let mesh_uvs = acacia_mesh::engine::uvs(&mesh);
    let mesh_uv_sets = acacia_mesh::engine::uv_sets(&mesh);
    let mesh_colors = acacia_mesh::engine::colors(&mesh);
    let mesh_tangents = acacia_mesh::engine::tangents(&mesh);
    for (index, position) in mesh_positions.iter().enumerate() {
        let original = source.positions.iter().position(|p| p == position).unwrap();
        assert_eq!(mesh_normals[index], source.normals[original]);
        assert_eq!(mesh_uvs[index], source.uv_sets[0][original]);
        assert_eq!(mesh_uv_sets[0][index], source.uv_sets[0][original]);
        assert_eq!(mesh_colors[index], source.colors[original]);
        assert_eq!(mesh_tangents[index], source.tangents[original]);
    }
    for (&new, &old) in acacia_mesh::engine::indices(&mesh).iter().zip(&source.indices) {
        assert_eq!(mesh_positions[new as usize], source.positions[old as usize]);
    }
}

#[test]
fn repeated_imports_are_byte_identical() {
    let source = tetrahedron();
    assert_eq!(emit(&source, true).1, emit(&source, true).1);
}

#[test]
fn lightmap_seams_preserve_tangents_derived_from_the_original_surface() {
    let mut source = tetrahedron();
    source.tangents.clear();
    let original = emit(&source, false).0;
    let generated = emit(&source, true).0;
    let orig_positions = acacia_mesh::engine::positions(&original);
    let orig_tangents = acacia_mesh::engine::tangents(&original);
    let gen_tangents = acacia_mesh::engine::tangents(&generated);
    for (index, position) in acacia_mesh::engine::positions(&generated).iter().enumerate() {
        let source_index = orig_positions.iter().position(|p| p == position).unwrap();
        assert_eq!(gen_tangents[index], orig_tangents[source_index]);
    }
}

#[test]
fn authored_second_set_and_disabled_generation_preserve_mesh_bytes() {
    let mut source = tetrahedron();
    let plain = emit(&source, false).0;
    assert_eq!(acacia_mesh::engine::positions(&plain), source.positions.as_slice());
    assert_eq!(acacia_mesh::engine::indices(&plain), source.indices.as_slice());
    assert_eq!(acacia_mesh::engine::uv_sets(&plain), source.uv_sets.as_slice());
    assert!(acacia_mesh::engine::lightmap_uvs(&plain).is_none());
    source
        .uv_sets
        .push(vec![[0.125, 0.25], [0.75, 0.25], [0.125, 0.875], [0.75, 0.875]]);
    let (disabled, bytes) = emit(&source, false);
    let (enabled, generated) = emit(&source, true);
    assert_eq!(generated, bytes);
    assert_eq!(acacia_mesh::engine::uv_sets(&enabled), source.uv_sets.as_slice());
    assert_eq!(encode_mesh(&enabled).unwrap(), encode_mesh(&disabled).unwrap());
}
