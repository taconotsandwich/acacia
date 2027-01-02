fn install_gpu(app: &mut App, gpu: &acacia_gpu::GpuDevice) {
    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::METAL => acacia_core::ShaderBackend::Metal,
        acacia_rhi::BackendId::VULKAN => acacia_core::ShaderBackend::Ash,
        acacia_rhi::BackendId::WGPU => acacia_core::ShaderBackend::Wgpu,
        backend => panic!("unsupported fixture backend: {backend:?}"),
    };
    let library = acacia_shader_aot::build_shader_library(
        &[
            ("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS),
            (
                "acacia-render",
                &[acacia_render::shader_registry::KEYED_SORT_VARIANTS][..],
            ),
        ],
        &[backend],
    )
    .unwrap();
    acacia_gpu::GpuPlugin::insert_device(app, gpu.clone());
    app.add_resource(acacia_shader::ShaderVariantCache::new(std::sync::Arc::new(library)));
}

use acacia_app::{App, FrameExecution, SortOrder, Time};
use acacia_core::{AssetId, AssetRef, Quaternion, Vector2, Vector3, Vector4};
use acacia_ecs::{IntoSystem, Phase, System, WorldTransform2D, WorldTransform3D};
use acacia_particles2d::{
    CpuParticleSystem2D, GpuParticleSystem2D, ParticleDeathEvent2D, ParticlePlugin2D, ParticleRenderPlugin2D,
};
use acacia_particles3d::{
    CpuParticleSystem3D, GpuParticleSystem3D, ParticleDeathEvent3D, ParticlePlugin3D, ParticleRenderPlugin3D,
};
use acacia_vfx::{ParticleEffect, ParticleValue, VfxBudget};

fn effect() -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(100.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 1000;
    effect
}

fn app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_plugin(ParticlePlugin3D);
    app.add_plugin(ParticlePlugin2D);
    app
}

#[test]
fn every_backend_and_dimension_counts_without_a_transform() {
    let effect = effect();
    let mut app = app();
    let mut cpu3 = CpuParticleSystem3D::default();
    cpu3.emit(2);
    cpu3.simulate_step(&effect, 0.25, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    let mut cpu2 = CpuParticleSystem2D::default();
    cpu2.emit(3);
    cpu2.simulate_step(&effect, 0.25, Vector2::ZERO, 0.0).unwrap();
    let mut gpu3 = GpuParticleSystem3D::default();
    gpu3.emit(4);
    gpu3.simulate_step(&effect, 0.25, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    let mut gpu2 = GpuParticleSystem2D::default();
    gpu2.emit(5);
    gpu2.simulate_step(&effect, 0.25, Vector2::ZERO, 0.0).unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, cpu3);
    app.world.add_component(entity, cpu2);
    app.world.add_component(entity, gpu3);
    app.world.add_component(entity, gpu2);
    app.add_resource(VfxBudget::with_global_budget(15));
    app.world.resource_mut::<VfxBudget>().begin_frame();
    macro_rules! account {
        ($component:ty) => {
            let mut system = acacia_vfx::engine::component_kit::vfx_budget_account::<$component>.into_system();
            system.initialize(&mut app.world);
            system.run(&mut app.world);
        };
    }
    account!(CpuParticleSystem3D);
    account!(GpuParticleSystem3D);
    account!(CpuParticleSystem2D);
    account!(GpuParticleSystem2D);
    assert_eq!(app.world.resource::<VfxBudget>().frame_remaining(), 1);
}

fn load_effect(app: &mut App, effect: &ParticleEffect) -> AssetId {
    let id = AssetId::new();
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(effect).unwrap()).unwrap();
    let handle = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &bytes);
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
    id
}

