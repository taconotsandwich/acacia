use super::*;
use crate::parameters::{ParameterDecl, ParameterValue, ParticleParameter};
use crate::render_gpu::compute::{
    GpuEmitterId, collect_frames_and_cpu, has_vfx_render_target, needs_gpu_state, should_collect_cpu,
};
use crate::render_gpu::cpu as render_cpu;
use crate::render_gpu::cpu::CpuStaging;
use crate::render_gpu::registry::{
    GpuExecutorRegistry, is_gpu_particle_system_registered, register_gpu_particle_system,
};
use crate::render_gpu::state::{CpuRenderState, GpuDrawShape};
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;

use crate::effect::{ParticleEffect, RenderMode, SortMode, SubEmitterDesc};
use crate::test_support::components::TestCpuSystem;
use crate::test_support::logged;
use acacia_core::AssetRef;

pub(crate) fn compiled_with(mode: RenderMode, sort: SortMode) -> Arc<CompiledEffect> {
    let mut effect = ParticleEffect::default();
    effect.render.mode = mode;
    effect.render.sort = sort;
    Arc::new(CompiledEffect::compile(&effect))
}

pub(crate) fn gpu_particle(x: f32) -> GpuParticle {
    GpuParticle {
        position: [x, 0.0, 0.0],
        age: 0.25,
        velocity: [1.0, 0.0, 0.0],
        lifetime: 2.0,
        color: [1.0, 1.0, 1.0, 1.0],
        start_color: [1.0, 1.0, 1.0, 1.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        start_rotation: [0.0, 0.0, 0.0, 1.0],
        angular_velocity: [0.0; 3],
        size: 1.0,
        custom_data: [0.0; 4],
        start_size: 1.0,
        frame: 0.0,
        seed: 1,
        flags: render_cpu::PARTICLE_ALIVE,
    }
}

pub(crate) fn buffer_spec(
    effect: Arc<CompiledEffect>,
    count: usize,
    has_trails: bool,
    x_base: f32,
) -> render_cpu::CpuBufferSpec {
    let particles: Vec<GpuParticle> = (0..count).map(|i| gpu_particle(x_base + i as f32)).collect();
    let trails = if has_trails {
        (0..count * TRAIL_SAMPLES)
            .map(|i| [x_base + i as f32, 0.0, 0.0, 0.0])
            .collect()
    } else {
        Vec::new()
    };
    render_cpu::CpuBufferSpec {
        parameters: effect.default_parameters.clone(),
        effect,
        effect_id: AssetId::new(),
        position: Vector3::ZERO.to_glam(),
        rotation: Quaternion::IDENTITY.to_glam(),
        local: false,
        planar: false,
        particles,
        trails,
        has_trails,
    }
}

pub(crate) fn emitter_id(entity_index: u32) -> GpuEmitterId {
    GpuEmitterId {
        entity: Entity::new(entity_index, 0),
        dimension: ParticleDimension::D3,
        instance: crate::gpu::GpuInstance::default(),
        backend: ParticleBackend::Cpu,
    }
}

#[test]
fn pack_trails_reserves_capacity_for_all_samples() {
    use crate::buffer::{ParticleBuffer, ParticleInit};
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(4);
    for i in 0..3 {
        buf.push_particle(ParticleInit::new(Vector3::new(i as f32, 0.0, 0.0), Vector3::ZERO, 2.0));
    }
    buf.enable_trail();
    let mut out = Vec::new();
    assert!(render_cpu::pack_trails(&buf, &mut out));
    assert_eq!(out.len(), 3 * TRAIL_SAMPLES);
    assert_eq!(out.capacity(), 3 * TRAIL_SAMPLES);
}

#[test]
fn cpu_staging_tracks_draws_and_clears() {
    let mut staging = CpuStaging::default();
    assert!(!staging.has_draws());

    let empty_job = render_cpu::CpuEmitterJob {
        id: emitter_id(1),
        emitter_position: Vector3::ZERO.to_glam(),
        sort_layer: SortLayer::new(0),
        sort_order: SortOrder::new(0),
        main: None,
        children: Vec::new(),
    };
    staging.jobs.push(empty_job);
    assert!(!staging.has_draws());

    let child_spec = buffer_spec(compiled_with(RenderMode::Billboard, SortMode::None), 1, false, 0.0);
    staging.jobs.push(render_cpu::CpuEmitterJob {
        id: emitter_id(2),
        emitter_position: Vector3::ZERO.to_glam(),
        sort_layer: SortLayer::new(0),
        sort_order: SortOrder::new(0),
        main: None,
        children: vec![(0, child_spec)],
    });
    assert!(staging.has_draws());

    staging.clear();
    assert!(staging.jobs.is_empty());
    assert!(!staging.has_draws());
}

#[test]
fn collect_cpu_dimension_handles_zero_particles_trails_and_sub_emitters() {
    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    crate::test_support::components::register_gpu_executor(&mut world);

    let mut trail_effect = crate::test_support::rate_effect(0.0, 10.0);
    trail_effect.render.mode = RenderMode::Trail;
    let billboard_effect = crate::test_support::rate_effect(0.0, 10.0);

    let empty_id = AssetId::new();
    let billboard_id = AssetId::new();
    let trail_id = AssetId::new();

    let mut parent_desc = crate::test_support::rate_effect(0.0, 10.0);
    parent_desc.sub_emitters = vec![
        SubEmitterDesc::new(SubEmitterEventDesc::Death, AssetRef::new(empty_id), 1),
        SubEmitterDesc::new(SubEmitterEventDesc::Birth, AssetRef::new(billboard_id), 1),
        SubEmitterDesc::new(SubEmitterEventDesc::Birth, AssetRef::new(trail_id), 1),
    ];
    let parent_compiled = compiled(&parent_desc);
    let billboard_compiled = compiled(&billboard_effect);
    let trail_compiled = compiled(&trail_effect);

    let mut assets = AssetServer::new();
    let insert_effect = |server: &mut AssetServer, id: AssetId, effect: &ParticleEffect| {
        let value = acacia_binary::to_value(effect).unwrap();
        let bytes = acacia_binary::binary_value::encode(&value).unwrap();
        server.register_loader(crate::loader::ParticleEffectLoader);
        server.load_from_bytes::<ParticleEffect>(id, &bytes);
    };
    insert_effect(&mut assets, empty_id, &billboard_effect);
    insert_effect(&mut assets, billboard_id, &billboard_effect);
    insert_effect(&mut assets, trail_id, &trail_effect);
    let parent_id = AssetId::new();
    insert_effect(&mut assets, parent_id, &parent_desc);
    let trail_main_id = AssetId::new();
    insert_effect(&mut assets, trail_main_id, &trail_effect);
    world.insert_resource(assets);

    let inputs = crate::simulate::core::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);

    let zero_emitter = TestCpuSystem::from_ref(AssetRef::new(billboard_id));
    let zero_entity = world.spawn();
    world.add_component(zero_entity, zero_emitter);

    let mut trail_emitter = TestCpuSystem::from_ref(AssetRef::new(trail_main_id));
    trail_emitter.emit(1);
    trail_emitter.simulate_compiled(&trail_compiled, 0.1, inputs);
    let trail_entity = world.spawn();
    world.add_component(trail_entity, trail_emitter);

    let mut parent_emitter = TestCpuSystem::from_ref(AssetRef::new(parent_id));
    parent_emitter.emit(1);
    parent_emitter.simulate_compiled(
        &parent_compiled,
        0.1,
        crate::simulate::core::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100),
    );
    parent_emitter.simulate_sub_emitters(
        &parent_compiled,
        &[
            Some(Arc::clone(&billboard_compiled)),
            Some(Arc::clone(&billboard_compiled)),
            Some(Arc::clone(&trail_compiled)),
        ],
        0.1,
        None,
    );
    let parent_entity = world.spawn();
    world.add_component(parent_entity, parent_emitter);

    let mut cache = CompiledEffectCache::default();
    let executor = world.get_resource::<GpuExecutorRegistry>().unwrap().entries[0];
    let mut staging = CpuStaging::default();
    (executor.collect_cpu)(&world, &mut cache, &executor, &mut staging);

    let zero_job = staging.jobs.iter().find(|j| j.id.entity == zero_entity).unwrap();
    assert!(zero_job.main.is_none());

    let trail_job = staging.jobs.iter().find(|j| j.id.entity == trail_entity).unwrap();
    let trail_main = trail_job.main.as_ref().unwrap();
    assert!(trail_main.has_trails);
    assert_eq!(trail_main.trails.len(), TRAIL_SAMPLES);

    let parent_job = staging.jobs.iter().find(|j| j.id.entity == parent_entity).unwrap();
    let parent_main = parent_job.main.as_ref().unwrap();
    assert!(!parent_main.has_trails);
    assert!(parent_main.trails.is_empty());
    assert_eq!(parent_job.children.len(), 2);
    assert_eq!(parent_job.children[0].0, 1);
    assert!(!parent_job.children[0].1.has_trails);
    assert!(parent_job.children[0].1.trails.is_empty());
    assert_eq!(parent_job.children[1].0, 2);
    assert!(parent_job.children[1].1.has_trails);
    assert_eq!(parent_job.children[1].1.trails.len(), TRAIL_SAMPLES);
}

