use super::*;
use acacia_core::{AssetId, Vector3};
use acacia_loader::{AssetLoader, LoadContext};

fn sample_mesh() -> Mesh {
    let uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: vec![acacia_core::Color::new(1.0, 0.0, 0.0, 1.0); 3],
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 2],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 1.0, 0.0)),
        vertex_format: MeshVertexAttributes::PositionNormalUV,
        lods: Vec::new(),
    }
}

#[test]
fn mesh_loader_round_trip() {
    let mesh = sample_mesh();
    let bytes = encode_mesh(&mesh).unwrap();
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");
    assert_eq!(loaded.positions, mesh.positions);
    assert_eq!(loaded.normals, mesh.normals);
    assert_eq!(loaded.uvs, mesh.uvs);
    assert_eq!(loaded.uv_sets, mesh.uv_sets);
    assert_eq!(loaded.colors, mesh.colors);
    assert_eq!(loaded.tangents, mesh.tangents);
    assert_eq!(loaded.indices, mesh.indices);
    assert_eq!(loaded.vertex_format, mesh.vertex_format);
}

#[test]
fn mesh_loader_lods_round_trip() {
    // Build a base mesh and attach two hand-made LOD levels, then verify the
    // levels (count, per-level triangle counts, thresholds, geometry)
    // survive an encode/decode cycle.
    let mut mesh = sample_mesh();
    let level0 = LodLevel {
        mesh: Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0, 1, 2],
            bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 1.0, 0.0)),
            vertex_format: MeshVertexAttributes::PositionNormalUV,
            lods: Vec::new(),
        },
        screen_threshold: 0.4,
        source_vertices: vec![2, 0, 1],
    };
    let level1 = LodLevel {
        mesh: Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0, 1, 0],
            bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)),
            vertex_format: MeshVertexAttributes::Position,
            lods: Vec::new(),
        },
        screen_threshold: 0.15,
        source_vertices: Vec::new(),
    };
    mesh.lods = vec![level0, level1];

    let bytes = encode_mesh(&mesh).unwrap();
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");

    assert_eq!(loaded.lods.len(), 2);
    assert_eq!(loaded.lods[0].mesh.indices.len(), 3);
    assert_eq!(loaded.lods[1].mesh.indices.len(), 3);
    assert_eq!(loaded.lods[0].mesh.positions.len(), 3);
    assert_eq!(loaded.lods[1].mesh.positions.len(), 2);
    assert_eq!(loaded.lods[0].screen_threshold, 0.4);
    assert_eq!(loaded.lods[1].screen_threshold, 0.15);
    assert_eq!(loaded.lods[0].source_vertices, [2, 0, 1]);
    assert!(loaded.lods[1].source_vertices.is_empty());
    assert_eq!(
        loaded.lods[0].mesh.vertex_format,
        MeshVertexAttributes::PositionNormalUV
    );
    assert_eq!(loaded.lods[1].mesh.vertex_format, MeshVertexAttributes::Position);
    // The base mesh must also survive unchanged.
    assert_eq!(loaded.positions, mesh.positions);
    assert_eq!(loaded.indices, mesh.indices);
}

#[test]
fn mesh_loader_generated_lods_round_trip() {
    // Use the real generator so the persisted shape matches production data.
    let mut mesh = sample_mesh();
    let dense = primitives::sphere_mesh(24, 16);
    let group = generate_lods(&dense, &LodGenConfig::default()).unwrap();
    assert!(!group.levels.is_empty());
    let expected_tris: Vec<usize> = group.levels.iter().map(|l| l.mesh.indices.len() / 3).collect();
    let expected_thresholds: Vec<f32> = group.levels.iter().map(|l| l.screen_threshold).collect();
    let expected_sources: Vec<Vec<u32>> = group.levels.iter().map(|l| l.source_vertices.clone()).collect();
    mesh.lods = group.levels;

    let bytes = encode_mesh(&mesh).unwrap();
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");

    let got_tris: Vec<usize> = loaded.lods.iter().map(|l| l.mesh.indices.len() / 3).collect();
    let got_thresholds: Vec<f32> = loaded.lods.iter().map(|l| l.screen_threshold).collect();
    assert_eq!(got_tris, expected_tris);
    assert_eq!(got_thresholds, expected_thresholds);
    let got_sources: Vec<Vec<u32>> = loaded.lods.iter().map(|l| l.source_vertices.clone()).collect();
    assert_eq!(got_sources, expected_sources);
    for level in &loaded.lods {
        assert!(level.mesh.lods.is_empty());
    }
}