#[test]
fn registration_keeps_3d_before_2d_and_retained_gpu_admissions_share_the_cap() {
    for gpu_first in [false, true] {
        let mut app = app();
        let gpu = if gpu_first {
            let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
                return;
            };
            install_gpu(&mut app, &gpu);
            Some(gpu)
        } else {
            None
        };
        app.world.register_component::<WorldTransform2D>("WorldTransform2D");
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.add_resource(VfxBudget::with_global_budget(7));
        let mut effect = effect();
        acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(100.0);
        let id = load_effect(&mut app, &effect);
        let first = app.world.spawn();
        if gpu_first {
            app.world
                .add_component(first, GpuParticleSystem3D::from_ref(AssetRef::new(id)));
        } else {
            app.world
                .add_component(first, CpuParticleSystem3D::from_ref(AssetRef::new(id)));
        }
        app.world.add_component(first, WorldTransform3D::default());
        let second = app.world.spawn();
        app.world
            .add_component(second, CpuParticleSystem2D::from_ref(AssetRef::new(id)));
        app.world.add_component(second, WorldTransform2D::default());
        for frame in 0..3 {
            acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
                .advance_seconds_before_schedule(0.25);
            app.run_frame(FrameExecution::UpdateOnly);
            if gpu.is_some() {
                acacia_vfx::engine::run_gpu_particles(&mut app.world);
            }
            assert_eq!(
                app.world.resource::<VfxBudget>().frame_remaining(),
                0,
                "frame {frame}, gpu {gpu_first}"
            );
            assert_eq!(
                app.world
                    .get_component::<CpuParticleSystem2D>(second)
                    .unwrap()
                    .particle_count(),
                0
            );
            if !gpu_first {
                assert_eq!(
                    app.world
                        .get_component::<CpuParticleSystem3D>(first)
                        .unwrap()
                        .particle_count(),
                    7
                );
            }
            if frame == 0 {
                app.world.set_active(first, false);
                app.world.remove_component::<WorldTransform3D>(first);
            }
        }
    }
}

#[test]
fn each_dimension_publishes_its_own_event_type() {
    let mut app = app();
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let mut effect = effect();
    acacia_vfx::engine::effect::events_mut(&mut effect).death = true;
    let id = load_effect(&mut app, &effect);
    let entity = app.world.spawn();
    let mut planar = CpuParticleSystem2D::from_ref(AssetRef::new(id));
    planar
        .emit_with(
            1,
            acacia_particles2d::ParticleEmitParams2D::new()
                .with_position(Vector2::ONE)
                .with_velocity(Vector2::ZERO)
                .with_lifetime(0.25),
        )
        .unwrap();
    let mut spatial = CpuParticleSystem3D::from_ref(AssetRef::new(id));
    spatial
        .emit_with(
            1,
            acacia_particles3d::ParticleEmitParams3D::new()
                .with_position(Vector3::ONE)
                .with_velocity(Vector3::ZERO)
                .with_lifetime(0.5),
        )
        .unwrap();
    app.world.add_component(entity, planar);
    app.world.add_component(entity, spatial);
    app.world.add_component(entity, WorldTransform2D::default());
    app.world.add_component(entity, WorldTransform3D::default());
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.5);
    app.run_frame(FrameExecution::UpdateOnly);
    app.world.swap_events();
    let planar = app.world.read_events::<ParticleDeathEvent2D>().unwrap();
    let spatial = app.world.read_events::<ParticleDeathEvent3D>().unwrap();
    assert_eq!(planar.len(), 1);
    assert_eq!(spatial.len(), 1);
    assert_eq!(planar[0].emitter, entity);
    assert_eq!(spatial[0].emitter, entity);
    assert_eq!(planar[0].position, Vector2::ONE);
    assert_eq!(spatial[0].position, Vector3::ONE);
    assert_eq!(planar[0].lifetime, 0.25);
    assert_eq!(spatial[0].lifetime, 0.5);
}