#[test]
fn cpu_shape_and_warn_warns_once_only_for_meshless_mesh_mode() {
    let mut cpu = CpuRenderState::default();
    let mut world = World::new();
    let billboard = compiled_with(RenderMode::Billboard, SortMode::None);
    let billboard_id = AssetId::new();

    let mut mesh_effect = ParticleEffect::default();
    mesh_effect.render.mode = RenderMode::Mesh;
    mesh_effect.render.mesh = crate::MeshRef::new(AssetId::new());
    let mesh_compiled = compiled(&mesh_effect);
    let mesh_id = AssetId::new();

    let mesh_warnings = |logs: &[(tracing::Level, String)]| {
        logs.iter()
            .filter(|(level, msg)| *level == tracing::Level::WARN && msg.contains("authors no mesh to instance"))
            .count()
    };

    let billboard_logs = logged(|| {
        assert_eq!(
            render_cpu::cpu_shape_and_warn(&mut cpu, &world, &billboard, billboard_id),
            GpuDrawShape::Billboard
        );
    });
    assert_eq!(mesh_warnings(&billboard_logs), 0, "{billboard_logs:?}");

    let logs = logged(|| {
        assert_eq!(
            render_cpu::cpu_shape_and_warn(&mut cpu, &world, &mesh_compiled, mesh_id),
            GpuDrawShape::Billboard
        );
        assert_eq!(
            render_cpu::cpu_shape_and_warn(&mut cpu, &world, &mesh_compiled, mesh_id),
            GpuDrawShape::Billboard
        );
    });
    assert_eq!(mesh_warnings(&logs), 1, "{logs:?}");

    world.insert_resource(VfxMeshSource {
        geometry: |_, _, _, _| false,
        samples: |_, _| None,
    });
    let second_id = AssetId::new();
    let logs = logged(|| {
        assert_eq!(
            render_cpu::cpu_shape_and_warn(&mut cpu, &world, &mesh_compiled, second_id),
            GpuDrawShape::Mesh(mesh_effect.render.mesh.id())
        );
    });
    assert_eq!(mesh_warnings(&logs), 0, "{logs:?}");
}

