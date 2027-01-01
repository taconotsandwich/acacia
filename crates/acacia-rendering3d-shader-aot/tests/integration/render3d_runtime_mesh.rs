//! End-to-end GPU pixel tests for [`RuntimeMesh`]: drawing through
//! `MeshFilter` + `MeshRef`, updating geometry in place across frames,
//! shading with smooth normals from [`MeshData::generate_normals`], and
//! releasing cleanly after drop without panics.

use acacia_core::engine::script_slice;
use acacia_core::engine::{MeshRefParts, mesh_ref_from_parts};
use acacia_core::{AssetId, AssetRef, Color, Matrix4x4, Vector3};
use acacia_light3d::DirectionalLight3D;
use acacia_material::{LitMaterial, MaterialStore, UnlitMaterial};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, DrawMeshDesc, RenderGraph, RenderGraphContext, RenderPassEvent,
};
use acacia_render3d::{MaterialId, MeshData, MeshFilter, MeshRenderer, RuntimeMeshRegistry};
use glam::{Quat, Vec2, Vec3};

use crate::scene_fixture::{Pixel, composed_mixed_app, look_orthographically, pixel, render};

fn quad_positions(x_min: f32, x_max: f32) -> [Vec3; 4] {
    [
        Vec3::new(x_min, -8.0, 0.0),
        Vec3::new(x_max, -8.0, 0.0),
        Vec3::new(x_max, 8.0, 0.0),
        Vec3::new(x_min, 8.0, 0.0),
    ]
}

const QUAD_INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];
const QUAD_UVS: [Vec2; 4] = [
    Vec2::new(0.0, 0.0),
    Vec2::new(1.0, 0.0),
    Vec2::new(1.0, 1.0),
    Vec2::new(0.0, 1.0),
];

/// Draws one mesh over the scene, which no renderer of the scene shows.
struct DrawOneMesh(DrawMeshDesc);

impl AcaciaRenderFeature for DrawOneMesh {
    fn id(&self) -> &'static str {
        "test::draw_one_mesh"
    }

    fn name(&self) -> &str {
        "Draw one mesh"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterOpaques)
    }

    fn add_passes(&self, graph: &mut RenderGraph, _: &RenderGraphContext<'_>) {
        let color = graph.camera_color().unwrap();
        graph
            .add_raster_pass("draw_one_mesh", |pass| {
                pass.write_color(color)?;
                pass.draw_mesh(self.0)
            })
            .unwrap();
    }
}

impl acacia_render::engine::NativeRenderFeature for DrawOneMesh {}

#[test]
fn a_graph_pass_draws_a_runtime_mesh_that_no_renderer_shows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], false, 1);
    look_orthographically(&mut app, camera);
    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, UnlitMaterial::default().with_base_color(Color::GREEN));
    let positions = quad_positions(-24.0, -8.0);
    let handle = app
        .world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: script_slice(&positions),
            indices: &QUAD_INDICES,
            ..Default::default()
        })
        .unwrap();
    let mesh = mesh_ref_from_parts(MeshRefParts::Runtime(handle.value()));
    app.world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(DrawOneMesh(DrawMeshDesc::new(
            mesh,
            AssetRef::new(material.0),
            Matrix4x4::IDENTITY,
        ))));

    let drawn = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Greenish.matches(pixel(&drawn, 16)),
        "got {:?}",
        pixel(&drawn, 16)
    );
    assert!(Pixel::Reddish.matches(pixel(&drawn, 48)), "got {:?}", pixel(&drawn, 48));

    assert!(app.world.resource_mut::<RuntimeMeshRegistry>().destroy(handle));
    let gone = render(&mut app, &target, &gpu);
    assert!(Pixel::Reddish.matches(pixel(&gone, 16)), "got {:?}", pixel(&gone, 16));
}

#[test]
fn runtime_mesh_draws_updates_in_place_and_stops_drawing_after_drop() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], false, 1);
    look_orthographically(&mut app, camera);

    // Unlit white material multiplies per-vertex colors directly.
    let mat_id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(mat_id, UnlitMaterial::default().with_base_color(Color::WHITE));

    // Left quad (pixel x = 8..24, center 16), colored green via vertex colors.
    let left_positions = quad_positions(-24.0, -8.0);
    let left_normals = MeshData::generate_normals(script_slice(&left_positions), &QUAD_INDICES).unwrap();
    let handle = app
        .world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: script_slice(&left_positions),
            indices: &QUAD_INDICES,
            normals: &left_normals,
            uvs: script_slice(&QUAD_UVS),
            colors: &[Color::GREEN; 4],
            tangents: &[],
        })
        .unwrap();

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        MeshFilter::default().with_mesh(mesh_ref_from_parts(MeshRefParts::Runtime(handle.value()))),
    );
    app.world
        .add_component(entity, MeshRenderer::default().with_material(mat_id));
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
    );

    let frame1 = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Greenish.matches(pixel(&frame1, 16)),
        "initial RuntimeMesh must draw green on the left, got {:?}",
        pixel(&frame1, 16)
    );
    assert!(
        Pixel::Reddish.matches(pixel(&frame1, 48)),
        "right side must stay red clear background, got {:?}",
        pixel(&frame1, 48)
    );

    // Update the same RuntimeMesh in place: move vertices right (pixel x = 40..56) and tint blue.
    let right_positions = quad_positions(8.0, 24.0);
    let right_normals = MeshData::generate_normals(script_slice(&right_positions), &QUAD_INDICES).unwrap();
    app.world
        .resource_mut::<RuntimeMeshRegistry>()
        .update(
            handle,
            &MeshData {
                positions: script_slice(&right_positions),
                indices: &QUAD_INDICES,
                normals: &right_normals,
                uvs: script_slice(&QUAD_UVS),
                colors: &[Color::BLUE; 4],
                tangents: &[],
            },
        )
        .unwrap();

    let frame2 = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Reddish.matches(pixel(&frame2, 16)),
        "after update, old left region must be clear red, got {:?}",
        pixel(&frame2, 16)
    );
    assert!(
        Pixel::Bluish.matches(pixel(&frame2, 48)),
        "after update, new right region must draw blue, got {:?}",
        pixel(&frame2, 48)
    );

    // Queue handle as dropped so PostRender releases it and its GPU buffers.
    app.world
        .resource::<RuntimeMeshRegistry>()
        .dropped_handles()
        .push(handle);
    // Run one frame to drain PostRender release, then another frame to verify stale handle draws nothing.
    let _ = render(&mut app, &target, &gpu);
    let frame_after_drop = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Reddish.matches(pixel(&frame_after_drop, 48)),
        "stale RuntimeMesh handle after drop must draw nothing, got {:?}",
        pixel(&frame_after_drop, 48)
    );
}