#[test]
fn mesh_loader_reference_table_round_trip() {
    // Reference mode stores the base geometry plus each level's threshold
    // and source vertices only. The decoded mesh must expose one LOD level
    // per reference, carry the exact thresholds and source vertices, embed NO
    // LOD geometry, and preserve the base mesh.
    let mesh = sample_mesh();
    assert!(mesh.lods.is_empty());
    let thresholds = [0.4_f32, 0.15, 0.05];
    let sources = [vec![0, 1, 2], vec![2, 0], Vec::new()];
    let levels: Vec<LodLevel> = thresholds
        .iter()
        .zip(&sources)
        .map(|(&screen_threshold, source_vertices)| LodLevel {
            mesh: sample_mesh(),
            screen_threshold,
            source_vertices: source_vertices.clone(),
        })
        .collect();

    let bytes = encode_mesh_with_lod_refs(&mesh, &levels).unwrap();

    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");

    // One reference-only level per threshold; geometry is NOT embedded.
    assert_eq!(loaded.lods.len(), thresholds.len());
    let got_thresholds: Vec<f32> = loaded.lods.iter().map(|l| l.screen_threshold).collect();
    assert_eq!(got_thresholds, thresholds);
    let got_sources: Vec<Vec<u32>> = loaded.lods.iter().map(|l| l.source_vertices.clone()).collect();
    assert_eq!(got_sources, sources);
    for level in &loaded.lods {
        assert!(
            level.mesh.positions.is_empty() && level.mesh.indices.is_empty(),
            "reference levels must not embed geometry"
        );
        assert!(level.mesh.lods.is_empty());
    }

    // The base mesh survives unchanged.
    assert_eq!(loaded.positions, mesh.positions);
    assert_eq!(loaded.normals, mesh.normals);
    assert_eq!(loaded.indices, mesh.indices);
    assert_eq!(loaded.vertex_format, mesh.vertex_format);
    assert_eq!(loaded.bounds.min(), mesh.bounds.min());
    assert_eq!(loaded.bounds.max(), mesh.bounds.max());
}

#[test]
fn mesh_loader_reference_mode_ignores_base_lods_geometry() {
    // Even if the base mesh carries embedded LOD geometry, reference mode
    // emits only the explicit reference levels -- never any geometry.
    let mut mesh = sample_mesh();
    mesh.lods = vec![LodLevel {
        mesh: sample_mesh(),
        screen_threshold: 0.9,
        source_vertices: vec![0, 1, 2],
    }];

    let thresholds = [0.4_f32, 0.15];
    let levels: Vec<LodLevel> = thresholds
        .iter()
        .map(|&screen_threshold| LodLevel {
            mesh: sample_mesh(),
            screen_threshold,
            source_vertices: Vec::new(),
        })
        .collect();
    let bytes = encode_mesh_with_lod_refs(&mesh, &levels).unwrap();

    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");

    // Reference table reflects `levels`, not the base's embedded LODs.
    assert_eq!(loaded.lods.len(), thresholds.len());
    let got_thresholds: Vec<f32> = loaded.lods.iter().map(|l| l.screen_threshold).collect();
    assert_eq!(got_thresholds, thresholds);
    for level in &loaded.lods {
        assert!(level.mesh.positions.is_empty() && level.mesh.indices.is_empty());
        assert!(level.source_vertices.is_empty());
    }
}

#[test]
fn mesh_loader_position_only() {
    let mesh = Mesh {
        positions: vec![[1.0, 2.0, 3.0]],
        normals: vec![[0.0, 1.0, 0.0]],
        uvs: vec![[0.5, 0.5]],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: Aabb3D::new(Vector3::new(1.0, 2.0, 3.0), Vector3::new(1.0, 2.0, 3.0)),
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    };
    let bytes = encode_mesh(&mesh).unwrap();
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");
    assert_eq!(loaded.positions.len(), 1);
    assert!(loaded.normals.is_empty());
    assert!(loaded.uvs.is_empty());
}

#[test]
fn mesh_loader_rejects_truncated_data() {
    let mesh = sample_mesh();
    let bytes = encode_mesh(&mesh).unwrap();
    let truncated = &bytes[..bytes.len() / 2];
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let result = loader.load(truncated, &mut ctx);
    assert!(result.is_err());
}

#[test]
fn mesh_vertex_and_index_count() {
    let mesh = sample_mesh();
    assert_eq!(mesh.vertex_count(), 3);
    assert_eq!(mesh.index_count(), 3);
}

#[test]
fn mesh_loader_extensions() {
    let loader = MeshLoader;
    assert_eq!(loader.extensions(), &["acaciadata"]);
}

