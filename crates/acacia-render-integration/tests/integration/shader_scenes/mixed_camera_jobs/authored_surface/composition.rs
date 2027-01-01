//! Authored surfaces among the frame's other draws: as static instances,
//! beside built-in materials, into a second output, and after warm-up.

use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_ecs::WorldTransform3D;
use acacia_ecs::engine::world_transform_3d;
use acacia_gpu::engine::RuntimeRenderTextureState;
use acacia_gpu::{GpuDevice, RuntimeRenderTextureRegistry, TextureFormat, TextureStore};
use acacia_material::MaterialStore;
use acacia_mesh::primitives::cube_mesh;
use acacia_render::AcaciaRenderer;
use acacia_render3d::{
    Camera3D, InstanceData, InstanceRange, MaterialId, MeshRenderer, StaticInstanceBatch, StaticInstanceBatches,
    StaticInstanceOwner,
};
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};

use super::super::emissive::glowing_blue;
use super::super::project_material::retarget;
use super::super::{NO_EXTRA, Pixel, SIZE, fill_green, loaded, pixel, render, unlit_blue, world_space_app};
use super::{
    Authored, DEFERRED, Drawn, FORWARD_SCENE, Scene, WITH_SPRITE, app_drawing, assert_same_frame, check_same, own_gpu,
    renderers,
};

/// Replace the box by a static instance of it, in its material.
fn instance_the_box(app: &mut App) {
    let renderers = renderers(app);
    let [(entity, material)] = renderers[..] else {
        panic!("the scene has one box, got {renderers:?}");
    };
    let transform = *app.world.get_component::<WorldTransform3D>(entity).unwrap();
    app.world.despawn(entity);
    let owner = app.world.spawn();
    let position = transform.position();
    let model = Mat4::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        position.to_glam(),
    );
    let half = transform.scale() * 0.5;
    app.world.resource_mut::<StaticInstanceBatches>().insert(
        StaticInstanceOwner { entity: owner, key: 0 },
        vec![InstanceData {
            model_matrix: model.to_cols_array_2d(),
            ..InstanceData::zeroed()
        }],
        vec![StaticInstanceBatch {
            mesh: loaded(cube_mesh()),
            runtime_mesh: None,
            material,
            range: InstanceRange { first: 0, count: 1 },
            bounds: acacia_core::Aabb3D::new(position - half, position + half),
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
}

#[test]
fn authored_surfaces_draw_the_same_as_static_instances() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pbr = Scene {
        then: instance_the_box,
        ..DEFERRED
    };
    let want = check_same(&gpu, pbr, &glowing_blue(), "PBR");
    assert!(Pixel::Bluish.matches(pixel(&want, 24)), "the PBR instance draws");
    let unlit = Scene {
        then: instance_the_box,
        ..WITH_SPRITE
    };
    let want = check_same(&gpu, unlit, &unlit_blue(), "unlit");
    assert!(Pixel::Bluish.matches(pixel(&want, 24)), "the unlit instance draws");
}

/// Add a box right of the first, over the sprite, glowing green in a built-in
/// PBR material.
fn add_builtin_box(app: &mut App) {
    let material = MaterialId(acacia_core::AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, glowing_blue().with_emissive_color([0.0, 1.0, 0.0]));
    let green_box = app.world.spawn();
    app.world.add_component(
        green_box,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(green_box, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        green_box,
        world_transform_3d(Vec3::new(16.0, 0.0, 10.0), Quat::IDENTITY, Vec3::new(32.0, 32.0, 1.0)),
    );
}

#[test]
fn authored_and_builtin_surfaces_draw_together_in_one_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (name, scene) in [("deferred", DEFERRED), ("forward", FORWARD_SCENE)] {
        let mixed = Scene {
            then: add_builtin_box,
            ..scene
        };
        let want = check_same(&gpu, mixed, &glowing_blue(), name);
        let want_pixels = [Pixel::Reddish, Pixel::Bluish, Pixel::Greenish];
        for (x, expected) in [8, 24, 40].into_iter().zip(want_pixels) {
            assert!(expected.matches(pixel(&want, x)), "{name} at {x}");
        }
    }
}

/// The frames the game view and a second output, a render texture its own
/// Camera3D draws first, show of the app of [`app_drawing`].
fn outputs<M: Authored>(gpu: &GpuDevice, material: &M, drawn: Drawn) -> [Vec<u8>; 2] {
    let (mut app, target, primary) = app_drawing(gpu, DEFERRED, material, drawn);
    let mut camera = app.world.get_component::<Camera3D>(primary).unwrap().clone();
    let transform = *app.world.get_component::<WorldTransform3D>(primary).unwrap();
    app.world
        .get_component_mut::<Camera3D>(primary)
        .unwrap()
        .set_priority(20);
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let render_texture = runtime_render_textures
        .create_with_gpu(
            SIZE,
            SIZE,
            TextureFormat::Rgba8UnormSrgb,
            gpu,
            &mut app.world.resource_mut::<TextureStore>(),
        )
        .unwrap();
    let texture = RuntimeRenderTextureState::of(runtime_render_textures.get(render_texture).unwrap())
        .color_texture
        .unwrap();
    app.world.insert_resource(runtime_render_textures);
    camera.set_priority(0);
    camera
        .set_target_texture(acacia_core::engine::texture_ref_from_parts(
            acacia_core::engine::TextureRefParts::RuntimeRenderTexture(render_texture.value()),
        ))
        .unwrap();
    let secondary = app.world.spawn();
    app.world.add_component(secondary, camera);
    app.world.add_component(secondary, transform);
    fill_green(&app, &target, gpu);
    let game_view = render(&mut app, &target, gpu);
    let textures = app.world.resource::<TextureStore>();
    let second = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(texture).unwrap(),
        SIZE,
        SIZE,
    ));
    [game_view, second]
}