#[test]
fn both_components_on_one_node_draw_in_the_existing_dimension_and_sort_order() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = app();
    install_gpu(&mut app, &gpu);
    app.add_plugin(acacia_render::RenderCorePlugin);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    app.add_plugin(ParticleRenderPlugin3D);
    app.add_plugin(ParticleRenderPlugin2D);
    app.add_resource(acacia_render::ScreenSize::new(64, 64));
    app.add_resource(acacia_render2d::PixelsPerUnit::new(1.0));
    app.world.register_component::<acacia_render2d::Camera2D>("Camera2D");
    app.world.register_component::<acacia_render3d::Camera3D>("Camera3D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let camera = app.world.spawn();
    app.world.add_component(camera, acacia_render2d::Camera2D::default());
    app.world.add_component(camera, acacia_render3d::Camera3D::default());
    app.world.add_component(camera, WorldTransform2D::default());
    app.world.add_component(camera, WorldTransform3D::default());
    let target = acacia_render::FrameTargetDescriptor::game_view(64, 64)
        .with_debug_readback()
        .create(&gpu, &mut app.world.resource_mut::<acacia_gpu::TextureStore>());
    app.add_resource(target.clone());
    app.add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    let mut red = effect();
    acacia_vfx::engine::effect::initial_mut(&mut red).color =
        acacia_vfx::ParticleColor::constant(Vector4::new(1.0, 0.0, 0.0, 1.0));
    acacia_vfx::engine::effect::initial_mut(&mut red).size = ParticleValue::constant(4.0);
    let mut green = effect();
    acacia_vfx::engine::effect::initial_mut(&mut green).color =
        acacia_vfx::ParticleColor::constant(Vector4::new(0.0, 1.0, 0.0, 1.0));
    acacia_vfx::engine::effect::initial_mut(&mut green).size = ParticleValue::constant(16.0);
    let red_id = load_effect(&mut app, &red);
    let green_id = load_effect(&mut app, &green);
    let entity = app.world.spawn();
    let mut cpu3 = CpuParticleSystem3D::from_ref(AssetRef::new(red_id));
    cpu3.emit_with(
        1,
        acacia_particles3d::ParticleEmitParams3D::new()
            .with_position(Vector3::new(0.0, 0.0, 5.0))
            .with_velocity(Vector3::ZERO),
    )
    .unwrap();
    cpu3.simulate_step(&red, 0.25, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    let mut cpu2 = CpuParticleSystem2D::from_ref(AssetRef::new(green_id));
    cpu2.emit_with(
        1,
        acacia_particles2d::ParticleEmitParams2D::new()
            .with_position(Vector2::ZERO)
            .with_velocity(Vector2::ZERO),
    )
    .unwrap();
    cpu2.simulate_step(&green, 0.25, Vector2::ZERO, 0.0).unwrap();
    app.world.add_component(entity, cpu3);
    app.world.add_component(entity, cpu2);
    app.world.add_component(entity, WorldTransform2D::default());
    app.world.add_component(entity, WorldTransform3D::default());
    for (order3, order2, green) in [(0, 0, true), (1, 0, false), (0, 1, true)] {
        app.world
            .get_component_mut::<CpuParticleSystem3D>(entity)
            .unwrap()
            .set_sort_order(SortOrder::new(order3));
        app.world
            .get_component_mut::<CpuParticleSystem2D>(entity)
            .unwrap()
            .set_sort_order(SortOrder::new(order2));
        app.run_frame(FrameExecution::UpdateAndRender);
        assert!(target.render_result().is_ok(), "{:?}", target.render_result());
        let textures = app.world.resource::<acacia_gpu::TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(target.texture).unwrap(),
            64,
            64,
        ));
        let pixel = &pixels[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 4];
        assert_eq!(
            pixel,
            if green { &[0, 255, 0, 255] } else { &[255, 0, 0, 255] },
            "3D order {order3}, 2D order {order2}"
        );
        assert_eq!(
            app.world
                .get_component::<CpuParticleSystem2D>(entity)
                .unwrap()
                .particle_count(),
            1
        );
        assert_eq!(
            app.world
                .get_component::<CpuParticleSystem3D>(entity)
                .unwrap()
                .particle_count(),
            1
        );
    }
}

mod downlevel_storage_buffers;
