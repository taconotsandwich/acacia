use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution, RenderLayerMask};
use acacia_core::{Aabb3D, AssetId, Color, ShaderBackend};
use acacia_ecs::{RenderLayers, WorldTransform3D};
use acacia_gpu::{GpuDevice, RenderTextureRegistry, TextureFormat, TextureStore};
use acacia_light3d::{ReflectionProbe, ReflectionProbeMode, ReflectionProbeUpdate};
use acacia_material::{AlphaMode, LitPlugin, MaterialStore, PbrMaterial, PbrPlugin, UnlitMaterial, UnlitPlugin};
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
        .add_component(entity, MeshRenderer::default().with_material(material));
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
            .with_clear_color([0.0, 0.0, 0.0, 1.0])
            .with_projection_type(ProjectionType::Orthographic {
                left: -2.0,
                right: 2.0,
                bottom: -2.0,
                top: 2.0,
            })
            .with_lens(CameraLens {
                near_clip: 0.1,
                far_clip: 20.0,
                ..CameraLens::default()
            }),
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
        .resource_mut::<RenderTextureRegistry>()
        .create(SIZE, SIZE, TextureFormat::Rgba8UnormSrgb)
        .expect("extra camera render texture");
    let extra_camera_cfg = Camera3D::default()
        .with_priority(0)
        .with_culling_mask(RenderLayerMask::new((1 << 1) | (1 << 2)))
        .with_target_texture(acacia_core::engine::texture_ref_from_parts(
            acacia_core::engine::TextureRefParts::Render(extra_rt.value()),
        ))
        .unwrap()
        .with_clear_mode(CameraClearMode::SolidColor)
        .with_clear_color([0.0, 0.0, 0.0, 1.0])
        .with_projection_type(ProjectionType::Orthographic {
            left: -4.0,
            right: 4.0,
            bottom: -4.0,
            top: 4.0,
        })
        .with_lens(CameraLens {
            near_clip: 0.1,
            far_clip: 20.0,
            ..CameraLens::default()
        });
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
            bounds: Aabb3D::new(Vec3::new(1.5, -0.5, -0.5), Vec3::new(24.5, 0.5, 0.5)),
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
            && extra_frustum.contains_sphere(pos, mesh_radius)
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
        .resource::<RenderTextureRegistry>()
        .get(extra_rt)
        .and_then(|rt| acacia_gpu::engine::RenderTextureState::of(rt).color_texture)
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
            .with_clear_color([0.0, 0.0, 0.0, 1.0])
            .with_exposure(acacia_render3d::ExposureSettings {
                mode: Some(acacia_render::camera::ExposureMode::Fixed),
                ev100: 0.0,
                ..Default::default()
            })
            .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
            .with_lens(CameraLens {
                field_of_view: std::f32::consts::FRAC_PI_3,
                near_clip: 0.1,
                far_clip: 40.0,
                ..CameraLens::default()
            }),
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
        .add_component(mirror, MeshRenderer::default().with_material(mirror_mat));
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
            .with_size(Vec3::splat(30.0))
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
        .add_component(green_panel, MeshRenderer::default().with_material(green_emit));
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
        .add_component(red_panel, MeshRenderer::default().with_material(red_emit));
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
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;

    use acacia_core::Frustum;
    use acacia_gpu::{BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool};
    use acacia_light3d::shadow::{LocalShadowKind, SPOT_MULTIVIEW_VIEWS, ShadowConfig, ShadowState};
    use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
    use acacia_material::shadow_feature::{AcaciaShadowFeature, ShadowDepthPipelineRes};
    use acacia_mesh::MeshVertexAttributes;
    use acacia_render::{MultiviewSupport, engine::RhiRenderGraph};
    use acacia_render3d::{DrawIndexedIndirectArgs, InstanceTable, LodIndex};

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let (mut app, shared_cube) = build_app(&gpu);
    app.world.resource_mut::<ShadowConfig>().cascade_count = 2;
    app.world.resource_mut::<ShadowConfig>().max_distance = 60.0;

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
            .with_lens(CameraLens {
                field_of_view: std::f32::consts::FRAC_PI_2,
                near_clip: 0.1,
                far_clip: 120.0,
                ..CameraLens::default()
            }),
    );
    app.world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 2.0, -10.0), Quat::IDENTITY, Vec3::ONE),
    );

    let sun = app.world.spawn();
    app.world
        .add_component(sun, DirectionalLight3D::default().with_casts_shadows(true));
    app.world.add_component(
        sun,
        acacia_ecs::engine::world_transform_3d(
            glam::Vec3::ZERO,
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_4),
            glam::Vec3::ONE,
        ),
    );

    let point = app.world.spawn();
    app.world.add_component(
        point,
        PointLight3D::default()
            .with_range(25.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        point,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-4.0, 4.0, 4.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    let spot = app.world.spawn();
    app.world.add_component(
        spot,
        SpotLight3D::default()
            .with_range(30.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        spot,
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.0, 6.0, 0.0),
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_4),
            Vec3::ONE,
        ),
    );

    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, PbrMaterial::default());

    let mut spawn_caster = |pos: Vec3, scale: f32, use_lod1: bool| -> acacia_core::Entity {
        let lod1_mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
            positions: vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0, 0.0]; 3],
            tangents: Vec::new(),
            colors: Vec::new(),
            uv_sets: Vec::new(),
            indices: vec![0, 1, 2],
            bounds: Aabb3D::new(Vec3::splat(-0.5), Vec3::splat(0.5)),
            vertex_format: MeshVertexAttributes::PositionNormalUV,
            lods: Vec::new(),
        });
        let filter = if use_lod1 {
            acacia_render3d::engine::mesh_filter_with_lod_meshes(
                acacia_render3d::engine::mesh_filter_from_handle(shared_cube.clone()),
                vec![acacia_shader_test_support::loaded(lod1_mesh)],
            )
        } else {
            acacia_render3d::engine::mesh_filter_from_handle(shared_cube.clone())
        };
        let entity = app.world.spawn();
        app.world.add_component(entity, filter);
        app.world.add_component(
            entity,
            MeshRenderer::default()
                .with_material(material)
                .with_shadow_casting_mode(acacia_core::ShadowCastingMode::On),
        );
        app.world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(pos, glam::Quat::IDENTITY, Vec3::splat(scale)),
        );
        if use_lod1 {
            app.world.add_component(entity, LodIndex(1));
        }
        entity
    };

    let in_local_and_sun = spawn_caster(Vec3::new(0.0, 0.0, 6.0), 2.0, false);
    let in_point_only = spawn_caster(Vec3::new(-6.0, 3.0, 5.0), 1.5, false);
    let far_away = spawn_caster(Vec3::new(5000.0, 5000.0, 5000.0), 1.0, false);
    let lod_caster = spawn_caster(Vec3::new(1.0, 0.0, 5.0), 1.5, true);
    let uncullable = spawn_caster(Vec3::new(-4000.0, -4000.0, -4000.0), 1.0, false);

    let static_pos = Vec3::new(-2.0, 0.0, 6.0);
    let static_owner = app.world.spawn();
    let static_model = Mat4::from_scale_rotation_translation(Vec3::splat(1.5), Quat::IDENTITY, static_pos);
    app.world.resource_mut::<StaticInstanceBatches>().insert(
        StaticInstanceOwner {
            entity: static_owner,
            key: 0,
        },
        vec![InstanceData {
            model_matrix: static_model.to_cols_array_2d(),
            entity_index: static_owner.index(),
            ..InstanceData::zeroed()
        }],
        vec![StaticInstanceBatch {
            mesh: shared_cube.clone(),
            runtime_mesh: None,
            material,
            range: InstanceRange { first: 0, count: 1 },
            bounds: Aabb3D::new(static_pos - Vec3::ONE, static_pos + Vec3::ONE),
            shadow_casting_mode: acacia_core::ShadowCastingMode::On,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );

    app.run_frame(FrameExecution::UpdateAndRender);

    // Confirm `lod_caster`'s LOD is stored in InstanceTable, mark `uncullable` with a negative radius,
    // and collect CPU reference records.
    let mut caster_records: Vec<(u32, Vec3, f32, u32)> = Vec::new();
    {
        let mut table = app.world.remove_resource::<InstanceTable>().unwrap();
        let uncullable_slot = table.slot_of(uncullable).expect("uncullable slot");
        let mut rec = *table.record(uncullable_slot);
        rec.bounds_radius = -1.0;
        table.write_range(uncullable_slot, &[rec]);
        let lod_slot = table.slot_of(lod_caster).expect("lod caster slot");
        assert_eq!(table.record(lod_slot).lod_level, 1);

        let mut uploads = app.world.remove_resource::<acacia_gpu::FrameUploadBatch>().unwrap();
        let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
        let mut bind_groups = app.world.remove_resource::<acacia_gpu::BindGroupStore>().unwrap();
        table
            .upload(&gpu, &mut buffers, &mut uploads, &mut bind_groups)
            .unwrap();
        uploads.submit(&gpu).unwrap();
        app.world.insert_resource(bind_groups);
        app.world.insert_resource(buffers);
        app.world.insert_resource(uploads);

        app.world
            .query_each::<(acacia_core::Entity, &MeshRenderer), acacia_ecs::Active, ()>(|(entity, renderer)| {
                if !acacia_core::engine::shadow_casting_mode_casts_shadows(renderer.shadow_casting_mode()) {
                    return;
                }
                if let Some(slot) = table.slot_of(entity) {
                    let rec = table.record(slot);
                    let index_count = if entity == lod_caster { 3 } else { 36 };
                    caster_records.push((
                        rec.entity_index,
                        Vec3::from(rec.bounds_center),
                        rec.bounds_radius,
                        index_count,
                    ));
                }
            });
        let batches = app.world.resource::<StaticInstanceBatches>();
        for draw in batches.draws() {
            if !acacia_core::engine::shadow_casting_mode_casts_shadows(draw.batch.shadow_casting_mode) {
                continue;
            }
            for slot in draw.instances().first..draw.instances().end() {
                let rec = table.record(slot);
                caster_records.push((rec.entity_index, Vec3::from(rec.bounds_center), rec.bounds_radius, 36));
            }
        }
        drop(batches);
        app.world.insert_resource(table);
    }

    assert!(caster_records.iter().any(|&(idx, ..)| idx == in_local_and_sun.index()));
    assert!(caster_records.iter().any(|&(idx, ..)| idx == in_point_only.index()));
    assert!(caster_records.iter().any(|&(idx, ..)| idx == far_away.index()));
    assert!(
        caster_records
            .iter()
            .any(|&(idx, .., ic)| idx == lod_caster.index() && ic == 3)
    );
    assert!(caster_records.iter().any(|&(idx, ..)| idx == static_owner.index()));
    assert!(
        caster_records
            .iter()
            .any(|&(idx, _, r, _)| idx == uncullable.index() && r < 0.0)
    );

    let cascade_vps: Vec<Mat4> = app
        .world
        .resource::<ShadowState>()
        .cascades
        .iter()
        .map(|c| c.view_proj)
        .collect();
    assert_eq!(cascade_vps.len(), 2);

    let batch_totals: BTreeSet<u32> = caster_records.iter().map(|&(_, _, _, ic)| ic).collect();
    let cpu_expected_for_views = |views: &[Mat4]| -> BTreeMap<u32, BTreeSet<u32>> {
        let frusta: Vec<Frustum> = views.iter().copied().map(Frustum::from_view_proj).collect();
        let mut by_index_count: BTreeMap<u32, BTreeSet<u32>> =
            batch_totals.iter().map(|&ic| (ic, BTreeSet::new())).collect();
        for &(entity_index, center, radius, index_count) in &caster_records {
            let visible = radius <= 0.0 || frusta.iter().any(|f| f.contains_sphere(center, radius));
            if visible {
                by_index_count.get_mut(&index_count).unwrap().insert(entity_index);
            }
        }
        by_index_count
    };

    let supports_first_instance = acacia_render3d::supports_indirect_first_instance(&gpu);
    let min_align = gpu.limits().min_storage_buffer_offset_alignment.max(1);
    let instance_stride = std::mem::size_of::<InstanceData>() as u32;
    let slice_align = if supports_first_instance {
        1
    } else {
        let mut a = min_align;
        let mut b = instance_stride;
        while b != 0 {
            let r = a % b;
            a = b;
            b = r;
        }
        (min_align / a) as usize
    };

    type CapturedShadowCull = (String, Vec<Mat4>, acacia_gpu::api::Buffer, acacia_gpu::api::Buffer);
    let verify_cull_keys = |app: &mut App, frame_scoped: bool, keys_and_views: Vec<(String, Vec<Mat4>)>| {
        let captured: Arc<Mutex<Vec<CapturedShadowCull>>> = Arc::default();
        let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
        let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
        let mut graph = if frame_scoped {
            RhiRenderGraph::frame_scoped(128, 128)
        } else {
            RhiRenderGraph::new(128, 128)
        };
        if frame_scoped {
            acacia_render::engine::run_feature_frame_passes(&AcaciaShadowFeature, &mut graph, &app.world);
        } else {
            acacia_render::engine::run_feature_passes(&AcaciaShadowFeature, &mut graph, &app.world);
            let has_cascades = graph.has_resource("shadow_cascades");
            graph.add_pass("observe_shadow_outputs", move |builder| {
                builder.read("shadow_atlas");
                if has_cascades {
                    builder.read("shadow_cascades");
                }
                builder.write_color("observed_shadows", acacia_rhi::TextureFormat::Rgba8Unorm);
            });
            graph.set_output("observed_shadows");
        }

        let captured_ref = Arc::clone(&captured);
        let keys_clone = keys_and_views.clone();
        graph.add_compute_pass("readback_shadow_cull", move |b| {
            let key_ids: Vec<_> = keys_clone
                .iter()
                .map(|(key, views)| {
                    let ind_id = b.read_buffer(&format!("shadow_cull_indirect_{key}"));
                    let inst_id = b.read_buffer(&format!("shadow_cull_instances_{key}"));
                    (key.clone(), views.clone(), ind_id, inst_id)
                })
                .collect();
            b.keep();
            b.set_compute_execute_with_world(move |_ctx, _world, res| {
                let mut out = captured_ref.lock().unwrap();
                for (key, views, ind_id, inst_id) in key_ids {
                    let ind_buf = res
                        .buffers
                        .get(res.allocations.buffer_handle(ind_id).unwrap())
                        .unwrap()
                        .clone();
                    let inst_buf = res
                        .buffers
                        .get(res.allocations.buffer_handle(inst_id).unwrap())
                        .unwrap()
                        .clone();
                    out.push((key, views, ind_buf, inst_buf));
                }
            });
        });

        graph
            .execute_with_world(
                &gpu,
                &mut TexturePool::new(),
                &mut BufferPool::new(),
                &mut textures,
                &mut buffers,
                &app.world.resource::<PipelineCache>(),
                &app.world.resource::<acacia_gpu::BindGroupStore>(),
                &app.world.resource::<SamplerCache>(),
                &app.world,
            )
            .expect("execute shadow cull graph");
        app.world.insert_resource(textures);
        app.world.insert_resource(buffers);

        let items = captured.lock().unwrap();
        assert_eq!(items.len(), keys_and_views.len());
        for (key, views, ind_buf, inst_buf) in items.iter() {
            let ind_bytes = pollster::block_on(gpu.read_buffer(ind_buf, 0..ind_buf.size(), None)).unwrap();
            let inst_bytes = pollster::block_on(gpu.read_buffer(inst_buf, 0..inst_buf.size(), None)).unwrap();
            let args: &[DrawIndexedIndirectArgs] = bytemuck::cast_slice(&ind_bytes);
            let compacted: &[InstanceData] = bytemuck::cast_slice(&inst_bytes);
            let expected = cpu_expected_for_views(views);
            assert!(!args.is_empty(), "{key}: indirect batch count");

            let mut gpu_by_index_count: BTreeMap<u32, BTreeSet<u32>> =
                batch_totals.iter().map(|&ic| (ic, BTreeSet::new())).collect();
            for (batch_idx, arg) in args.iter().enumerate() {
                let start = if supports_first_instance {
                    arg.first_instance as usize
                } else {
                    batch_idx * slice_align
                };
                let count = arg.instance_count as usize;
                let entities: BTreeSet<u32> = compacted[start..start + count]
                    .iter()
                    .map(|inst| inst.entity_index)
                    .collect();
                assert_eq!(entities.len(), count, "{key}: duplicate entity in compacted slice");
                gpu_by_index_count.entry(arg.index_count).or_default().extend(entities);
            }
            assert_eq!(
                gpu_by_index_count, expected,
                "{key}: GPU culled caster sets != CPU reference"
            );
            assert!(!gpu_by_index_count.values().any(|s| s.contains(&far_away.index())));
            assert!(gpu_by_index_count[&36].contains(&uncullable.index()));
        }
    };

    app.world.insert_resource(MultiviewSupport(0));
    verify_cull_keys(
        &mut app,
        false,
        vec![
            ("atlas_0".to_string(), vec![cascade_vps[0]]),
            ("atlas_1".to_string(), vec![cascade_vps[1]]),
        ],
    );

    if gpu.supports_multiview() && gpu.max_multiview_view_count() >= 2 {
        app.world.insert_resource(MultiviewSupport(2));
        verify_cull_keys(&mut app, false, vec![("cascades".to_string(), cascade_vps)]);
    }

    let (has_point_mv, has_spot_mv) = {
        let pipe = app.world.resource::<ShadowDepthPipelineRes>();
        (pipe.point_cube_pipeline.is_some(), pipe.spot_pipeline.is_some())
    };
    let local_shadows = app.world.resource::<ShadowState>().local_shadows.clone();
    assert!(!local_shadows.is_empty(), "fixture must produce point and spot shadows");
    if has_point_mv && has_spot_mv {
        let point_views: Vec<Mat4> = local_shadows
            .iter()
            .filter(|s| s.kind == LocalShadowKind::PointFace && s.point_cube_index == 0)
            .map(|s| s.view_proj)
            .collect();
        let spot_views: Vec<Mat4> = local_shadows
            .iter()
            .filter(|s| s.kind == LocalShadowKind::Spot && s.spot_array_index / SPOT_MULTIVIEW_VIEWS == 0)
            .map(|s| s.view_proj)
            .collect();
        verify_cull_keys(
            &mut app,
            true,
            vec![
                ("point_cube_0".to_string(), point_views),
                ("spot_window_0".to_string(), spot_views),
            ],
        );
    }

    let (saved_point_mv, saved_spot_mv) = {
        let mut pipe = app.world.resource_mut::<ShadowDepthPipelineRes>();
        (pipe.point_cube_pipeline.take(), pipe.spot_pipeline.take())
    };
    let mut layer_keys = Vec::new();
    for s in &local_shadows {
        let key = match s.kind {
            LocalShadowKind::PointFace => format!("shadow_point_cubes_layer_{}", s.point_cube_index * 6 + s.face_index),
            LocalShadowKind::Spot | LocalShadowKind::Area => format!("shadow_spot_array_layer_{}", s.spot_array_index),
        };
        layer_keys.push((key, vec![s.view_proj]));
    }
    verify_cull_keys(&mut app, true, layer_keys);
    {
        let mut pipe = app.world.resource_mut::<ShadowDepthPipelineRes>();
        pipe.point_cube_pipeline = saved_point_mv;
        pipe.spot_pipeline = saved_spot_mv;
    }
}
