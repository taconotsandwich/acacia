use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution, RenderLayerMask};
use acacia_core::{Aabb3D, AlphaMode, AssetId, Color, ShaderBackend, Vector3};
use acacia_ecs::{RenderLayers, WorldTransform3D};
use acacia_gpu::{GpuDevice, RuntimeRenderTextureRegistry, TextureFormat, TextureStore};
use acacia_light3d::{ReflectionProbe, ReflectionProbeMode, ReflectionProbeUpdate};
use acacia_material::{LitPlugin, MaterialStore, PbrMaterial, PbrPlugin, UnlitMaterial, UnlitPlugin};
use acacia_mesh::Mesh;
use acacia_render::{FrameTargetDescriptor, ScreenSize, camera::CameraClearMode};
use acacia_render3d::{
    Camera3D, CameraLens, InstanceData, InstanceRange, MaterialId, MeshRenderer, ProjectionType, RenderPlugin3D,
    StaticInstanceBatch, StaticInstanceBatches, StaticInstanceOwner, visibility::VisibilityBitset3D,
};
use acacia_shader::ShaderVariantCache;
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};

const SIZE: u32 = 96;

fn build_app(gpu: &GpuDevice) -> (App, acacia_loader::Handle<Mesh>) {
    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        backend => panic!("unsupported renderer backend: {backend:?}"),
    };
    let shaders = acacia_shader_aot::build_shader_library(
        &[
            ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
            ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
            ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
            ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
        ],
        &[backend],
    )
    .expect("shader library");

    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(Arc::new(shaders)));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(LitPlugin);
    app.add_plugin(PbrPlugin);
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<RenderLayers>("RenderLayers");

    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(acacia_rhi::TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target);

    let cube = acacia_shader_test_support::loaded(acacia_mesh::primitives::cube_mesh());
    (app, cube)
}

fn unlit_mat(app: &mut App, r: f32, g: f32, b: f32) -> MaterialId {
    let id = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(id, UnlitMaterial::default().with_base_color(Color::new(r, g, b, 1.0)));
    id
}

fn unlit_blend_mat(app: &mut App, r: f32, g: f32, b: f32, a: f32) -> MaterialId {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        id,
        UnlitMaterial::default()
            .with_base_color(Color::new(r, g, b, a))
            .with_alpha_mode(AlphaMode::Blend),
    );
    id
}

fn spawn_cube(
    app: &mut App,
    mesh: &acacia_loader::Handle<Mesh>,
    material: MaterialId,
    pos: Vec3,
    layer: u32,
) -> acacia_core::Entity {
    let entity = app.world.spawn();
    app.world
        .add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(mesh.clone()));
    app.world
        .add_component(entity, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(pos, glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    app.world.add_component(entity, RenderLayers(1 << layer));
    entity
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * SIZE + x) * 4) as usize;
    pixels[offset..offset + 4].try_into().unwrap()
}

