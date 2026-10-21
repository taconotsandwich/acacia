use acacia_app::{App, FrameExecution, Time};
use acacia_binary::binary_value::encode;
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_ecs::{GlobalTransform3D, RenderLayers};
use acacia_gpu::GpuDevice;
use acacia_loader::AssetServer;
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{RenderGraph, RenderPipeline};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_vfx::{
    CollisionMode, EmitParams3D, GpuParticleSystem3D, ParticleEffect, ParticleValue,
    SimulationSpace, VfxPlugin, VfxRenderPlugin,
};
use glam::Vec3;

use super::mixed_camera_jobs::bare_mixed_app_with;
use super::render2d_frame::loaded;

const DT: f32 = 0.1;
const SURFACE_Z: f32 = 5.0;

fn fixture(gpu: &GpuDevice, bounce: f32, dampen: f32) -> (App, Entity) {
    let (mut app, _, camera) = bare_mixed_app_with(
        gpu,
        false,
        &[
            ("acacia-vfx", acacia_vfx::unstable::SHADER_VARIANT_SETS),
            (
                "acacia-post/post3d",
                acacia_post::shader_registry::POST3D_VARIANT_SETS,
            ),
        ],
    );
    app.add_plugin(VfxPlugin);
    app.add_plugin(VfxRenderPlugin);
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .culling_mask = 1;
    app.world.register_component::<RenderLayers>("RenderLayers");
    assert!(
        app.world
            .resource::<acacia_shader::ShaderVariantCache>()
            .library()
            .package(&acacia_shader::VariantKey::new(
                "depth_copy",
                Default::default()
            ))
            .is_ok(),
        "the fixture bakes the depth-copy shader"
    );
    let index = app
        .world
        .resource::<RenderPipeline>()
        .feature_index("acacia::vfx_billboard")
        .unwrap();
    app.world
        .resource_mut::<RenderPipeline>()
        .insert_feature(index, Box::new(acacia_post::DepthCopyFeature));
    acacia_vfx::unstable::set_gpu_particle_readback(&mut app.world, false);

    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, PbrMaterial::default());
    app.world.register_component::<MeshFilter3D>("MeshFilter3D");
    app.world
        .register_component::<MeshRenderer3D>("MeshRenderer3D");
    let surface = app.world.spawn();
    app.world.add_component(
        surface,
        MeshFilter3D {
            mesh: loaded(cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        surface,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    app.world.add_component(
        surface,
        GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, SURFACE_Z + 0.5),
            scale: Vec3::new(10.0, 10.0, 1.0),
            ..Default::default()
        },
    );

    let mut effect = ParticleEffect::default();
    effect.lifecycle.max_particles = 8;
    effect.lifecycle.looping = true;
    effect.lifecycle.simulation_space = SimulationSpace::World;
    effect.emission.rate_over_time = ParticleValue::constant(0.0);
    effect.initial.lifetime = ParticleValue::constant(10.0);
    effect.initial.size = ParticleValue::constant(0.1);
    effect.collision.mode = CollisionMode::Depth;
    effect.collision.response = true;
    effect.collision.bounce = bounce;
    effect.collision.dampen = dampen;
    let id = AssetId::new();
    let value = acacia_binary::to_value(&effect).unwrap();
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &encode(&value));
    let emitter = app.world.spawn();
    let particles = GpuParticleSystem3D::from_ref(AssetRef::new(id));
    app.world.add_component(emitter, particles);
    // Read simulation storage without drawing the emitter into the surface.
    app.world.add_component(emitter, RenderLayers(2));
    app.world
        .add_component(emitter, GlobalTransform3D::default());
    (app, emitter)
}

fn check_response(bounce: f32, dampen: f32, expected_velocity: f32) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, emitter) = fixture(&gpu, bounce, dampen);
    for _ in 0..4 {
        app.world
            .resource_mut::<Time>()
            .advance_seconds_before_schedule(DT);
        app.run_frame(FrameExecution::UpdateAndRender);
    }
    app.world
        .get_component_mut::<GpuParticleSystem3D>(emitter)
        .unwrap()
        .emit_with(
            1,
            EmitParams3D::new()
                .with_position(Vec3::new(0.0, 0.0, SURFACE_Z - 0.2))
                .with_velocity(Vec3::new(0.0, 0.0, 3.0)),
        );
    for frame in 0..3 {
        app.world
            .resource_mut::<Time>()
            .advance_seconds_before_schedule(DT);
        app.run_frame(FrameExecution::UpdateAndRender);
        let pass_names: Vec<String> = {
            let graph = app.world.resource::<RenderGraph>();
            let compiled = graph.compile().expect("the collision frame compiles");
            acacia_render::debug::compiled_pass_names(&graph, &compiled)
                .into_iter()
                .map(str::to_owned)
                .collect()
        };
        let particles = acacia_vfx::unstable::read_gpu_particles(&app.world, emitter)
            .expect("the emitter has a GPU slot");
        assert_eq!(particles.len(), 1, "frame {frame}");
        let particle = &particles[0];
        assert!(
            (particle.velocity.z - expected_velocity).abs() < 0.01,
            "frame {frame}: expected z velocity {expected_velocity}, got {particle:?}; passes {pass_names:?}"
        );
        assert!(
            particle.position.z < SURFACE_Z,
            "frame {frame}: {particle:?}"
        );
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
