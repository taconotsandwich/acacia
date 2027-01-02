use acacia_core::engine::ToScript;
use acacia_core::{Color, Vector2};

use super::*;
use glam::Vec3;

#[test]
fn a_camera3d_output_does_not_build_the_camera2d_lighting_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for camera2d_first in [false, true] {
        let (mut app, target, camera3d) = bare_mixed_app(&gpu, true);
        look_at_z0_from_z111(&mut app, camera3d);
        spawn_white_sprite(&mut app, &gpu);
        if camera2d_first {
            let camera2d = app.world.spawn();
            app.world.add_component(
                camera2d,
                Camera2D::default()
                    .with_priority(-1)
                    .with_clear_mode(CameraClearMode::SolidColor),
            );
            app.world.add_component(camera2d, WorldTransform2D::default());
        }
        let pixels = render(&mut app, &target, &gpu);
        app.world
            .resource::<acacia_render::engine::RhiRenderGraph>()
            .compile()
            .expect("an output without 2D lighting must have no orphaned light resources");
        assert!(
            Pixel::ToneMappedWhite.matches(pixel(&pixels, 32)),
            "the Camera3D still sees its world sprite: {:?}, prior 2D {camera2d_first}",
            pixel(&pixels, 32)
        );
        let graph = app.world.resource::<acacia_render::engine::RhiRenderGraph>();
        assert!(
            !graph.has_resource("sprite_color") && !graph.has_resource("sprite_normal"),
            "unused 2D light attachments remain in a Camera3D output; 2D first: {camera2d_first}"
        );
    }
}

#[test]
fn a_lit_camera2d_overlay_keeps_the_camera3d_image_behind_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let application = || {
        let (mut app, target, camera3d) = composed_mixed_app(&gpu, true, &[], false, 1);
        app.world
            .get_component_mut::<Camera3D>(camera3d)
            .unwrap()
            .set_clear_color(acacia_core::Color::new(0.2, 0.4, 0.6, 1.0));
        (app, target)
    };
    let reference = {
        let (mut app, target) = application();
        pixel(&render(&mut app, &target, &gpu), 48)
    };
    let (mut app, target) = application();
    spawn_white_sprite(&mut app, &gpu);
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D::default()
            .with_clear_mode(CameraClearMode::DontClear)
            .with_clear_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0)),
    );
    app.world.add_component(
        camera,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(32.0, 0.0))
            .to_world(),
    );
    let light = app.world.spawn();
    app.world.add_component(light, acacia_light2d::AmbientLight::default());
    let pixels = render(&mut app, &target, &gpu);
    let got = pixel(&pixels, 48);
    assert!(
        got.iter().zip(reference).all(|(got, want)| got.abs_diff(want) <= 2),
        "got {got:?}, want the camera3d image behind the loading lit overlay {reference:?}"
    );
    assert!(
        WHITE.matches(pixel(&pixels, 16)),
        "want the lit sprite through the overlay camera, got {:?}, prepared {} sprites",
        pixel(&pixels, 16),
        app.world
            .resource::<acacia_render2d::SpritePreparedFrame>()
            .sprites
            .len()
    );
}

#[test]
fn a_camera3d_lights_its_world_sprites_with_the_projects_2d_lights() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for prior_camera2d in [false, true] {
            for point in [false, true] {
                let (mut app, target, camera3d) = composed_mixed_app(&gpu, true, &[], true, samples);
                look_at_z0_from_z111(&mut app, camera3d);
                spawn_white_sprite(&mut app, &gpu);
                if prior_camera2d {
                    let camera2d = app.world.spawn();
                    app.world.add_component(
                        camera2d,
                        Camera2D::default()
                            .with_priority(-1)
                            .with_clear_mode(CameraClearMode::SolidColor),
                    );
                    app.world.add_component(
                        camera2d,
                        acacia_ecs::Transform2D::identity()
                            .with_local_position(Vector2::splat(1000.0))
                            .to_world(),
                    );
                }
                let light = app.world.spawn();
                if point {
                    app.world.add_component(
                        light,
                        acacia_light2d::PointLight2D::default()
                            .with_color(Color::BLUE)
                            .and_then(|light| light.with_range(8.0))
                            .and_then(|light| light.with_intensity(8.0))
                            .unwrap(),
                    );
                    app.world.add_component(light, WorldTransform2D::default());
                } else {
                    app.world.add_component(
                        light,
                        acacia_light2d::AmbientLight::default().with_color(Color::RED).unwrap(),
                    );
                }
                let pixels = render(&mut app, &target, &gpu);
                let got = pixel(&pixels, 32);
                let channel = if point { 2 } else { 0 };
                assert!(
                    got[channel] > 150 && got[(channel + 1) % 3] <= 2 && got[(channel + 2) % 3] <= 2 && got[3] == 255,
                    "{samples} samples, prior 2D {prior_camera2d}, point {point}: got {got:?}, want the project 2D light on the world sprite"
                );
                if point {
                    let outside = pixel(&pixels, 24);
                    assert!(
                        outside[..3].iter().all(|value| *value <= 2),
                        "got {outside:?}, want the point light to stay local on the world sprite"
                    );
                }
            }
        }
    }
}