#[test]
fn collect_cpu_dimension_applies_layers_node_pose_and_parameters() {
    use crate::test_support::components::TestGpuSystem;
    use acacia_ecs::{RenderLayers, WorldTransform3D};

    fn masked_pose(world: &World, entity: Entity) -> (Vector3, Quaternion) {
        world
            .get_component::<WorldTransform3D>(entity)
            .map_or((Vector3::ZERO, Quaternion::IDENTITY), |t| (t.position(), t.rotation()))
    }

    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    world.register_component::<TestGpuSystem>("TestGpuSystem");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<RenderLayers>("RenderLayers");
    register_gpu_particle_system::<TestCpuSystem, TestGpuSystem>(&mut world, masked_pose, |_| 1);

    let mut effect = crate::test_support::rate_effect(0.0, 10.0);
    effect.parameters = vec![ParameterDecl::new("scale", ParameterValue::Float(1.0))];
    effect.initial.size = crate::value::ParticleValue::binding("scale");
    let effect_compiled = compiled(&effect);
    let effect_id = AssetId::new();
    let mut assets = AssetServer::new();
    assets.register_loader(crate::loader::ParticleEffectLoader);
    let value = acacia_binary::to_value(&effect).unwrap();
    assets.load_from_bytes::<ParticleEffect>(effect_id, &acacia_binary::binary_value::encode(&value).unwrap());
    world.insert_resource(assets);

    let inputs = || crate::simulate::core::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);
    let mut visible = TestCpuSystem::from_ref(AssetRef::new(effect_id));
    visible
        .parameters_mut()
        .set_float(&ParticleParameter::new("scale"), 4.5)
        .unwrap();
    visible.emit(1);
    visible.simulate_compiled(&effect_compiled, 0.1, inputs());
    visible.core_mut().transform = None;

    let mut off_layer = TestCpuSystem::from_ref(AssetRef::new(effect_id));
    off_layer.emit(1);
    off_layer.simulate_compiled(&effect_compiled, 0.1, inputs());

    let visible_entity = world.spawn();
    world.add_component(visible_entity, visible);
    let expected_rot = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.75);
    world.add_component(
        visible_entity,
        acacia_ecs::engine::world_transform_3d(
            Vector3::new(3.0, 4.0, 5.0).to_glam(),
            expected_rot.to_glam(),
            Vector3::ONE.to_glam(),
        ),
    );

    let hidden_entity = world.spawn();
    world.add_component(hidden_entity, off_layer);
    world.add_component(hidden_entity, RenderLayers(1 << 2));
    world.add_component(
        hidden_entity,
        acacia_ecs::engine::world_transform_3d(
            Vector3::new(9.0, 9.0, 9.0).to_glam(),
            acacia_core::Quaternion::IDENTITY.to_glam(),
            acacia_core::Vector3::ONE.to_glam(),
        ),
    );

    let mut cache = CompiledEffectCache::default();
    let executor = world.get_resource::<GpuExecutorRegistry>().unwrap().entries[0];
    let mut staging = CpuStaging::default();
    (executor.collect_cpu)(&world, &mut cache, &executor, &mut staging);

    let visible_job = staging.jobs.iter().find(|j| j.id.entity == visible_entity).unwrap();
    assert_eq!(visible_job.emitter_position, Vector3::new(3.0, 4.0, 5.0).to_glam());
    let main = visible_job.main.as_ref().unwrap();
    assert_eq!(main.position, Vector3::new(3.0, 4.0, 5.0).to_glam());
    assert_eq!(main.rotation, expected_rot.to_glam());
    assert_eq!(main.parameters[0].x, 4.5);

    let hidden_job = staging.jobs.iter().find(|j| j.id.entity == hidden_entity).unwrap();
    assert_eq!(hidden_job.emitter_position, Vector3::ZERO.to_glam());
    assert!(hidden_job.main.is_none());
    assert!(hidden_job.children.is_empty());
}

