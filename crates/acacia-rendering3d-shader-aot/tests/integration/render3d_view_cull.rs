use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{Aabb3D, AssetId, Color, ShaderBackend};
use acacia_ecs::{GlobalTransform3D, RenderLayers};
use acacia_gpu::{GpuDevice, RenderTextureFormat, RenderTextureRegistry, TextureStore};
use acacia_light3d::{ReflectionProbe, ReflectionProbeMode, ReflectionProbeUpdate};
use acacia_material::{AlphaMode, LitPlugin, MaterialStore, PbrMaterial, PbrPlugin, UnlitMaterial, UnlitPlugin};
use acacia_mesh::Mesh;
use acacia_render::{FrameTargetDescriptor, ScreenSize, camera::CameraClearMode};
use acacia_render3d::{
    Camera3D, InstanceData, InstanceRange, MaterialId, MeshFilter3D, MeshRenderer3D, Projection, RenderPlugin3D,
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
    app.add_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    app.world.register_component::<RenderLayers>("RenderLayers");

    let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
        .with_debug_readback()
        .with_usage(acacia_rhi::TextureUsages::COPY_DST)
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target);

    let cube = acacia_shader_test_support::loaded(acacia_mesh::primitives::cube_mesh());
    (app, cube)
}

fn unlit_mat(app: &mut App, r: f32, g: f32, b: f32) -> MaterialId {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        id,
        UnlitMaterial {
            base_color: Color::new(r, g, b, 1.0),
            ..Default::default()
        },
    );
    id
}

fn unlit_blend_mat(app: &mut App, r: f32, g: f32, b: f32, a: f32) -> MaterialId {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        id,
        UnlitMaterial {
            base_color: Color::new(r, g, b, a),
            alpha_mode: AlphaMode::Blend,
            ..Default::default()
        },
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
    app.world.add_component(
        entity,
        MeshFilter3D {
            mesh: mesh.clone(),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: pos,
            ..GlobalTransform3D::identity()
        },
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
        Camera3D {
            priority: 10,
            culling_mask: 1,
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            projection: Projection::Orthographic {
                left: -2.0,
                right: 2.0,
                bottom: -2.0,
                top: 2.0,
                near: 0.1,
                far: 20.0,
            },
            ..Default::default()
        },
    );
    app.world.add_component(
        main_cam,
        GlobalTransform3D {
            position: Vec3::new(100.0, 0.0, 6.0),
            rotation: Quat::from_rotation_y(std::f32::consts::PI),
            scale: Vec3::ONE,
        },
    );

    let extra_rt = app
        .world
        .resource_mut::<RenderTextureRegistry>()
        .create(SIZE, SIZE, RenderTextureFormat::Default)
        .expect("extra camera render texture");
    let extra_camera_cfg = Camera3D {
        priority: 0,
        culling_mask: (1 << 1) | (1 << 2),
        target_texture: extra_rt.to_bits(),
        clear_mode: CameraClearMode::SolidColor,
        clear_color: [0.0, 0.0, 0.0, 1.0],
        projection: Projection::Orthographic {
            left: -4.0,
            right: 4.0,
            bottom: -4.0,
            top: 4.0,
            near: 0.1,
            far: 20.0,
        },
        ..Default::default()
    };
    let extra_transform = GlobalTransform3D {
        position: Vec3::new(0.0, 0.0, 6.0),
        rotation: Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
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
    let mesh_bounds = cube.get().expect("cube mesh loaded").bounds;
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
            material: yellow,
            range: InstanceRange { first: 0, count: 2 },
            bounds: Aabb3D::new(Vec3::new(1.5, -0.5, -0.5), Vec3::new(24.5, 0.5, 0.5)),
            casts_shadows: false,
        }],
    );

    // CPU reference visibility for extra camera.
    let extra_frustum = extra_camera_cfg.frustum(&extra_transform);
    let cpu_visible = |pos: Vec3, layer: u32| {
        RenderLayers(1 << layer).intersects(extra_camera_cfg.culling_mask)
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
        .and_then(|rt| rt.color_texture)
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
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            exposure: acacia_render3d::ExposureSettings {
                mode: Some(acacia_render::camera::ExposureMode::Fixed),
                ev100: 0.0,
                ..Default::default()
            },
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 1.0,
                near: 0.1,
                far: 40.0,
            },
            ..Default::default()
        },
    );
    app.world.add_component(
        main_cam,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 4.0),
            rotation: Quat::from_rotation_y(std::f32::consts::PI),
            scale: Vec3::ONE,
        },
    );

    // Metallic mirror facing +Z toward the main camera at z = 0.
    let mirror_mat = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        mirror_mat,
        PbrMaterial {
            base_color: Color::WHITE,
            metallic: 1.0,
            roughness: 0.0,
            ..Default::default()
        },
    );
    let mirror = app.world.spawn();
    app.world.add_component(
        mirror,
        MeshFilter3D {
            mesh: cube.clone(),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        mirror,
        MeshRenderer3D {
            material: mirror_mat,
            ..Default::default()
        },
    );
    app.world.add_component(
        mirror,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(4.0, 4.0, 0.2),
        },
    );
    app.world.add_component(mirror, RenderLayers(1 << 0));

    // Realtime probe capturing only layer 1 around the mirror.
    let probe = app.world.spawn();
    app.world.add_component(
        probe,
        ReflectionProbe {
            mode: ReflectionProbeMode::Realtime,
            update: ReflectionProbeUpdate::EveryFrame,
            time_sliced: false,
            culling_mask: 1 << 1,
            size: Vec3::splat(30.0),
            radius: 20.0,
            blend_distance: 0.0,
            box_projection: false,
            ..Default::default()
        },
    );
    app.world.add_component(
        probe,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 1.0),
            ..GlobalTransform3D::identity()
        },
    );

    // Large green emissive panel on layer 1 (admitted by probe mask) on the +Z/-X side.
    let green_emit = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        green_emit,
        PbrMaterial {
            base_color: Color::BLACK,
            emissive_color: [0.0, 1.0, 0.0],
            emissive_strength: 16.0,
            ..Default::default()
        },
    );
    let green_panel = app.world.spawn();
    app.world.add_component(
        green_panel,
        MeshFilter3D {
            mesh: cube.clone(),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        green_panel,
        MeshRenderer3D {
            material: green_emit,
            ..Default::default()
        },
    );
    app.world.add_component(
        green_panel,
        GlobalTransform3D {
            position: Vec3::new(-4.0, 0.0, 7.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(6.0, 8.0, 1.0),
        },
    );
    app.world.add_component(green_panel, RenderLayers(1 << 1));

    // Large red emissive panel on layer 0 (rejected by probe mask) on the +Z/+X side.
    let red_emit = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        red_emit,
        PbrMaterial {
            base_color: Color::BLACK,
            emissive_color: [1.0, 0.0, 0.0],
            emissive_strength: 16.0,
            ..Default::default()
        },
    );
    let red_panel = app.world.spawn();
    app.world.add_component(
        red_panel,
        MeshFilter3D {
            mesh: cube,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        red_panel,
        MeshRenderer3D {
            material: red_emit,
            ..Default::default()
        },
    );
    app.world.add_component(
        red_panel,
        GlobalTransform3D {
            position: Vec3::new(4.0, 0.0, 7.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(6.0, 8.0, 1.0),
        },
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