fn check_extra_camera_gpu_cull(gpu: &GpuDevice) {
    let (mut app, cube) = build_app(gpu);

    // Main camera looks at x = 100 so all objects near x = 0 fall outside main frustum.
    let main_cam = app.world.spawn();
    app.world.add_component(
        main_cam,
        Camera3D::default()
            .with_priority(10)
            .with_culling_mask(RenderLayerMask::new(1))
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::BLACK)
            .with_projection_type(ProjectionType::Orthographic)
            .with_aspect(1.0)
            .unwrap()
            .with_orthographic_size(4.0)
            .unwrap()
            .with_lens(CameraLens::default().with_near_clip(0.1).with_far_clip(20.0))
            .unwrap(),
    );
    app.world.add_component(
        main_cam,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(100.0, 0.0, 6.0),
            Quat::from_rotation_y(std::f32::consts::PI),
            Vec3::ONE,
        ),
    );

    let extra_rt = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(SIZE, SIZE, TextureFormat::Rgba8UnormSrgb)
        .expect("extra camera render texture");
    let extra_camera_cfg = Camera3D::default()
        .with_priority(0)
        .with_culling_mask(RenderLayerMask::new((1 << 1) | (1 << 2)))
        .with_target_texture(acacia_core::engine::texture_ref_from_parts(
            acacia_core::engine::TextureRefParts::RuntimeRenderTexture(extra_rt.value()),
        ))
        .unwrap()
        .with_clear_mode(CameraClearMode::SolidColor)
        .with_clear_color(acacia_core::Color::BLACK)
        .with_projection_type(ProjectionType::Orthographic)
        .with_aspect(1.0)
        .unwrap()
        .with_orthographic_size(8.0)
        .unwrap()
        .with_lens(CameraLens::default().with_near_clip(0.1).with_far_clip(20.0))
        .unwrap();
    let extra_transform = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 0.0, 6.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );
    let extra_cam = app.world.spawn();
    app.world.add_component(extra_cam, extra_camera_cfg.clone());
    app.world.add_component(extra_cam, extra_transform);

    let green = unlit_mat(&mut app, 0.0, 1.0, 0.0);
    let red = unlit_mat(&mut app, 1.0, 0.0, 0.0);
    let blue = unlit_mat(&mut app, 0.0, 0.0, 1.0);
    let yellow = unlit_mat(&mut app, 1.0, 1.0, 0.0);
    let cyan_blend = unlit_blend_mat(&mut app, 0.0, 1.0, 1.0, 0.8);
    let magenta_blend = unlit_blend_mat(&mut app, 1.0, 0.0, 1.0, 0.8);

    // Visible in extra camera (layer 1, x = -2.0). Outside main camera frustum.
    let visible_mesh = spawn_cube(&mut app, &cube, green, Vec3::new(-2.0, 0.0, 0.0), 1);
    // Excluded by extra camera layer mask (layer 0, x = 0.0).
    let wrong_layer = spawn_cube(&mut app, &cube, red, Vec3::new(0.0, 0.0, 0.0), 0);
    // Excluded by extra camera frustum (layer 1, x = 12.0).
    let offscreen = spawn_cube(&mut app, &cube, blue, Vec3::new(12.0, 0.0, 0.0), 1);
    // Transparent cubes: layer 1 at y = +2.0 draws, layer 0 at y = -2.0 is culled.
    let visible_transparent = spawn_cube(&mut app, &cube, cyan_blend, Vec3::new(0.0, 2.0, 0.0), 1);
    let culled_transparent = spawn_cube(&mut app, &cube, magenta_blend, Vec3::new(0.0, -2.0, 0.0), 0);

    // Static batch on layer 2 with zeroed bounds, one visible (x = 2.0) and one offscreen (x = 24.0).
    let owner = StaticInstanceOwner {
        entity: app.world.spawn(),
        key: 0,
    };
    app.world.add_component(owner.entity, RenderLayers(1 << 2));
    let mesh_bounds = cube.get().expect("cube mesh loaded").bounds();
    let mesh_radius = mesh_bounds.half_extents().length();
    let static_positions = [Vec3::new(2.0, 0.0, 0.0), Vec3::new(24.0, 0.0, 0.0)];
    let static_records: Vec<InstanceData> = static_positions
        .iter()
        .map(|pos| InstanceData {
            model_matrix: Mat4::from_translation(*pos).to_cols_array_2d(),
            entity_index: owner.entity.index(),
            ..InstanceData::zeroed()
        })
        .collect();
    app.world.resource_mut::<StaticInstanceBatches>().insert(
        owner,
        static_records,
        vec![StaticInstanceBatch {
            mesh: cube.clone(),
            runtime_mesh: None,
            material: yellow,
            range: InstanceRange { first: 0, count: 2 },
            bounds: Aabb3D::new(Vector3::new(1.5, -0.5, -0.5), Vector3::new(24.5, 0.5, 0.5)),
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );

    // CPU reference visibility for extra camera.
    let extra_frustum = extra_camera_cfg.frustum(&extra_transform);
    let cpu_visible = |pos: Vec3, layer: u32| {
        RenderLayers(1 << layer).intersects(extra_camera_cfg.culling_mask().value())
            && extra_frustum.contains_sphere(pos.to_script(), mesh_radius)
    };
    assert!(cpu_visible(Vec3::new(-2.0, 0.0, 0.0), 1));
    assert!(!cpu_visible(Vec3::new(0.0, 0.0, 0.0), 0));
    assert!(!cpu_visible(Vec3::new(12.0, 0.0, 0.0), 1));
    assert!(cpu_visible(Vec3::new(0.0, 2.0, 0.0), 1));
    assert!(!cpu_visible(Vec3::new(0.0, -2.0, 0.0), 0));
    assert!(cpu_visible(static_positions[0], 2));
    assert!(!cpu_visible(static_positions[1], 2));

    app.run_frame(FrameExecution::UpdateAndRender);

    let extra_tex = app
        .world
        .resource::<RuntimeRenderTextureRegistry>()
        .get(extra_rt)
        .and_then(|rt| acacia_gpu::engine::RuntimeRenderTextureState::of(rt).color_texture)
        .expect("extra camera color texture");
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        app.world.resource::<TextureStore>().texture(extra_tex).unwrap(),
        SIZE,
        SIZE,
    ));

    let y = SIZE / 2;
    let left = pixel(&pixels, SIZE / 4, y);
    let center = pixel(&pixels, SIZE / 2, y);
    let right = pixel(&pixels, (SIZE * 3) / 4, y);
    let top = pixel(&pixels, SIZE / 2, SIZE / 4);
    let bottom = pixel(&pixels, SIZE / 2, (SIZE * 3) / 4);
    assert!(
        left[1] > 180 && left[0] < 32 && left[2] < 32,
        "visible layer-1 cube inside extra frustum must draw even when outside main camera: {left:?}"
    );
    assert!(
        center[0] < 16 && center[1] < 16 && center[2] < 16,
        "layer-0 cube must be culled by extra camera GPU culling_mask: {center:?}"
    );
    assert!(
        right[0] > 180 && right[1] > 180 && right[2] < 32,
        "in-frustum static batch instance must draw in extra camera: {right:?}"
    );
    assert!(
        top[1] > 120 && top[2] > 120 && top[0] < 32,
        "visible layer-1 transparent cube must draw in extra camera: {top:?}"
    );
    assert!(
        bottom[0] < 16 && bottom[1] < 16 && bottom[2] < 16,
        "layer-0 transparent cube must be culled by extra camera GPU culling_mask: {bottom:?}"
    );

    let main_vis = app.world.resource::<VisibilityBitset3D>();
    assert!(
        !main_vis.test(visible_mesh.index()),
        "main camera VisibilityBitset3D must not be overwritten by extra camera"
    );
    let _ = (wrong_layer, offscreen, visible_transparent, culled_transparent);
}

