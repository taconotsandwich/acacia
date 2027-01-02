use super::super::tests::triangle_mesh;
use super::*;
use acacia_core::Color;
use acacia_core::engine::EntityBits;
use acacia_mesh::MeshVertexAttributes;

#[test]
fn attribute_vertices_preserve_matching_attributes_and_fallback_partial_uvs() {
    let mut mesh = triangle_mesh(MeshVertexAttributes::PositionNormalUV);
    *acacia_mesh::engine::colors_mut(&mut mesh) = vec![Color::new(0.2, 0.4, 0.6, 0.8)];
    let positions = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]];

    let vertices = attribute_vertices(&mesh, &positions);
    assert_eq!(vertices.len(), 3);
    assert_eq!(vertices[0].position, positions[0]);
    assert_eq!(vertices[0].uv, [0.0, 0.0]);
    assert_eq!(vertices[0].color, [0.2, 0.4, 0.6, 0.8]);
    assert_eq!(vertices[1].uv, [1.0, 0.0]);
    assert_eq!(vertices[1].color, [1.0, 1.0, 1.0, 1.0]);

    acacia_mesh::engine::uvs_mut(&mut mesh).pop();
    let fallback = attribute_vertices(&mesh, &positions);
    assert!(fallback.iter().all(|vertex| vertex.uv == [0.0, 0.0]));
}

#[test]
fn position_stream_decisions_and_params_cover_validation_and_updates() {
    let mut mesh = triangle_mesh(MeshVertexAttributes::Position);
    let positions = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(valid_position_stream_inputs(&mesh, &positions));
    assert!(!valid_position_stream_inputs(&mesh, &positions[..2]));
    acacia_mesh::engine::positions_mut(&mut mesh).clear();
    assert!(!valid_position_stream_inputs(&mesh, &[]));

    assert!(!needs_position_stream_recreate(4, 4, true));
    assert!(needs_position_stream_recreate(3, 4, true));
    assert!(needs_position_stream_recreate(4, 4, false));

    let params = position_stream_params(3, 19);
    assert_eq!(
        params,
        SurfaceFrameParams {
            vertex_count: 3,
            vertex_words: VERTEX_WORDS,
            flags: FLAG_REGENERATE_NORMALS | FLAG_POSITION_STREAM,
            generated_start: 0,
            triangle_offset: 19,
            padding: [0; 3],
        }
    );

    assert!(position_stream_changed_bytes(&positions, false).is_none());
    assert_eq!(
        position_stream_changed_bytes(&positions, true),
        Some(bytemuck::cast_slice(&positions))
    );

    let mut store = SkinnedMeshGpuStore::new();
    let mut buffers = BufferStore::new();
    let entity = Entity::new(12, 1);
    let valid_mesh = triangle_mesh(MeshVertexAttributes::Position);
    assert!(
        store
            .accept_position_stream_inputs(entity, &valid_mesh, &positions, &mut buffers)
            .is_some()
    );
    assert!(
        store
            .accept_position_stream_inputs(entity, &valid_mesh, &[], &mut buffers)
            .is_none()
    );
    assert_eq!(store.position_stream(entity), None);
    assert_eq!(store.remove_position_stream(entity, &mut buffers), None);
    assert_eq!(store.retain_position_streams(&mut buffers, |_, _| false), 0);
}