#[test]
fn authored_surfaces_draw_the_same_into_every_output() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = outputs(&gpu, &glowing_blue(), Drawn::Builtin);
    let got = outputs(&gpu, &glowing_blue(), Drawn::Authored);
    for (output, (got, want)) in ["game view", "render texture"].into_iter().zip(got.iter().zip(&want)) {
        assert!(Pixel::Bluish.matches(pixel(want, 24)), "{output}");
        assert_same_frame(got, want, output);
    }
}

/// Warm-up prepares the pipelines of an authored material loaded before any
/// entity uses it, so its first draw neither builds nor waits for one. On a
/// device of its own, so no other test's pipelines count.
#[test]
fn warming_a_scene_prepares_the_authored_surfaces_it_has_loaded() {
    for warm in [true, false] {
        let Some(gpu) = own_gpu() else {
            return;
        };
        let (mut app, target, _, _) = world_space_app(&gpu, 1, glowing_blue(), NO_EXTRA);
        app.world
            .resource_mut::<AcaciaRenderer>()
            .set_feature_enabled("acacia::world_sprites", false);
        let authored = glowing_blue().load(&mut app);
        if warm {
            acacia_material::warm_scene(&mut app.world).unwrap();
        }
        render(&mut app, &target, &gpu);
        fill_green(&app, &target, &gpu);
        let want = render(&mut app, &target, &gpu);
        let before = gpu.pipeline_cache().statistics();
        retarget(&mut app, authored);
        fill_green(&app, &target, &gpu);
        let got = render(&mut app, &target, &gpu);
        let after = gpu.pipeline_cache().statistics();
        assert_same_frame(&got, &want, &format!("warm={warm}"));
        if warm {
            assert_eq!(
                (after.render_builds, after.draw_misses),
                (before.render_builds, before.draw_misses),
                "the authored material's first draw uses the pipelines warm-up built"
            );
        } else {
            assert!(
                after.render_builds > before.render_builds,
                "unwarmed, the authored material's first draw builds its pipelines"
            );
        }
    }
}