#[test]
fn a_camera3d_world_sprites_honour_2d_light_target_sort_layers() {
    use acacia_app::SortLayer;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_case = |targets: Vec<SortLayer>| {
        let (mut app, target, camera3d) = composed_mixed_app(&gpu, true, &[], true, 1);
        look_at_z0_from_z111(&mut app, camera3d);
        let atlas = white_atlas(&mut app, &gpu);
        let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::new(32.0, SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        ));
        for (x, layer) in [(-16.0_f32, 1_u8), (16.0_f32, 200_u8)] {
            let e = app.world.spawn();
            app.world.add_component(
                e,
                acacia_render2d::engine::sprite_renderer_from_handle(sprite.clone())
                    .with_sort_layer(SortLayer::new(layer)),
            );
            app.world.add_component(
                e,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(x, 0.0))
                    .to_world(),
            );
        }
        let light = app.world.spawn();
        app.world.add_component(
            light,
            acacia_light2d::AmbientLight::default()
                .with_color(Color::RED)
                .unwrap()
                .with_target_sort_layers(targets),
        );
        render(&mut app, &target, &gpu)
    };

    let only_1 = render_case(vec![SortLayer::new(1)]);
    assert!(
        pixel(&only_1, 24)[0] > 120 && pixel(&only_1, 24)[1] <= 2,
        "forward-lit layer-1 world sprite must be lit red: got {:?}",
        pixel(&only_1, 24)
    );
    assert!(
        pixel(&only_1, 40)[0] <= 2 && pixel(&only_1, 40)[1] <= 2,
        "forward-lit layer-200 world sprite must stay dark under layer-1 light: got {:?}",
        pixel(&only_1, 40)
    );

    let only_200 = render_case(vec![SortLayer::new(200)]);
    assert!(
        pixel(&only_200, 24)[0] <= 2 && pixel(&only_200, 24)[1] <= 2,
        "forward-lit layer-1 world sprite must stay dark under layer-200 light: got {:?}",
        pixel(&only_200, 24)
    );
    assert!(
        pixel(&only_200, 40)[0] > 120 && pixel(&only_200, 40)[1] <= 2,
        "forward-lit layer-200 world sprite must be lit red: got {:?}",
        pixel(&only_200, 40)
    );

    let all = render_case(Vec::new());
    assert!(
        pixel(&all, 24)[0] > 120 && pixel(&all, 40)[0] > 120,
        "forward-lit world sprites must both be lit when target_sort_layers is empty: left={:?}, right={:?}",
        pixel(&all, 24),
        pixel(&all, 40)
    );
}

/// Imports a pre-created texture as `"hdr"` so the forward world-sprite pass
/// (`sprite_lit.wgsl` with `FORWARD_LIGHTING`) writes directly into a readable
/// `Rgba8UnormSrgb` target without tone-map distortion.
struct ForwardHdrTarget(acacia_gpu::GpuTextureId);