#[test]
fn collect_frames_and_cpu_gates_cpu_collection_on_render_state() {
    use crate::render::targets::VfxBillboardTarget;

    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    crate::test_support::components::register_gpu_executor(&mut world);
    let effect = compiled(&crate::test_support::rate_effect(0.0, 10.0));
    let inputs = crate::simulate::core::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);
    let mut emitter = TestCpuSystem::default();
    emitter.emit(1);
    emitter.simulate_compiled(&effect, 0.1, inputs);
    let entity = world.spawn();
    world.add_component(entity, emitter);

    assert!(!has_vfx_render_target(&world));
    assert!(!should_collect_cpu(&world));
    let mut staging = CpuStaging::default();
    let (frames, has_cpu) = collect_frames_and_cpu(&mut world, &mut staging);
    assert!(frames.is_empty());
    assert!(!has_cpu);
    assert!(!staging.has_draws());

    world.insert_resource(VfxBillboardTarget::default());
    assert!(has_vfx_render_target(&world));
    assert!(should_collect_cpu(&world));
    let (frames, has_cpu) = collect_frames_and_cpu(&mut world, &mut staging);
    assert!(frames.is_empty());
    assert!(has_cpu);
    assert!(staging.has_draws());
    assert!(needs_gpu_state(&frames, true, &staging));
    assert!(!needs_gpu_state(&frames, false, &staging));

    let empty_staging = CpuStaging::default();
    assert!(!needs_gpu_state(&frames, true, &empty_staging));
}

