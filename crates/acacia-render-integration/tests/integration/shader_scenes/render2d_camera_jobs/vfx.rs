use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, AssetRef, Vector2, Vector3, Vector4};
use acacia_loader::AssetServer;
use acacia_particles2d::{CpuParticleSystem2D, GpuParticleSystem2D};
use acacia_vfx::{ParticleColor, ParticleEffect, ParticleValue};
use glam::Vec4;

fn particle_app(gpu: &GpuDevice, mixed: bool, samples: u32) -> (App, GpuTextureId) {
    let vfx = [("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS)];
    if mixed {
        let (app, target, camera3d) =
            super::super::mixed_camera_jobs::composed_mixed_app(gpu, false, &vfx, true, samples);
        let mut app = app;
        app.world.register_component::<RenderLayers>("RenderLayers");
        app.world
            .get_component_mut::<acacia_render3d::Camera3D>(camera3d)
            .unwrap()
            .set_priority(-1);
        (app, target.texture)
    } else {
        let sort: (&str, &[acacia_shader::ShaderVariantSet]) =
            ("acacia-render", &[acacia_render::shader_registry::KEYED_SORT_VARIANTS]);
        let registries: Vec<_> = super::super::render2d_frame::RENDER2D_REGISTRIES
            .iter()
            .copied()
            .chain(vfx)
            .chain([sort])
            .collect();
        let mut app =
            super::super::render2d_frame::render2d_app(gpu, &registries, acacia_render::AcaciaRenderer::new());
        app.world.register_component::<RenderLayers>("RenderLayers");
        camera_app_from(gpu, app, TextureFormat::Rgba8UnormSrgb)
    }
}

fn assert_particle_views(on_gpu: bool, in_texture: bool, samples: u32, scale: f32) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (mixed, priorities) in [(false, [0, 1]), (false, [1, 0]), (true, [0, 1]), (true, [1, 0])] {
        let (mut app, mut output) = particle_app(&gpu, mixed, samples);
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = scale;
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .sample_count = samples;
        let camera_target = if in_texture {
            let window = acacia_render::FrameTargetDescriptor::new(
                acacia_render::FrameTargetKind::Swapchain,
                "vfx_frame_format",
                SIZE,
                SIZE,
                TextureFormat::Bgra8UnormSrgb,
            )
            .with_debug_readback()
            .create(&gpu, &mut app.world.resource_mut::<TextureStore>());
            app.add_resource(window);
            let mut targets = acacia_gpu::RuntimeRenderTextureRegistry::new();
            let target = targets
                .create_with_gpu(
                    SIZE,
                    SIZE,
                    acacia_gpu::TextureFormat::Rgba8UnormSrgb,
                    &gpu,
                    &mut app.world.resource_mut::<TextureStore>(),
                )
                .unwrap();
            output = acacia_gpu::engine::RuntimeRenderTextureState::of(targets.get(target).unwrap())
                .color_texture
                .unwrap();
            app.add_resource(targets);
            acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeRenderTexture(
                target.value(),
            ))
        } else {
            acacia_core::TextureRef::nil()
        };
        app.add_resource(acacia_app::engine::TimeState::new().into_time());
        app.add_plugin(acacia_particles3d::ParticlePlugin3D);
        app.add_plugin(acacia_particles2d::ParticlePlugin2D);
        app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
        app.add_plugin(acacia_particles2d::ParticleRenderPlugin2D);
        for (index, x, color) in [
            (0, -64.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
            (1, 64.0, Vec4::new(0.0, 0.0, 1.0, 1.0)),
        ] {
            let mut view = camera(
                priorities[index as usize],
                [index as f32 * 0.5, 0.0, 0.5, 1.0],
                CameraClearMode::SolidColor,
                [0.0, 0.0, 0.0, 1.0],
            );
            view.set_culling_mask(acacia_app::RenderLayerMask::new(1 << index));
            view.set_target_texture(camera_target).unwrap();
            spawn_camera(&mut app, view, Vec2::new(x, 0.0));
            let mut effect = ParticleEffect::default();
            acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 4;
            acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
            acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(8.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).color = ParticleColor::constant(color.to_script());
            acacia_vfx::engine::effect::culling_mut(&mut effect).simulate_off_screen = false;
            *acacia_vfx::engine::effect::lod_mut(&mut effect) = Some(acacia_vfx::LodConfig::default());
            let id = AssetId::new();
            let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).unwrap()).unwrap();
            let handle = app
                .world
                .resource_mut::<AssetServer>()
                .load_from_bytes::<ParticleEffect>(id, &bytes);
            assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
            let emitter = app.world.spawn();
            if on_gpu {
                let mut system = GpuParticleSystem2D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            } else {
                let mut system = CpuParticleSystem2D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            }
            app.world.add_component(
                emitter,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(x, 0.0))
                    .to_world(),
            );
            app.world.add_component(emitter, RenderLayers(1 << index));
        }
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
            .advance_seconds_before_schedule(1.0 / 60.0);
        app.run_frame(FrameExecution::UpdateAndRender);
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(output).unwrap(),
            SIZE,
            SIZE,
        ));
        for (x, want) in [
            (16, [255, 0, 0, 255]),
            (48, [0, 0, 255, 255]),
            (4, [0, 0, 0, 255]),
            (60, [0, 0, 0, 255]),
        ] {
            let offset = ((32 * SIZE + x) * 4) as usize;
            let got = &pixels[offset..offset + 4];
            assert!(
                got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
                "mixed {mixed}, GPU particles {on_gpu}, scale {scale}, samples {samples}, column {x}: got {got:?}, want particles through their own camera {want:?}"
            );
        }
    }
}

