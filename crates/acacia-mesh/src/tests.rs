use super::*;
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};

fn sample_mesh() -> Mesh {
    let uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: vec![[1.0, 0.0, 0.0, 1.0]; 3],
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 2],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 1.0, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

#[test]
fn mesh_loader_round_trip() {
    let mesh = sample_mesh();
    let bytes = encode_mesh(&mesh);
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
fn mesh_loader_v1_no_lods_round_trip() {
    let mesh = sample_mesh();
    assert!(mesh.lods.is_empty());
    let bytes = encode_mesh(&mesh);
    assert_eq!(&bytes[0..4], b"ACM1");
    assert_eq!(bytes[4], LodSection::None as u8);
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");
    assert!(loaded.lods.is_empty());
    assert_eq!(loaded.positions, mesh.positions);
    assert_eq!(loaded.indices, mesh.indices);
}

#[test]
fn mesh_encoders_preallocate_exact_output_capacity() {
    let base = sample_mesh();
    let plain = encode_mesh(&base);
    assert_eq!(plain.len(), encoded_mesh_len(&base));
    assert_eq!(plain.capacity(), plain.len());

    let mut embedded_lods = base.clone();
    embedded_lods.lods = vec![LodLevel {
        mesh: sample_mesh(),
        screen_threshold: 0.4,
    }];
    let embedded = encode_mesh(&embedded_lods);
    assert_eq!(embedded.len(), encoded_mesh_len(&embedded_lods));
    assert_eq!(embedded.capacity(), embedded.len());

    let thresholds = [0.4_f32, 0.15];
    let refs = encode_mesh_with_lod_refs(&embedded_lods, &thresholds);
    assert_eq!(
        refs.len(),
        encoded_mesh_with_lod_refs_len(&embedded_lods, thresholds.len())
    );
    assert_eq!(refs.capacity(), refs.len());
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
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 1.0, 0.0],
            },
            vertex_format: VertexFormat::PositionNormalUv,
            lods: Vec::new(),
        },
        screen_threshold: 0.4,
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
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 0.0, 0.0],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        },
        screen_threshold: 0.15,
    };
    mesh.lods = vec![level0, level1];

    let bytes = encode_mesh(&mesh);
    assert_eq!(&bytes[0..4], b"ACM1");
    assert_eq!(bytes[4], LodSection::Embedded as u8);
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
    assert_eq!(
        loaded.lods[0].mesh.vertex_format,
        VertexFormat::PositionNormalUv
    );
    assert_eq!(loaded.lods[1].mesh.vertex_format, VertexFormat::Position);
    // The base body must also survive unchanged.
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
    let expected_tris: Vec<usize> = group
        .levels
        .iter()
        .map(|l| l.mesh.indices.len() / 3)
        .collect();
    let expected_thresholds: Vec<f32> = group.levels.iter().map(|l| l.screen_threshold).collect();
    mesh.lods = group.levels;

    let bytes = encode_mesh(&mesh);
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");

    let got_tris: Vec<usize> = loaded
        .lods
        .iter()
        .map(|l| l.mesh.indices.len() / 3)
        .collect();
    let got_thresholds: Vec<f32> = loaded.lods.iter().map(|l| l.screen_threshold).collect();
    assert_eq!(got_tris, expected_tris);
    assert_eq!(got_thresholds, expected_thresholds);
    for level in &loaded.lods {
        assert!(level.mesh.lods.is_empty());
    }
}