#[test]
fn interleaved_data_position_only() {
    let mesh = Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        normals: vec![],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 1.0)),
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    };
    let data = mesh.interleaved_vertex_data();
    assert_eq!(data.len(), 3 * 72);
    let floats: &[f32] = bytemuck::cast_slice(&data);
    assert_eq!(&floats[0..3], &[0.0, 0.0, 0.0]);
    assert_eq!(&floats[3..6], &[0.0, -1.0, 0.0]);
    assert_eq!(&floats[6..8], &[0.0, 0.0]);
    assert_eq!(&floats[8..12], &[1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn interleaved_data_position_normal() {
    let mesh = Mesh {
        positions: vec![[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(2.0, 0.0, 0.0)),
        vertex_format: MeshVertexAttributes::PositionNormal,
        lods: Vec::new(),
    };
    let data = mesh.interleaved_vertex_data();
    assert_eq!(data.len(), 2 * 72);
    let floats: &[f32] = bytemuck::cast_slice(&data);
    assert_eq!(&floats[0..3], &[1.0, 0.0, 0.0]);
    assert_eq!(&floats[3..6], &[0.0, 0.0, 1.0]);
    assert_eq!(&floats[6..8], &[0.0, 0.0]);
    assert_eq!(&floats[8..12], &[1.0, 1.0, 1.0, 1.0]);
    assert_eq!(&floats[21..24], &[0.0, 1.0, 0.0]);
}

#[test]
fn interleaved_data_position_normal_uv() {
    let mesh = sample_mesh();
    let data = mesh.interleaved_vertex_data();
    assert_eq!(data.len(), 3 * 72);
    let floats: &[f32] = bytemuck::cast_slice(&data);
    // First vertex: position, normal, UV0, color, and tangent.
    assert_eq!(
        &floats[0..16],
        &[
            0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        ]
    );
}

#[test]
fn interleaved_data_position_normal_uv_defaults_missing_color_to_white() {
    let mut mesh = sample_mesh();
    mesh.colors.clear();
    let data = mesh.interleaved_vertex_data();
    let floats: &[f32] = bytemuck::cast_slice(&data);
    assert_eq!(&floats[8..12], &[1.0, 1.0, 1.0, 1.0]);
}

#[cfg(feature = "render")]
#[test]
fn vertex_buffer_layout_is_canonical_for_every_authored_format() {
    let mut mesh = sample_mesh();
    for format in [
        MeshVertexAttributes::Position,
        MeshVertexAttributes::PositionNormal,
        MeshVertexAttributes::PositionNormalUV,
    ] {
        mesh.vertex_format = format;
        let layout = mesh.vertex_buffer_layout();
        assert_eq!(layout.array_stride, 72);
        assert_eq!(layout.attributes.len(), 6);
        assert_eq!(layout.attributes[0].offset, 0);
        assert_eq!(layout.attributes[1].offset, 12);
        assert_eq!(layout.attributes[2].offset, 24);
        assert_eq!(layout.attributes[3].offset, 32);
        assert_eq!(layout.attributes[3].shader_location, 3);
        assert_eq!(layout.attributes[4].offset, 48);
        assert_eq!(layout.attributes[4].shader_location, 4);
    }
}

#[test]
fn integration_load_through_server() {
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);

    let mesh = sample_mesh();
    let bytes = encode_mesh(&mesh).unwrap();
    let id = AssetId::new();
    let handle = server.load_from_bytes::<Mesh>(id, &bytes);

    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
    assert_eq!(handle.get().unwrap().vertex_count(), 3);
}

#[test]
fn the_second_uv_set_is_the_lightmap_set() {
    let mut mesh = sample_mesh();
    assert_eq!(
        crate::engine::lightmap_uvs(&mesh),
        None,
        "one UV set leaves no lightmap UVs"
    );

    let lightmap = vec![[0.25, 0.5], [0.75, 0.5], [0.25, 1.0]];
    mesh.uv_sets.push(lightmap.clone());
    assert_eq!(crate::engine::lightmap_uvs(&mesh), Some(lightmap.as_slice()));

    let decoded = MeshLoader
        .load(&encode_mesh(&mesh).unwrap(), &mut LoadContext::new(AssetId::new()))
        .unwrap();
    assert_eq!(crate::engine::lightmap_uvs(&decoded), Some(lightmap.as_slice()));

    mesh.uv_sets[1].pop();
    assert_eq!(
        crate::engine::lightmap_uvs(&mesh),
        None,
        "a set missing vertices is not used"
    );
}

#[test]
fn bounds_enclose_each_axis_without_including_the_origin() {
    let positions = [[2.0, -7.0, 4.0], [6.0, -3.0, 9.0], [3.0, -9.0, 5.0]];
    let bounds = bounds_from_positions(&positions);
    assert_eq!(bounds.min(), Vector3::new(2.0, -9.0, 4.0));
    assert_eq!(bounds.max(), Vector3::new(6.0, -3.0, 9.0));
    assert_eq!(bounds_from_positions(&[]), Aabb3D::ZERO);
}

#[test]
fn resolved_tangents_project_authored_data_and_generate_missing_data() {
    let mut mesh = sample_mesh();
    mesh.tangents = vec![[2.0, 0.0, 1.0, -1.0]; 3];
    assert_eq!(mesh.resolved_tangents(), vec![[1.0, 0.0, 0.0, -1.0]; 3]);

    mesh.tangents.clear();
    assert_eq!(mesh.resolved_tangents(), vec![[1.0, 0.0, 0.0, 1.0]; 3]);
}