#[test]
fn extra_camera_gpu_culls_frustum_layers_static_and_transparent_against_cpu_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    check_extra_camera_gpu_cull(&gpu);
}

#[test]
fn extra_camera_gpu_culls_without_indirect_first_instance() {
    let Some(gpu) = super::render3d_bindings::render3d::fixture::gpu_without_first_instance(false) else {
        return;
    };
    check_extra_camera_gpu_cull(&gpu);
}

#[test]
fn probe_capture_gpu_culls_faces_and_layers_against_cpu_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (mut app, cube) = build_app(&gpu);

    let main_cam = app.world.spawn();
    app.world.add_component(
        main_cam,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::BLACK)
            .with_exposure(
                acacia_render3d::ExposureSettings::default()
                    .with_mode(Some(acacia_render::camera::ExposureMode::Fixed))
                    .with_ev100(0.0),
            )
            .unwrap()
            .with_projection_type(ProjectionType::Perspective)
            .with_aspect(1.0)
            .unwrap()
            .with_lens(
                CameraLens::default()
                    .with_field_of_view(std::f32::consts::FRAC_PI_3)
                    .with_near_clip(0.1)
                    .with_far_clip(40.0),
            )
            .unwrap(),
    );
    app.world.add_component(
        main_cam,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, 0.0, 4.0),
            Quat::from_rotation_y(std::f32::consts::PI),
            Vec3::ONE,
        ),
    );

    // Metallic mirror facing +Z toward the main camera at z = 0.
    let mirror_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        mirror_mat,
        PbrMaterial::default()
            .with_base_color(Color::WHITE)
            .with_metallic(1.0)
            .with_roughness(0.0),
    );
    let mirror = app.world.spawn();
    app.world
        .add_component(mirror, acacia_render3d::engine::mesh_filter_from_handle(cube.clone()));
    app.world
        .add_component(mirror, MeshRenderer::default().with_material(mirror_mat.into()));
    app.world.add_component(
        mirror,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, Vec3::new(4.0, 4.0, 0.2)),
    );
    app.world.add_component(mirror, RenderLayers(1 << 0));

    // Realtime probe capturing only layer 1 around the mirror.
    let probe = app.world.spawn();
    app.world.add_component(
        probe,
        ReflectionProbe::default()
            .with_mode(ReflectionProbeMode::Realtime)
            .with_update(ReflectionProbeUpdate::EveryFrame)
            .with_time_sliced(false)
            .with_culling_mask(RenderLayerMask::new(1 << 1))
            .with_size(Vector3::splat(30.0))
            .unwrap()
            .with_radius(20.0)
            .unwrap()
            .with_blend_distance(0.0)
            .unwrap()
            .with_box_projection(false),
    );
    app.world.add_component(
        probe,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 1.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    // Large green emissive panel on layer 1 (admitted by probe mask) on the +Z/-X side.
    let green_emit = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        green_emit,
        PbrMaterial::default()
            .with_base_color(Color::BLACK)
            .with_emissive_color([0.0, 1.0, 0.0])
            .with_emissive_strength(16.0),
    );
    let green_panel = app.world.spawn();
    app.world.add_component(
        green_panel,
        acacia_render3d::engine::mesh_filter_from_handle(cube.clone()),
    );
    app.world
        .add_component(green_panel, MeshRenderer::default().with_material(green_emit.into()));
    app.world.add_component(
        green_panel,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-4.0, 0.0, 7.0), Quat::IDENTITY, Vec3::new(6.0, 8.0, 1.0)),
    );
    app.world.add_component(green_panel, RenderLayers(1 << 1));

    // Large red emissive panel on layer 0 (rejected by probe mask) on the +Z/+X side.
    let red_emit = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        red_emit,
        PbrMaterial::default()
            .with_base_color(Color::BLACK)
            .with_emissive_color([1.0, 0.0, 0.0])
            .with_emissive_strength(16.0),
    );
    let red_panel = app.world.spawn();
    app.world
        .add_component(red_panel, acacia_render3d::engine::mesh_filter_from_handle(cube));
    app.world
        .add_component(red_panel, MeshRenderer::default().with_material(red_emit.into()));
    app.world.add_component(
        red_panel,
        acacia_ecs::engine::world_transform_3d(Vec3::new(4.0, 0.0, 7.0), Quat::IDENTITY, Vec3::new(6.0, 8.0, 1.0)),
    );
    app.world.add_component(red_panel, RenderLayers(1 << 0));

    // Run two frames so probe capture + prefilter complete cleanly.
    app.run_frame(FrameExecution::UpdateAndRender);
    app.run_frame(FrameExecution::UpdateAndRender);

    let target = app.world.resource::<acacia_render::FrameTarget>().clone();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        app.world.resource::<TextureStore>().texture(target.texture).unwrap(),
        SIZE,
        SIZE,
    ));

    let mut left_green = 0u32;
    let mut right_red = 0u32;
    let y = SIZE / 2;
    for x in (SIZE / 4)..(SIZE / 2 - 4) {
        let p = pixel(&pixels, x, y);
        if p[1] > p[0] + 20 && p[1] > 40 {
            left_green += 1;
        }
    }
    for x in (SIZE / 2 + 4)..((SIZE * 3) / 4) {
        let p = pixel(&pixels, x, y);
        if p[0] > p[1] + 20 && p[0] > 40 {
            right_red += 1;
        }
    }
    assert!(
        left_green > 0,
        "layer-1 green panel behind camera must appear in realtime probe reflection"
    );
    assert_eq!(
        right_red, 0,
        "layer-0 red panel must be culled by realtime probe GPU culling_mask"
    );
}

#[test]
fn gpu_shadow_cull_matches_cpu_caster_sets_per_view_and_uses_table_lod() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    shadow::check(gpu);
}

mod shadow;