#[test]
fn cpu_2d_particles_draw_through_each_camera_and_its_viewport() {
    assert_particle_views(false, false, 1, 1.0);
}

#[test]
fn gpu_2d_particles_draw_through_each_camera_and_its_viewport() {
    assert_particle_views(true, false, 1, 1.0);
}

#[test]
fn cpu_2d_particles_draw_into_a_texture_with_a_different_format_than_the_frame() {
    assert_particle_views(false, true, 1, 1.0);
}

#[test]
fn gpu_2d_particles_draw_into_a_texture_with_a_different_format_than_the_frame() {
    assert_particle_views(true, true, 1, 1.0);
}

fn assert_dimension_viewports(on_gpu: bool) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let vfx = [("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS)];
    let (mut app, target, camera3d) = super::super::mixed_camera_jobs::composed_mixed_app(&gpu, false, &vfx, false, 1);
    super::super::mixed_camera_jobs::look_at_z0_from_z111(&mut app, camera3d);
    app.world.register_component::<RenderLayers>("RenderLayers");
    {
        let mut camera = app
            .world
            .get_component_mut::<acacia_render3d::Camera3D>(camera3d)
            .unwrap();
        camera.set_culling_mask(acacia_app::RenderLayerMask::new(1));
        camera.set_clear_color(acacia_core::Color::BLACK);
    }
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.add_plugin(acacia_particles2d::ParticlePlugin2D);
    app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
    app.add_plugin(acacia_particles2d::ParticleRenderPlugin2D);
    let mut view = camera(0, [0.5, 0.0, 0.5, 1.0], CameraClearMode::DontClear, [0.0; 4]);
    view.set_culling_mask(acacia_app::RenderLayerMask::new(2));
    spawn_camera(&mut app, view, Vec2::new(64.0, 0.0));
    for in_2d in [false, true] {
        let mut effect = ParticleEffect::default();
        acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 4;
        acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
        acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
        acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
        acacia_vfx::engine::effect::initial_mut(&mut effect).size =
            ParticleValue::constant(if in_2d { 8.0 } else { 16.0 });
        acacia_vfx::engine::effect::initial_mut(&mut effect).color = ParticleColor::constant(if in_2d {
            Vector4::new(0.0, 0.0, 1.0, 1.0)
        } else {
            Vector4::new(1.0, 0.0, 0.0, 1.0)
        });
        let id = AssetId::new();
        let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).unwrap()).unwrap();
        let handle = app
            .world
            .resource_mut::<AssetServer>()
            .load_from_bytes::<ParticleEffect>(id, &bytes);
        assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
        let emitter = app.world.spawn();
        if in_2d {
            if on_gpu {
                let mut system = GpuParticleSystem2D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            } else {
                let mut system = CpuParticleSystem2D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            }
            app.world.add_component(
                emitter,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(64.0, 0.0))
                    .to_world(),
            );
        } else {
            if on_gpu {
                let mut system = acacia_particles3d::GpuParticleSystem3D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            } else {
                let mut system = acacia_particles3d::CpuParticleSystem3D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            }
            app.world.add_component(
                emitter,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(Vector3::new(-32.0, 0.0, 0.0))
                    .to_world(),
            );
        }
        app.world
            .add_component(emitter, RenderLayers(if in_2d { 2 } else { 1 }));
    }
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(1.0 / 60.0);
    let pixels = super::super::mixed_camera_jobs::render(&mut app, &target, &gpu);
    for (x, want) in [
        (16, [255, 0, 0, 255]),
        (48, [0, 0, 255, 255]),
        (4, [0, 0, 0, 255]),
        (60, [0, 0, 0, 255]),
    ] {
        let got = super::super::mixed_camera_jobs::pixel(&pixels, x);
        assert!(
            got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
            "GPU particles {on_gpu}, column {x}: got {got:?}, want particles through their own camera {want:?}"
        );
    }
}