#[test]
fn mesh_loader_v1_reference_table_round_trip() {
    // ACM1 reference mode stores the base geometry plus thresholds only.
    // The decoded mesh must expose one LOD level per threshold, carry the
    // exact thresholds, embed NO LOD geometry, and preserve the base body.
    let mesh = sample_mesh();
    assert!(mesh.lods.is_empty());
    let thresholds = [0.4_f32, 0.15, 0.05];

    let bytes = encode_mesh_with_lod_refs(&mesh, &thresholds);
    assert_eq!(&bytes[0..4], b"ACM1");
    assert_eq!(bytes[4], LodSection::Reference as u8);

    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");

    // One reference-only level per threshold; geometry is NOT embedded.
    assert_eq!(loaded.lods.len(), thresholds.len());
    let got_thresholds: Vec<f32> = loaded.lods.iter().map(|l| l.screen_threshold).collect();
    assert_eq!(got_thresholds, thresholds);
    for level in &loaded.lods {
        assert!(
            level.mesh.positions.is_empty() && level.mesh.indices.is_empty(),
            "reference levels must not embed geometry"
        );
        assert!(level.mesh.lods.is_empty());
    }

    // The base body survives unchanged.
    assert_eq!(loaded.positions, mesh.positions);
    assert_eq!(loaded.normals, mesh.normals);
    assert_eq!(loaded.indices, mesh.indices);
    assert_eq!(loaded.vertex_format, mesh.vertex_format);
    assert_eq!(loaded.bounds.min, mesh.bounds.min);
    assert_eq!(loaded.bounds.max, mesh.bounds.max);
}

#[test]
fn mesh_loader_v1_empty_reference_table_round_trip() {
    let mesh = sample_mesh();
    let bytes = encode_mesh_with_lod_refs(&mesh, &[]);
    assert_eq!(&bytes[0..4], b"ACM1");
    assert_eq!(bytes[4], LodSection::Reference as u8);

    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");
    assert!(loaded.lods.is_empty());
    assert_eq!(loaded.positions, mesh.positions);
    assert_eq!(loaded.indices, mesh.indices);
}

#[test]
fn mesh_loader_v1_reference_mode_ignores_base_lods_geometry() {
    // Even if the base mesh carries embedded LOD geometry, reference mode
    // emits only the explicit reference thresholds -- never the geometry.
    let mut mesh = sample_mesh();
    mesh.lods = vec![LodLevel {
        mesh: sample_mesh(),
        screen_threshold: 0.9,
    }];

    let thresholds = [0.4_f32, 0.15];
    let bytes = encode_mesh_with_lod_refs(&mesh, &thresholds);

    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");

    // Reference table reflects `thresholds`, not the base's embedded LODs.
    assert_eq!(loaded.lods.len(), thresholds.len());
    let got_thresholds: Vec<f32> = loaded.lods.iter().map(|l| l.screen_threshold).collect();
    assert_eq!(got_thresholds, thresholds);
    for level in &loaded.lods {
        assert!(level.mesh.positions.is_empty() && level.mesh.indices.is_empty());
    }
}

#[test]
fn mesh_loader_position_only() {
    let mesh = Mesh {
        positions: vec![[1.0, 2.0, 3.0]],
        normals: vec![],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: BoundingBox {
            min: [1.0, 2.0, 3.0],
            max: [1.0, 2.0, 3.0],
        },
        vertex_format: VertexFormat::Position,
        lods: Vec::new(),
    };
    let bytes = encode_mesh(&mesh);
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("should load");
    assert_eq!(loaded.positions.len(), 1);
    assert!(loaded.normals.is_empty());
    assert!(loaded.uvs.is_empty());
}

#[test]
fn mesh_loader_rejects_corrupt_data() {
    let loader = MeshLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let result = loader.load(&[0, 1, 2], &mut ctx);
    assert!(result.is_err());

    let mut old = encode_mesh(&sample_mesh());
    old[0..4].copy_from_slice(b"ACM4");
    assert!(loader.load(&old, &mut ctx).is_err());

    let mut unknown_mode = encode_mesh(&sample_mesh());
    unknown_mode[4] = 3;
    assert!(loader.load(&unknown_mode, &mut ctx).is_err());
}

#[test]
fn mesh_loader_rejects_truncated_data() {
    let mesh = sample_mesh();
    let bytes = encode_mesh(&mesh);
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
    assert_eq!(loader.extensions(), &["mesh"]);
}