#[test]
fn register_gpu_particle_system_wires_cpu_and_replaces_same_dimension() {
    use crate::test_support::components::{TestCpuSystem2D, TestGpuSystem, TestGpuSystem2D};

    fn mask_a(_: &World) -> u32 {
        1
    }
    fn mask_b(_: &World) -> u32 {
        1 << 3
    }

    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    world.register_component::<TestCpuSystem2D>("TestCpuSystem2D");
    assert!(world.get_resource::<GpuExecutorRegistry>().is_none());
    assert!(!is_gpu_particle_system_registered::<TestCpuSystem, TestGpuSystem>(
        &world
    ));
    assert!(!is_gpu_particle_system_registered::<TestCpuSystem2D, TestGpuSystem2D>(
        &world
    ));

    register_gpu_particle_system::<TestCpuSystem, TestGpuSystem>(
        &mut world,
        |_, _| (Vector3::UNIT_X, Quaternion::IDENTITY),
        mask_a,
    );
    assert_eq!(world.get_resource::<GpuExecutorRegistry>().unwrap().entries.len(), 1);
    assert!(is_gpu_particle_system_registered::<TestCpuSystem, TestGpuSystem>(
        &world
    ));
    assert!(!is_gpu_particle_system_registered::<TestCpuSystem2D, TestGpuSystem2D>(
        &world
    ));

    register_gpu_particle_system::<TestCpuSystem2D, TestGpuSystem2D>(
        &mut world,
        |_, _| (Vector3::UNIT_Y, Quaternion::IDENTITY),
        mask_a,
    );
    assert_eq!(world.get_resource::<GpuExecutorRegistry>().unwrap().entries.len(), 2);
    assert!(is_gpu_particle_system_registered::<TestCpuSystem2D, TestGpuSystem2D>(
        &world
    ));

    register_gpu_particle_system::<TestCpuSystem, TestGpuSystem>(
        &mut world,
        |_, _| (Vector3::UNIT_Z, Quaternion::IDENTITY),
        mask_b,
    );
    let registry = world.get_resource::<GpuExecutorRegistry>().unwrap();
    assert_eq!(registry.entries.len(), 2);
    let d3 = registry
        .entries
        .iter()
        .find(|entry| entry.dimension == ParticleDimension::D3)
        .unwrap();
    assert_eq!((d3.camera_mask)(&world), 1 << 3);
    assert_eq!(
        (d3.node_pose)(&world, Entity::new(0, 0)),
        (Vector3::UNIT_Z, Quaternion::IDENTITY)
    );
}