#[test]
fn cpu_2d_overlay_particles_keep_their_viewport_separate_from_3d_particles() {
    assert_dimension_viewports(false);
}

#[test]
fn gpu_2d_overlay_particles_keep_their_viewport_separate_from_3d_particles() {
    assert_dimension_viewports(true);
}

fn assert_particle_order(on_gpu: bool) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = particle_app(&gpu, false, 1);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.add_plugin(acacia_particles2d::ParticlePlugin2D);
    app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
    app.add_plugin(acacia_particles2d::ParticleRenderPlugin2D);
    for (index, x) in [(0, -4.0), (1, 4.0)] {
        spawn_camera(
            &mut app,
            camera(
                index,
                [index as f32 * 0.5, 0.0, 0.5, 1.0],
                CameraClearMode::SolidColor,
                [0.0, 0.0, 0.0, 1.0],
            ),
            Vec2::new(x, 0.0),
        );
    }
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 4;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(16.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).color =
        ParticleColor::constant(Vector4::new(1.0, 1.0, 1.0, 0.5));
    acacia_vfx::engine::effect::render_mut(&mut effect).sort = acacia_vfx::SortMode::ByDistance;
    let id = AssetId::new();
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).unwrap()).unwrap();
    let handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &bytes);
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
    let mut cpu = CpuParticleSystem2D::from_ref(AssetRef::new(id));
    let mut on_device = GpuParticleSystem2D::from_ref(AssetRef::new(id));
    for (x, color) in [
        (-2.0, Vec4::new(1.0, 0.0, 0.0, 0.5)),
        (2.0, Vec4::new(0.0, 0.0, 1.0, 0.5)),
    ] {
        let params = acacia_particles2d::ParticleEmitParams2D::new()
            .with_position(Vector2::new(x, 0.0))
            .with_color(color.to_script());
        if on_gpu {
            on_device.emit_with(1, params).unwrap();
        } else {
            cpu.emit_with(1, params).unwrap();
        }
    }
    let emitter = app.world.spawn();
    if on_gpu {
        app.world.add_component(emitter, on_device);
    } else {
        app.world.add_component(emitter, cpu);
    }
    app.world.add_component(emitter, WorldTransform2D::default());
    const DT: f32 = 1.0 / 60.0;
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(DT);
    app.run_frame(FrameExecution::UpdateAndRender);
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ));
    for (x, front, back) in [(20, 0, 2), (44, 2, 0)] {
        let offset = ((32 * SIZE + x) * 4) as usize;
        let got = &pixels[offset..offset + 4];
        assert!(
            u16::from(got[front]) > u16::from(got[back]) + 20,
            "GPU particles {on_gpu}, column {x}: got {got:?}, want the nearest particle on top for this camera"
        );
    }
    let particles = if on_gpu {
        acacia_particles2d::engine::read_gpu_particles(&app.world, emitter).expect("the GPU emitter was admitted")
    } else {
        app.world
            .get_component::<CpuParticleSystem2D>(emitter)
            .unwrap()
            .particles()
            .collect()
    };
    assert_eq!(particles.len(), 2);
    assert!(
        particles.iter().all(|particle| (particle.age - DT).abs() < 0.0001),
        "preparing two camera outputs must advance particle simulation only once"
    );
}