#[test]
fn interleaved_data_position_only() {
    let mesh = Mesh {
        positions: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
        normals: vec![],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1],
        bounds: BoundingBox {
            min: [1.0, 2.0, 3.0],
            max: [4.0, 5.0, 6.0],
        },
        vertex_format: VertexFormat::Position,
        lods: Vec::new(),
    };
    let data = mesh.interleaved_vertex_data();
    assert_eq!(data.len(), 2 * 12);
    let floats: &[f32] = bytemuck::cast_slice(&data);
    assert_eq!(floats, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
}

#[test]
fn interleaved_data_position_normal() {
    let mesh = Mesh {
        positions: vec![[1.0, 0.0, 0.0]],
        normals: vec![[0.0, 1.0, 0.0]],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: BoundingBox {
            min: [0.0; 3],
            max: [1.0; 3],
        },
        vertex_format: VertexFormat::PositionNormal,
        lods: Vec::new(),
    };
    let data = mesh.interleaved_vertex_data();
    assert_eq!(data.len(), 24);
    let floats: &[f32] = bytemuck::cast_slice(&data);
    assert_eq!(floats, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
}

#[test]
fn interleaved_data_position_normal_uv() {
    let mesh = sample_mesh();
    let data = mesh.interleaved_vertex_data();
    assert_eq!(data.len(), 3 * 64);
    let floats: &[f32] = bytemuck::cast_slice(&data);
    // First vertex: position, normal, UV0, color, and tangent.
    assert_eq!(
        &floats[0..16],
        &[0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0,]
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

#[test]
fn vertex_buffer_layout_position_stride() {
    let mesh = Mesh {
        positions: vec![[0.0; 3]],
        normals: vec![],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: BoundingBox {
            min: [0.0; 3],
            max: [0.0; 3],
        },
        vertex_format: VertexFormat::Position,
        lods: Vec::new(),
    };
    let layout = mesh.vertex_buffer_layout();
    assert_eq!(layout.array_stride, 12);
    assert_eq!(layout.attributes.len(), 1);
    assert_eq!(layout.attributes[0].offset, 0);
}

#[test]
fn vertex_buffer_layout_position_normal_stride() {
    let mesh = Mesh {
        positions: vec![[0.0; 3]],
        normals: vec![[0.0; 3]],
        uvs: vec![],
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: BoundingBox {
            min: [0.0; 3],
            max: [0.0; 3],
        },
        vertex_format: VertexFormat::PositionNormal,
        lods: Vec::new(),
    };
    let layout = mesh.vertex_buffer_layout();
    assert_eq!(layout.array_stride, 24);
    assert_eq!(layout.attributes.len(), 2);
    assert_eq!(layout.attributes[0].offset, 0);
    assert_eq!(layout.attributes[1].offset, 12);
}

#[test]
fn vertex_buffer_layout_position_normal_uv_stride() {
    let mesh = sample_mesh();
    let layout = mesh.vertex_buffer_layout();
    assert_eq!(layout.array_stride, 64);
    assert_eq!(layout.attributes.len(), 5);
    assert_eq!(layout.attributes[0].offset, 0);
    assert_eq!(layout.attributes[1].offset, 12);
    assert_eq!(layout.attributes[2].offset, 24);
    assert_eq!(layout.attributes[3].offset, 32);
    assert_eq!(layout.attributes[3].shader_location, 3);
    assert_eq!(layout.attributes[4].offset, 48);
    assert_eq!(layout.attributes[4].shader_location, 4);
}

#[test]
fn integration_load_through_server() {
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);

    let mesh = sample_mesh();
    let bytes = encode_mesh(&mesh);
    let id = AssetId::new();
    let handle = server.load_from_bytes::<Mesh>(id, &bytes);

    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
    assert_eq!(handle.get().unwrap().vertex_count(), 3);
}