impl acacia_render::AcaciaRenderFeature for ForwardHdrTarget {
    fn id(&self) -> &'static str {
        "fixture::forward_hdr_target"
    }

    fn name(&self) -> &str {
        "Forward HDR target"
    }

    fn event(&self) -> Option<acacia_render::RenderPassEvent> {
        Some(acacia_render::RenderPassEvent::BeforeRendering)
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.import_texture("hdr", self.0);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for ForwardHdrTarget {
    fn requires(&self) -> Vec<acacia_render::PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<acacia_render::PipelineSlot> {
        vec![acacia_render::PipelineSlot::Color("hdr".into())]
    }
}

fn render_deferred_2d_shadow_case<L: acacia_ecs::Component + Clone + Send + Sync + 'static>(
    gpu: &GpuDevice,
    caster_shape: &[Vec2],
    light_tf: acacia_ecs::Transform2D,
    light: &L,
) -> Vec<u8> {
    use acacia_gpu::{BindGroupStore, BufferStore};
    use acacia_rhi::TextureFormat;

    let registries: Vec<acacia_shader_groups::CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ])
        .collect();
    let mut app = super::super::render2d_frame::render2d_resources(gpu, &registries, AcaciaRenderer::new());
    app.add_plugins(DefaultPlugins);
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_light2d::LightPlugin2D);
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    let output = acacia_shader_test_support::texture(
        gpu,
        &mut app.world.resource_mut::<TextureStore>(),
        TextureFormat::Rgba8UnormSrgb,
    );
    app.add_resource(acacia_render::engine::RhiRenderGraph::new(SIZE, SIZE));
    app.add_resource(acacia_gpu::BufferPool::new());
    app.add_resource(acacia_gpu::TexturePool::new());
    app.world.insert_resource(FrameTarget::imported(
        acacia_render::FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    ));
    app.add_plugin(acacia_render2d::Camera2DJobsPlugin);
    app.add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();

    let cam = app.world.spawn();
    app.world.add_component(
        cam,
        Camera2D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::BLACK),
    );
    app.world.add_component(cam, WorldTransform2D::default());

    let atlas = super::super::render2d_frame::atlas(&mut app, gpu, [128, 128, 128, 255]);
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let bg = app.world.spawn();
    app.world
        .add_component(bg, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
    app.world.add_component(bg, WorldTransform2D::default());

    let caster = app.world.spawn();
    app.world.add_component(caster, acacia_ecs::Transform2D::identity());
    app.world.add_component(caster, WorldTransform2D::default());
    app.world.add_component(
        caster,
        acacia_light2d::ShadowCaster::default()
            .with_shape(caster_shape.to_vec().to_script())
            .unwrap(),
    );

    let light_ent = app.world.spawn();
    app.world.add_component(light_ent, light_tf);
    app.world.add_component(light_ent, light_tf.to_world());
    app.world.add_component(light_ent, light.clone());

    app.run_frame(FrameExecution::UpdateAndRender);
    app.world
        .resource::<FrameTarget>()
        .render_result()
        .expect("deferred 2D shadow frame must render");
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn render_forward_2d_shadow_case<L: acacia_ecs::Component + Clone + Send + Sync + 'static>(
    gpu: &GpuDevice,
    caster_shape: &[Vec2],
    light_tf: acacia_ecs::Transform2D,
    light: &L,
) -> Vec<u8> {
    use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat};

    let (mut app, _target, camera3d) = composed_mixed_app(gpu, true, &[], true, 1);
    app.world.resource_mut::<RenderTargetSettings>().hdr_format = TextureFormat::Rgba8UnormSrgb;

    let forward_out = app.world.resource_mut::<TextureStore>().create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        )
        .with_label("forward_2d_shadow_parity"),
    );
    let mut chain = AcaciaRenderer::new();
    chain.add_feature(Box::new(ForwardHdrTarget(forward_out)));
    chain.add_feature(Box::new(acacia_render2d::AcaciaWorldSpritesFeature::new()));
    chain.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
    chain.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
    app.world
        .resource_mut::<acacia_render::CameraRenderers>()
        .insert_kind(acacia_render::CameraSourceKind::Camera3D, chain);

    *app.world.get_component_mut::<Camera3D>(camera3d).unwrap() = Camera3D::default()
        .with_clear_mode(CameraClearMode::SolidColor)
        .with_clear_color(acacia_core::Color::BLACK)
        .with_projection_type(ProjectionType::Orthographic)
        .with_aspect(1.0)
        .unwrap()
        .with_orthographic_size(64.0)
        .unwrap();
    *app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap() =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 10.0), Quat::from_rotation_y(PI), Vec3::ONE);

    let atlas = super::super::render2d_frame::atlas(&mut app, gpu, [128, 128, 128, 255]);
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let bg = app.world.spawn();
    app.world
        .add_component(bg, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
    app.world.add_component(bg, WorldTransform2D::default());

    let caster = app.world.spawn();
    app.world.add_component(caster, acacia_ecs::Transform2D::identity());
    app.world.add_component(caster, WorldTransform2D::default());
    app.world.add_component(
        caster,
        acacia_light2d::ShadowCaster::default()
            .with_shape(caster_shape.to_vec().to_script())
            .unwrap(),
    );

    let light_ent = app.world.spawn();
    app.world.add_component(light_ent, light_tf);
    app.world.add_component(light_ent, light_tf.to_world());
    app.world.add_component(light_ent, light.clone());

    app.run_frame(FrameExecution::UpdateAndRender);
    app.world
        .resource::<FrameTarget>()
        .render_result()
        .expect("forward 2D shadow frame must render");
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(forward_out).unwrap(),
        SIZE,
        SIZE,
    ))
}