#[test]
fn cpu_2d_particles_sort_for_each_camera_without_advancing_twice() {
    assert_particle_order(false);
}

#[test]
fn gpu_2d_particles_sort_for_each_camera_without_advancing_twice() {
    assert_particle_order(true);
}

fn assert_scaled_particle_views(on_gpu: bool) {
    for samples in [1, 4] {
        for scale in [0.5, 1.5] {
            assert_particle_views(on_gpu, false, samples, scale);
        }
    }
}

#[test]
fn cpu_2d_particles_match_each_outputs_scale_and_sample_count() {
    assert_scaled_particle_views(false);
}

#[test]
fn gpu_2d_particles_match_each_outputs_scale_and_sample_count() {
    assert_scaled_particle_views(true);
}

fn assert_first_loading_camera_particles(on_gpu: bool) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        for scale in [0.5, 1.5] {
            let (mut app, output) = particle_app(&gpu, false, samples);
            let mut settings = app.world.resource_mut::<RenderTargetSettings>();
            settings.render_scale = scale;
            settings.sample_count = samples;
            let textures = app.world.resource::<TextureStore>();
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture: textures.texture(output).unwrap(),
                    mip_level: 0,
                    origin: Default::default(),
                    aspect: acacia_rhi::TextureAspect::All,
                },
                &[0, 0, 255, 255].repeat((SIZE * SIZE) as usize),
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: Some(SIZE),
                },
                acacia_rhi::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
            )
            .unwrap();
            drop(textures);
            app.add_resource(acacia_app::engine::TimeState::new().into_time());
            app.add_plugin(acacia_particles3d::ParticlePlugin3D);
            app.add_plugin(acacia_particles2d::ParticlePlugin2D);
            app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
            app.add_plugin(acacia_particles2d::ParticleRenderPlugin2D);
            spawn_camera(
                &mut app,
                camera(0, [0.25, 0.0, 0.5, 1.0], CameraClearMode::DontClear, [0.0; 4]),
                Vec2::ZERO,
            );
            let mut effect = ParticleEffect::default();
            acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 4;
            acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(8.0);
            acacia_vfx::engine::effect::initial_mut(&mut effect).color =
                ParticleColor::constant(Vector4::new(1.0, 0.0, 0.0, 1.0));
            let id = AssetId::new();
            let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).unwrap()).unwrap();
            let handle = app
                .world
                .resource_mut::<AssetServer>()
                .load_from_bytes::<ParticleEffect>(id, &bytes);
            assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
            let emitter = app.world.spawn();
            if on_gpu {
                let mut system = GpuParticleSystem2D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            } else {
                let mut system = CpuParticleSystem2D::from_ref(AssetRef::new(id));
                system.emit(1);
                app.world.add_component(emitter, system);
            }
            app.world.add_component(emitter, WorldTransform2D::default());
            acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
                .advance_seconds_before_schedule(1.0 / 60.0);
            app.run_frame(FrameExecution::UpdateAndRender);
            let textures = app.world.resource::<TextureStore>();
            let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
                &gpu,
                textures.texture(output).unwrap(),
                SIZE,
                SIZE,
            ));
            for (x, want) in [(32, [255, 0, 0, 255]), (4, [0, 0, 255, 255]), (60, [0, 0, 255, 255])] {
                let offset = ((32 * SIZE + x) * 4) as usize;
                let got = &pixels[offset..offset + 4];
                assert!(
                    got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
                    "GPU particles {on_gpu}, scale {scale}, samples {samples}, column {x}: got {got:?}, want particles in the first loading camera over the preserved frame {want:?}"
                );
            }
        }
    }
}

#[test]
fn cpu_particles_draw_when_the_first_camera_loads_colour_without_scene_depth() {
    assert_first_loading_camera_particles(false);
}

#[test]
fn gpu_particles_draw_when_the_first_camera_loads_colour_without_scene_depth() {
    assert_first_loading_camera_particles(true);
}
