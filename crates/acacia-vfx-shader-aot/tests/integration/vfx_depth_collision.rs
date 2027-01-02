use acacia_app::{App, FrameExecution, Time};
use acacia_binary::binary_value::encode;
use acacia_core::{AssetId, AssetRef, Entity, Vector3};
use acacia_ecs::{RenderLayers, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_loader::AssetServer;
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_particles3d::{GpuParticleSystem3D, ParticleEmitParams3D};
use acacia_render::config::{AcaciaRenderFeatureConfig, add_configured_feature};
use acacia_render::{AcaciaRenderer, RenderPassEvent, engine::RhiRenderGraph};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter, MeshRenderer};
use acacia_shader_test_support::loaded;
use acacia_vfx::{CollisionMode, ParticleEffect, ParticleValue, SimulationSpace};

use crate::vfx_fixture::bare_vfx_app;

const DT: f32 = 0.1;
const SURFACE_Z: f32 = 5.0;

fn fixture(gpu: &GpuDevice, bounce: f32, dampen: f32) -> (App, Entity) {
    let (mut app, _, camera) = bare_vfx_app(gpu);
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_culling_mask(acacia_app::RenderLayerMask::new(1));
    app.world.register_component::<RenderLayers>("RenderLayers");
    assert!(
        app.world
            .resource::<acacia_shader::ShaderVariantCache>()
            .library()
            .package(&acacia_shader::VariantKey::new("depth_copy", Default::default()))
            .is_ok(),
        "the fixture bakes the depth-copy shader"
    );
    // The depth copy the collisions read, of the finished scene's depth,
    // just before the billboards draw.
    let depth_copy = AcaciaRenderFeatureConfig {
        id: "acacia::depth_copy".into(),
        enabled: true,
        settings: acacia_binary::Table::new(),
        event: Some(RenderPassEvent::AfterComposite),
        order: Some(250),
    };
    add_configured_feature(
        &mut app.world.resource_mut::<AcaciaRenderer>(),
        Box::new(acacia_post::AcaciaDepthCopyFeature),
        &depth_copy,
    )
    .expect("the entry names an event");
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    acacia_vfx::engine::set_gpu_particle_readback(&mut app.world, false);

    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, PbrMaterial::default());
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    let surface = app.world.spawn();
    app.world.add_component(
        surface,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(surface, MeshRenderer::default().with_material(material.into()));
    app.world.add_component(
        surface,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, SURFACE_Z + 0.5))
            .with_local_scale(Vector3::new(10.0, 10.0, 1.0))
            .to_world(),
    );

    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 8;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::World;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(0.1);
    acacia_vfx::engine::effect::collision_mut(&mut effect).mode = CollisionMode::Depth;
    acacia_vfx::engine::effect::collision_mut(&mut effect).response = true;
    acacia_vfx::engine::effect::collision_mut(&mut effect).bounce = bounce;
    acacia_vfx::engine::effect::collision_mut(&mut effect).dampen = dampen;
    let id = AssetId::new();
    let value = acacia_binary::to_value(&effect).unwrap();
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &encode(&value).unwrap());
    let emitter = app.world.spawn();
    let particles = GpuParticleSystem3D::from_ref(AssetRef::new(id));
    app.world.add_component(emitter, particles);
    // Read simulation storage without drawing the emitter into the surface.
    app.world.add_component(emitter, RenderLayers(2));
    app.world.add_component(emitter, WorldTransform3D::default());
    (app, emitter)
}

fn check_response(bounce: f32, dampen: f32, expected_velocity: f32) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, emitter) = fixture(&gpu, bounce, dampen);
    for _ in 0..4 {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(DT);
        app.run_frame(FrameExecution::UpdateAndRender);
    }
    app.world
        .get_component_mut::<GpuParticleSystem3D>(emitter)
        .unwrap()
        .emit_with(
            1,
            ParticleEmitParams3D::new()
                .with_position(Vector3::new(0.0, 0.0, SURFACE_Z - 0.2))
                .with_velocity(Vector3::new(0.0, 0.0, 3.0)),
        )
        .unwrap();
    for frame in 0..3 {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(DT);
        app.run_frame(FrameExecution::UpdateAndRender);
        let pass_names: Vec<String> = {
            let graph = app.world.resource::<RhiRenderGraph>();
            let compiled = graph.compile().expect("the collision frame compiles");
            acacia_render::debug::compiled_pass_names(&graph, &compiled)
                .into_iter()
                .map(str::to_owned)
                .collect()
        };
        let particles =
            acacia_particles3d::engine::read_gpu_particles(&app.world, emitter).expect("the emitter has a GPU slot");
        assert_eq!(particles.len(), 1, "frame {frame}");
        let particle = &particles[0];
        assert!(
            (particle.velocity.z - expected_velocity).abs() < 0.01,
            "frame {frame}: expected z velocity {expected_velocity}, got {particle:?}; passes {pass_names:?}"
        );
        assert!(particle.position.z < SURFACE_Z, "frame {frame}: {particle:?}");
        if frame == 0 {
            let at = |name| pass_names.iter().position(|pass| pass == name).unwrap();
            assert!(at("depth_copy") < at("vfx_particle_collision"));
            assert!(at("vfx_particle_collision") < at("vfx_billboard"));
        }
    }
}

#[test]
fn depth_surface_stops_particles_when_the_emitter_dampens_all_velocity() {
    check_response(0.0, 1.0, 0.0);
}

#[test]
fn depth_surface_bounces_particles_with_the_emitters_restitution() {
    check_response(0.5, 0.0, -1.5);
}