#[test]
fn forward_and_deferred_2d_point_light_shadows_match_across_strength_and_softness() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let light_pos = Vec2::new(-10.0, 0.0);
    // Top corner sits on y = 0 so the shadow boundary crosses the 0 / 2pi seam.
    let half_wall = [
        Vec2::new(-1.0, -20.0),
        Vec2::new(1.0, -20.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(-1.0, 0.0),
    ];

    for (label, strength, softness) in [
        ("strength=0.0 hard", 0.0_f32, 0.0_f32),
        ("strength=0.5 hard", 0.5_f32, 0.0_f32),
        ("strength=1.0 hard", 1.0_f32, 0.0_f32),
        ("strength=1.0 soft across 0/2pi seam", 1.0_f32, 1.0_f32),
    ] {
        let light = acacia_light2d::PointLight2D::default()
            .with_range(64.0)
            .and_then(|l| l.with_intensity(25.0))
            .and_then(|l| l.with_shadow_strength(strength))
            .and_then(|l| l.with_shadow_softness(softness))
            .unwrap();
        let light_tf = acacia_ecs::Transform2D::identity().with_local_position(light_pos.to_script());
        let deferred = render_deferred_2d_shadow_case(&gpu, &half_wall, light_tf, &light);
        let forward = render_forward_2d_shadow_case(&gpu, &half_wall, light_tf, &light);

        let mut mismatches = Vec::new();
        for y in 0..SIZE {
            for x in 0..SIZE {
                let start = ((y * SIZE + x) * 4) as usize;
                let d = &deferred[start..start + 4];
                let f = &forward[start..start + 4];
                if !d.iter().zip(f).all(|(a, b)| a.abs_diff(*b) <= 1) {
                    mismatches.push((x, y, [d[0], d[1], d[2], d[3]], [f[0], f[1], f[2], f[3]]));
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "{label}: forward (sprite_lit.wgsl) diverged from deferred (light2d.wgsl) on {} pixels; first few: {:?}",
            mismatches.len(),
            &mismatches[..mismatches.len().min(8)]
        );
    }
}

#[test]
fn forward_and_deferred_2d_spot_light_match_across_cone_edge_and_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let light_tf = acacia_ecs::Transform2D::identity()
        .with_local_position(Vector2::new(-10.0, 0.0))
        .with_local_rotation(0.2);
    let half_wall = [
        Vec2::new(-1.0, -20.0),
        Vec2::new(1.0, -20.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(-1.0, 0.0),
    ];
    let light = acacia_light2d::SpotLight2D::default()
        .with_range(64.0)
        .and_then(|l| l.with_intensity(25.0))
        .and_then(|l| l.with_inner_angle(0.25))
        .and_then(|l| l.with_outer_angle(0.65))
        .and_then(|l| l.with_shadow_strength(1.0))
        .and_then(|l| l.with_shadow_softness(0.7))
        .unwrap();

    let deferred = render_deferred_2d_shadow_case(&gpu, &half_wall, light_tf, &light);
    let forward = render_forward_2d_shadow_case(&gpu, &half_wall, light_tf, &light);

    let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let start = ((y * SIZE + x) * 4) as usize;
        buf[start..start + 4].try_into().unwrap()
    };
    assert!(
        px(&deferred, 48, 28)[0] > 60 && px(&forward, 48, 28)[0] > 60,
        "inside-cone unoccluded pixel must be lit in both paths: deferred={:?}, forward={:?}",
        px(&deferred, 48, 28),
        px(&forward, 48, 28)
    );
    assert!(
        px(&deferred, 10, 32)[0] <= 1 && px(&forward, 10, 32)[0] <= 1,
        "outside-cone pixel must stay dark in both paths: deferred={:?}, forward={:?}",
        px(&deferred, 10, 32),
        px(&forward, 10, 32)
    );

    let mut mismatches = Vec::new();
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = px(&deferred, x, y);
            let f = px(&forward, x, y);
            if !d.iter().zip(f).all(|(a, b)| a.abs_diff(b) <= 1) {
                mismatches.push((x, y, d, f));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "SpotLight2D forward (sprite_lit.wgsl) diverged from deferred (light2d.wgsl) on {} pixels; first few: {:?}",
        mismatches.len(),
        &mismatches[..mismatches.len().min(8)]
    );
}