#[test]
fn runtime_mesh_with_generated_smooth_normals_shades_under_directional_light() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], false, 1);
    look_orthographically(&mut app, camera);

    // Shine a white directional light along -Z (facing our +Z quad) at default daylight lux.
    let light = app.world.spawn();
    app.world
        .add_component(light, DirectionalLight3D::default().with_color(Color::WHITE).unwrap());
    app.world.add_component(
        light,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, 0.0, 111.0),
            Quat::from_rotation_y(std::f32::consts::PI),
            Vec3::ONE,
        ),
    );

    let lit_mat = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(lit_mat, LitMaterial::default().with_base_color(Color::GREEN));

    let positions = quad_positions(-12.0, 12.0);
    let normals = MeshData::generate_normals(script_slice(&positions), &QUAD_INDICES).unwrap();
    let handle = app
        .world
        .resource_mut::<RuntimeMeshRegistry>()
        .create(&MeshData {
            positions: script_slice(&positions),
            indices: &QUAD_INDICES,
            normals: &normals,
            uvs: script_slice(&QUAD_UVS),
            colors: &[],
            tangents: &[],
        })
        .unwrap();

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        MeshFilter::default().with_mesh(mesh_ref_from_parts(MeshRefParts::Runtime(handle.value()))),
    );
    app.world
        .add_component(entity, MeshRenderer::default().with_material(lit_mat));
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
    );

    let pixels = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Greenish.matches(pixel(&pixels, 32)),
        "lit RuntimeMesh with generated normals must shade green, got {:?}",
        pixel(&pixels, 32)
    );
}

#[test]
fn runtime_mesh_gpu_store_uploads_reuploads_on_revision_change_and_evicts() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut registry = RuntimeMeshRegistry::new();
    let handle = registry
        .create(&MeshData {
            positions: &[
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
            indices: &[0, 1, 2],
            ..Default::default()
        })
        .unwrap();

    let mut store = acacia_render3d::MeshGpuStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();

    let first = store
        .get_or_upload_runtime(handle, &registry, &gpu, &mut buffers)
        .expect("runtime mesh uploads")
        .clone();
    assert_eq!(first.vertex_count, 3);
    assert_eq!(first.index_count, 3);
    assert_eq!(store.len(), 1);

    let cached = store
        .get_or_upload_runtime(handle, &registry, &gpu, &mut buffers)
        .expect("cached runtime mesh reuses buffers")
        .clone();
    assert_eq!(cached.vertex_buffer, first.vertex_buffer);
    assert_eq!(cached.index_buffer, first.index_buffer);

    registry
        .update(
            handle,
            &MeshData {
                positions: &[
                    Vector3::new(0.0, 0.0, 0.0),
                    Vector3::new(1.0, 0.0, 0.0),
                    Vector3::new(1.0, 1.0, 0.0),
                    Vector3::new(0.0, 1.0, 0.0),
                ],
                indices: &[0, 1, 2, 0, 2, 3],
                ..Default::default()
            },
        )
        .unwrap();
    let second = store
        .get_or_upload_runtime(handle, &registry, &gpu, &mut buffers)
        .expect("updated runtime mesh re-uploads")
        .clone();
    assert_eq!(second.vertex_count, 4);
    assert_eq!(second.index_count, 6);
    assert_ne!(second.vertex_buffer, first.vertex_buffer);
    assert!(
        buffers.get(first.vertex_buffer).is_err(),
        "old vertex buffer destroyed on revision change"
    );
    assert!(
        buffers.get(first.index_buffer).is_err(),
        "old index buffer destroyed on revision change"
    );

    assert!(registry.destroy(handle));
    assert!(
        store
            .get_or_upload_runtime(handle, &registry, &gpu, &mut buffers)
            .is_none()
    );
    let evicted = store.cleanup_stale_runtime(&std::collections::HashSet::new(), &mut buffers);
    assert_eq!(evicted, 1);
    assert!(store.is_empty());
    assert!(buffers.get(second.vertex_buffer).is_err());
}
