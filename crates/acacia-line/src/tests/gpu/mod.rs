use acacia_material::SortKey;
use glam::Vec3;

use super::*;
use crate::draw::{LineDrawCommand, LineMaterialBinding};

fn vertex(x: f32) -> RibbonVertex {
    RibbonVertex {
        position: [x, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        uv: [0.0, 0.0],
        color: [1.0; 4],
    }
}

fn command(entity: Entity, base: f32) -> LineDrawCommand {
    LineDrawCommand {
        entity,
        vertices: vec![vertex(base), vertex(base + 1.0), vertex(base + 2.0)],
        indices: vec![0, 1, 2],
        mesh_generation: 1,
        material: LineMaterialBinding::DefaultUnlitTransparent,
        sort_key: SortKey::encode(128, 0, 0, entity.index()),
        sort_distance_sq: 1.0,
    }
}

#[test]
fn ribbon_vertex_layout_matches_cpu_vertex() {
    let layout = ribbon_vertex_layout();
    assert_eq!(size_of::<RibbonVertex>(), 48);
    assert_eq!(layout.array_stride, 48);
    assert_eq!(layout.attributes.len(), 4);
    assert_eq!(layout.attributes[0].offset, 0);
    assert_eq!(layout.attributes[1].offset, 12);
    assert_eq!(layout.attributes[2].offset, 24);
    assert_eq!(layout.attributes[3].offset, 32);
}

#[test]
fn upload_rebases_indices_and_preserves_draw_order() {
    let first = Entity::new(1, 0);
    let second = Entity::new(2, 0);
    let lists = LineDrawLists {
        transparent: vec![command(first, 0.0), command(second, 10.0)],
    };

    let upload = build_gpu_upload(&lists);

    assert_eq!(upload.vertices.len(), 6);
    assert_eq!(upload.indices, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(
        upload.draws,
        vec![
            LineGpuDraw {
                entity: first,
                index_start: 0,
                index_count: 3,
            },
            LineGpuDraw {
                entity: second,
                index_start: 3,
                index_count: 3,
            },
        ]
    );
}

#[test]
fn upload_skips_commands_with_invalid_indices() {
    let entity = Entity::new(1, 0);
    let mut invalid = command(entity, 0.0);
    invalid.indices = vec![0, 3, 1];
    let lists = LineDrawLists {
        transparent: vec![invalid],
    };

    let upload = build_gpu_upload(&lists);

    assert!(upload.vertices.is_empty());
    assert!(upload.indices.is_empty());
    assert!(upload.draws.is_empty());
}

#[test]
fn uploaded_vertices_keep_their_authored_colors() {
    let authored = [0.05, 0.55, 0.65, 0.75];
    let mut draw = command(Entity::new(1, 0), 0.0);
    for vertex in &mut draw.vertices {
        vertex.color = authored;
    }
    let lists = LineDrawLists {
        transparent: vec![draw],
    };
    let expected = lists.transparent[0].vertices.clone();

    let upload = build_gpu_upload(&lists);

    let uploaded_bytes: &[u8] = bytemuck::cast_slice(&upload.vertices);
    let expected_bytes: &[u8] = bytemuck::cast_slice(&expected);
    assert_eq!(uploaded_bytes, expected_bytes);
}

#[test]
fn view_uniform_uses_camera_view_projection() {
    let camera = Camera3D::default();
    let transform = GlobalTransform3D {
        position: Vec3::new(0.0, 0.0, 5.0),
        ..Default::default()
    };

    let uniform = LineViewUniform::from_camera(&camera, &transform);
    let expected = (camera.projection_matrix() * camera.view_matrix(&transform)).to_cols_array_2d();

    assert_eq!(uniform.view_projection, expected);
}

#[test]
fn color_format_uses_hdr_format_without_a_frame_target() {
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings {
        hdr_format: acacia_gpu::api::TextureFormat::Rgba16Float,
        ..Default::default()
    });

    assert_eq!(
        line_color_format(&world, FRAME_TARGET_GRAPH_OUTPUT),
        acacia_gpu::api::TextureFormat::Rgba16Float
    );
    assert_eq!(
        line_color_format(&world, "hdr"),
        acacia_gpu::api::TextureFormat::Rgba16Float
    );
}
