use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::collections::HashSet;
use std::sync::Arc;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, AssetRef, Entity, Quaternion, Vector3};
use acacia_ecs::world::World;
use acacia_loader::AssetServer;
use acacia_render::engine::RhiRenderGraph;

use crate::buffer::TRAIL_SAMPLES;
use crate::compiled::{CompiledEffect, CompiledEffectCache};
use crate::effect::{ParticleEffect, RenderMode, SubEmitterDesc, SubEmitterEventDesc};
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::emitter::{ParticleBackend, ParticleSystemState};
use crate::events::ParticleDimension;
#[cfg(not(target_arch = "wasm32"))]
use crate::gpu::AliveSample;
use crate::gpu::program::{EVENT_BASE, EVENT_KINDS, EVENT_WORDS, STEP_CAPTURE};
use crate::gpu::{GpuChildStep, GpuFramePlan, GpuParticle, GpuStepPlan};
use crate::mesh_source::VfxMeshSource;
use crate::space::SimVec;

use super::compute::GpuEmitterId;
use super::cpu::CpuStaging;
use super::encode::{WORKGROUP_SIZE, workgroups};
use super::readback::{AliveReadback, READBACK_INTERVAL, ReadbackEntry, samples};
use super::registry::GpuExecutorRegistry;
use super::resize::{SlotFit, SlotShape, event_region};
use super::schedule::{child_step, main_step};
use super::slot::{child_layout, events_bytes, events_capacity, pool_layout, storage_cost};
use super::state::{GpuDrawItem, GpuDrawList, GpuDrawShape, GpuParticleState, TRAIL_INDEX_COUNT, trail_indices};
use super::*;

mod collision;
#[path = "cpu.rs"]
pub(crate) mod cpu_tests;
mod lifecycle;

fn compiled(effect: &ParticleEffect) -> Arc<CompiledEffect> {
    Arc::new(CompiledEffect::compile(effect))
}

#[test]
fn the_executor_is_a_no_op_without_a_device() {
    let mut world = World::new();
    prepare_gpu_particles_system(&mut world);
    assert!(world.get_resource::<GpuParticleState>().is_none());
    let draws = world
        .get_resource::<GpuDrawList>()
        .expect("the draw list is always published");
    assert!(draws.items.is_empty());
}

#[test]
fn the_test_runner_replays_the_executor_and_drops_stale_draws() {
    // `engine::run_gpu_particles` runs the executor as `PreRender` does: a
    // draw list left from an earlier frame never reaches this frame's pass.
    let mut world = World::new();
    world.insert_resource(GpuDrawList {
        items: vec![GpuDrawItem {
            id: GpuEmitterId {
                entity: Entity::new(3, 0),
                dimension: ParticleDimension::D3,
                instance: crate::gpu::GpuInstance::default(),
                backend: ParticleBackend::Gpu,
            },
            sub: None,
            effect: compiled(&ParticleEffect::default()),
            shape: GpuDrawShape::Billboard,
            position: Vector3::ZERO.to_glam(),
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
        }],
    });
    crate::engine::run_gpu_particles(&mut world);
    let draws = world.get_resource::<GpuDrawList>().expect("the draw list is published");
    assert!(draws.items.is_empty(), "no device draws nothing this frame");
}

#[test]
fn workgroups_cover_every_thread() {
    assert_eq!(workgroups(0), 0);
    assert_eq!(workgroups(1), 1);
    assert_eq!(workgroups(WORKGROUP_SIZE), 1);
    assert_eq!(workgroups(WORKGROUP_SIZE + 1), 2);
}

#[test]
fn trail_indices_join_neighboring_samples() {
    let indices = trail_indices();
    assert_eq!(indices.len() as u32, TRAIL_INDEX_COUNT);
    assert_eq!(&indices[..6], &[0, 1, 2, 1, 3, 2]);
    let vertices = 2 * crate::buffer::TRAIL_SAMPLES as u16;
    assert!(indices.iter().all(|&index| index < vertices));
}

#[test]
fn a_main_step_carries_the_plan() {
    let plan = GpuFramePlan {
        position: Vector3::new(1.0, 2.0, 3.0).to_glam(),
        seed: 77,
        ..GpuFramePlan::default()
    };
    let step = GpuStepPlan {
        dt: 0.5,
        time: 1.5,
        first_record: 2,
        record_count: 3,
        spawn: 9,
        trail: None,
        capture: true,
        emitter_velocity: Vector3::UNIT_X.to_glam(),
    };
    let effect = compiled(&ParticleEffect::default());
    let gpu = main_step(&plan, &step, &effect, (100, 40), 6);
    assert_eq!(gpu.time[..2], [0.5, 1.5]);
    assert_eq!(gpu.spawn, [100, 9, 2, 3]);
    assert_eq!(gpu.limits, [40, 0, 0, 0], "spawns up to 40 live particles");
    assert_eq!(gpu.misc[0], 77);
    assert_eq!(gpu.misc[2], STEP_CAPTURE, "captures, no timed trail");
    assert_eq!(gpu.misc[3], 6);
    assert_eq!(gpu.emitter_position, [1.0, 2.0, 3.0, 0.0]);
    assert_eq!(gpu.emitter_velocity, [1.0, 0.0, 0.0, 0.0]);
}

#[test]
fn a_child_step_names_its_trigger_event() {
    let effect = compiled(&ParticleEffect::default());
    for (event, kind) in [
        (SubEmitterEventDesc::Birth, 0),
        (SubEmitterEventDesc::Death, 1),
        (SubEmitterEventDesc::Collision, 2),
    ] {
        let child = GpuChildStep {
            index: 0,
            effect: Arc::clone(&effect),
            event,
            count: 4,
            spawn: 3,
            seed: 5,
            dt: 0.25,
            time: 2.0,
            trail: None,
        };
        let step = child_step(&child, 64, 6);
        assert_eq!(step.spawn, [64, 4, kind, 0]);
        assert_eq!(step.limits, [3, 0, 0, 0], "the child release carries its reservation");
        assert_eq!(step.time[..2], [0.25, 2.0]);
        assert_eq!(step.misc[0], 5);
    }
}

#[test]
fn readback_counts_split_into_emitter_samples() {
    let first = GpuEmitterId {
        entity: Entity::new(1, 0),
        dimension: ParticleDimension::D3,
        instance: crate::gpu::GpuInstance::default(),
        backend: ParticleBackend::Gpu,
    };
    let second = GpuEmitterId {
        entity: Entity::new(1, 0),
        dimension: ParticleDimension::D2,
        instance: crate::gpu::GpuInstance::default(),
        backend: ParticleBackend::Gpu,
    };
    let entries = [
        ReadbackEntry {
            clear_generation: 7,
            id: first,
            frame: 8,
            children: 2,
        },
        ReadbackEntry {
            clear_generation: 7,
            id: second,
            frame: 4,
            children: 0,
        },
    ];
    let samples_read = samples(&entries, &[10, 3, 4, 7]);
    assert_eq!(
        samples_read,
        vec![
            (
                first,
                AliveSample {
                    clear_generation: 7,
                    frame: 8,
                    alive: 10,
                    children: 7,
                }
            ),
            (
                second,
                AliveSample {
                    clear_generation: 7,
                    frame: 4,
                    alive: 7,
                    children: 0,
                }
            ),
        ]
    );
    // A short buffer yields only the samples it covers.
    assert_eq!(samples(&entries, &[10, 3]).len(), 0);
    assert_eq!(samples(&entries, &[10, 3, 4]).len(), 1);
}

#[test]
fn pack_particles_carries_optional_lanes_and_defaults() {
    use crate::buffer::{ParticleBuffer, ParticleInit};
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(4);
    let mut first = ParticleInit::new(Vector3::new(1.0, 2.0, 3.0), Vector3::UNIT_X, 2.0);
    first.seed = 42;
    first.color = acacia_core::Vector4::new(0.2, 0.4, 0.6, 0.8);
    first.size = 3.0;
    first.rotation = acacia_core::Quaternion::create_from_axis_angle(Vector3::UNIT_X, 0.5);
    first.angular_velocity = Vector3::new(0.25, 1.25, -0.5);
    first.custom_data = acacia_core::Vector4::new(1.0, 2.0, 3.0, 4.0);
    buf.push_particle(first);
    buf.push_particle(ParticleInit::new(Vector3::ZERO, Vector3::ZERO, 1.0));
    buf.enable_frame();
    buf.frames_mut().unwrap()[0] = 5.0;

    let mut packed = Vec::new();
    cpu::pack_particles(&buf, &mut packed);
    assert_eq!(packed.len(), 2);
    let p = packed[0];
    assert_eq!(p.position, [1.0, 2.0, 3.0]);
    assert_eq!(p.velocity, [1.0, 0.0, 0.0]);
    assert_eq!(p.lifetime, 2.0);
    assert_eq!(p.color, [0.2, 0.4, 0.6, 0.8]);
    assert_eq!(p.size, 3.0);
    assert_eq!(
        p.rotation,
        acacia_core::Quaternion::create_from_axis_angle(Vector3::UNIT_X, 0.5).to_array()
    );
    assert_eq!(
        p.start_rotation,
        acacia_core::Quaternion::create_from_axis_angle(Vector3::UNIT_X, 0.5).to_array()
    );
    assert_eq!(p.angular_velocity, [0.25, 1.25, -0.5]);
    assert_eq!(p.custom_data, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(p.frame, 5.0);
    assert_eq!(p.seed, 42);
    assert_eq!(p.flags, cpu::PARTICLE_ALIVE);

    let plain = packed[1];
    assert_eq!(plain.rotation, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(plain.angular_velocity, [0.0; 3]);
    assert_eq!(plain.custom_data, [0.0; 4]);
    assert_eq!(plain.frame, 0.0);
}

#[test]
fn pack_particles_puts_a_2d_angle_in_the_first_rotation_lane() {
    use crate::buffer::{ParticleBuffer, ParticleInit};
    let mut buf = ParticleBuffer::<acacia_core::Vector2>::with_capacity(1);
    let mut init = ParticleInit::new(acacia_core::Vector2::ZERO, acacia_core::Vector2::ZERO, 1.0);
    init.rotation = 0.75;
    init.angular_velocity = -2.0;
    buf.push_particle(init);

    let mut packed = Vec::new();
    cpu::pack_particles(&buf, &mut packed);
    assert_eq!(packed[0].rotation, [0.75, 0.0, 0.0, 0.0]);
    assert_eq!(packed[0].start_rotation, [0.75, 0.0, 0.0, 0.0]);
    assert_eq!(packed[0].angular_velocity, [-2.0, 0.0, 0.0]);
}

#[test]
fn pack_trails_returns_false_without_trail_lane() {
    use crate::buffer::ParticleBuffer;
    let buf = ParticleBuffer::<Vector3>::with_capacity(2);
    let mut out = vec![[1.0; 4]];
    assert!(!cpu::pack_trails(&buf, &mut out));
    assert!(out.is_empty());
}

#[test]
fn collect_cpu_dimension_skips_stopped_and_inactive_draw_data() {
    use crate::test_support::components::TestCpuSystem;
    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    crate::test_support::components::register_gpu_executor(&mut world);
    let effect = compiled(&crate::test_support::rate_effect(0.0, 10.0));
    let inputs = crate::simulate::core::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);
    let mut playing = TestCpuSystem::default();
    playing.emit(1);
    playing.simulate_compiled(&effect, 0.1, inputs);
    let hidden = playing.clone();
    let mut stopped = playing.clone();
    stopped.stop_with(crate::ParticleStopBehavior::StopEmittingAndClear);

    let drawn_entity = world.spawn();
    world.add_component(drawn_entity, playing);
    let hidden_entity = world.spawn();
    world.add_component(hidden_entity, hidden);
    world.set_active(hidden_entity, false);
    let stopped_entity = world.spawn();
    world.add_component(stopped_entity, stopped);

    let mut cache = CompiledEffectCache::default();
    let executor = world.get_resource::<GpuExecutorRegistry>().unwrap().entries[0];
    let mut staging = CpuStaging::default();
    (executor.collect_cpu)(&world, &mut cache, &executor, &mut staging);

    assert_eq!(staging.jobs.len(), 2);
    assert!(staging.has_draws());
    let drawn_job = staging.jobs.iter().find(|j| j.id.entity == drawn_entity).unwrap();
    let hidden_job = staging.jobs.iter().find(|j| j.id.entity == hidden_entity).unwrap();
    assert!(drawn_job.main.is_some());
    assert!(hidden_job.main.is_none());
}

#[test]
fn ensure_alive_scratch_extends_monotonic_indices() {
    let mut scratch = Vec::new();
    assert_eq!(cpu::ensure_alive_scratch(&mut scratch, 3), &[0, 1, 2]);
    assert_eq!(cpu::ensure_alive_scratch(&mut scratch, 5), &[0, 1, 2, 3, 4]);
    assert_eq!(cpu::ensure_alive_scratch(&mut scratch, 2), &[0, 1]);
}

#[test]
fn readbacks_run_every_few_frames_one_at_a_time() {
    let mut readback = AliveReadback::default();
    assert!(readback.due());
    readback.frame = 1;
    assert!(!readback.due());
    readback.frame = READBACK_INTERVAL;
    assert!(readback.due());
    readback.in_flight = true;
    assert!(!readback.due());
}

#[test]
fn storage_cost_matches_the_pools_it_allocates() {
    let effect = compiled(&ParticleEffect::default());
    let cost = storage_cost(&effect, &[]);
    for capacity in [1, 10, 1000] {
        assert_eq!(
            cost.bytes(capacity),
            pool_layout(&effect, capacity).bytes() + EVENT_BASE * 4,
            "capacity {capacity}"
        );
    }
    assert_eq!(events_capacity(1000, &effect), 0, "no sub-emitters, no events");
}

#[test]
fn sub_emitters_add_their_pools_and_event_space() {
    let mut child = ParticleEffect::default();
    child.lifecycle.max_particles = 50;
    let child = compiled(&child);
    let parent = ParticleEffect {
        sub_emitters: vec![SubEmitterDesc::new(
            SubEmitterEventDesc::Death,
            AssetRef::new(AssetId::new()),
            2,
        )],
        ..ParticleEffect::default()
    };
    let parent = compiled(&parent);
    let alone = storage_cost(&parent, &[]);
    let with_child = storage_cost(&parent, &[Some(Arc::clone(&child))]);
    assert_eq!(
        with_child.fixed - alone.fixed,
        child_layout(&child).bytes(),
        "the child pool is sized by the child's own cap"
    );
    assert_eq!(
        alone.per_particle,
        pool_layout(&parent, 1).per_particle_bytes() + EVENT_KINDS * EVENT_WORDS * 4,
        "each parent particle reserves an event of every kind"
    );
    assert_eq!(events_capacity(1000, &parent), 1000);
}

#[test]
fn draw_shapes_follow_the_render_mode() {
    let mut effect = ParticleEffect::default();
    assert_eq!(GpuDrawShape::of(&compiled(&effect), true), GpuDrawShape::Billboard);
    effect.render.mode = RenderMode::Trail;
    assert_eq!(GpuDrawShape::of(&compiled(&effect), true), GpuDrawShape::Trail);
    // A mesh mode without a mesh keeps drawing billboards, as on the CPU.
    effect.render.mode = RenderMode::Mesh;
    assert_eq!(GpuDrawShape::of(&compiled(&effect), true), GpuDrawShape::Billboard);
    let mesh = AssetId::new();
    effect.render.mesh = crate::MeshRef::new(mesh);
    assert_eq!(GpuDrawShape::of(&compiled(&effect), true), GpuDrawShape::Mesh(mesh));
    assert_eq!(GpuDrawShape::of(&compiled(&effect), false), GpuDrawShape::Billboard);
}

#[test]
fn a_slot_keeps_grows_or_rebuilds_for_a_changed_cap() {
    let effect = compiled(&ParticleEffect::default());
    let shape = |capacity: u32, requested: u32| SlotShape {
        layout: pool_layout(&effect, capacity),
        events_capacity: 0,
        requested,
    };
    let full = shape(100, 100);
    assert_eq!(full.fit(&effect, 100, false), SlotFit::Keep);
    assert_eq!(full.fit(&effect, 100, true), SlotFit::Keep);
    assert_eq!(full.fit(&effect, 40, false), SlotFit::Keep, "a lower cap drains");
    assert_eq!(full.fit(&effect, 400, false), SlotFit::Grow);
    assert_eq!(
        full.fit(&effect, 40, true),
        SlotFit::Rebuild,
        "a cleared pool shrinks to the lower cap"
    );
    assert_eq!(
        full.fit(&effect, 400, true),
        SlotFit::Rebuild,
        "a cleared pool has nothing to move"
    );

    // Admitted at 60 of 100 under the budget: the same request is not asked
    // again, a larger one is.
    let reduced = shape(60, 100);
    assert_eq!(reduced.fit(&effect, 100, false), SlotFit::Keep);
    assert_eq!(reduced.fit(&effect, 100, true), SlotFit::Keep);
    assert_eq!(reduced.fit(&effect, 200, false), SlotFit::Grow);

    let mut trail = ParticleEffect::default();
    trail.render.mode = RenderMode::Trail;
    assert_eq!(
        full.fit(&compiled(&trail), 100, false),
        SlotFit::Rebuild,
        "a trail pool has another shape"
    );
}

#[test]
fn event_regions_tile_the_events_buffer() {
    for capacity in [1, 7, 1000] {
        assert_eq!(event_region(0, capacity), EVENT_BASE * 4);
        assert_eq!(
            event_region(EVENT_KINDS, capacity),
            events_bytes(capacity),
            "capacity {capacity}"
        );
    }
}

#[test]
fn set_gpu_particle_readback_toggles_readback_off_resource() {
    use super::readback::GpuReadbackOff;
    let mut world = World::new();
    assert!(world.get_resource::<GpuReadbackOff>().is_none());
    crate::engine::set_gpu_particle_readback(&mut world, false);
    assert!(world.get_resource::<GpuReadbackOff>().is_some());
    crate::engine::set_gpu_particle_readback(&mut world, true);
    assert!(world.get_resource::<GpuReadbackOff>().is_none());
}

#[test]
fn read_gpu_pool_returns_none_without_device() {
    use crate::test_support::components::TestGpuSystem;
    let mut world = World::new();
    world.register_component::<TestGpuSystem>("TestGpuSystem");
    let entity = world.spawn();
    world.add_component(entity, TestGpuSystem::default());
    assert!(crate::engine::component_kit::read_gpu_pool::<TestGpuSystem>(&world, entity).is_none());
}

#[test]
fn compiled_sheet_grid_reads_first_sheet_and_clamps_dimensions() {
    use super::compute::compiled_sheet_grid;
    use crate::effect::{ModifierDesc, TextureSheetModifier};
    use acacia_core::Vector2Int;

    assert_eq!(compiled_sheet_grid(&compiled(&ParticleEffect::default())), None);

    let with_grid = ParticleEffect {
        modifiers: vec![
            ModifierDesc::TextureSheetAnimation(TextureSheetModifier::new(Vector2Int::new(3, 5))),
            ModifierDesc::TextureSheetAnimation(TextureSheetModifier::new(Vector2Int::new(2, 2))),
        ],
        ..ParticleEffect::default()
    };
    assert_eq!(compiled_sheet_grid(&compiled(&with_grid)), Some((3, 5)));

    let clamped = ParticleEffect {
        modifiers: vec![ModifierDesc::TextureSheetAnimation(TextureSheetModifier::new(
            Vector2Int::new(0, 4),
        ))],
        ..ParticleEffect::default()
    };
    assert_eq!(compiled_sheet_grid(&compiled(&clamped)), Some((1, 4)));
}

#[test]
fn dispatch_executes_compute_pipeline_with_dynamic_offset() {
    use std::collections::BTreeSet;

    use acacia_gpu::api::{
        BindGroupDescriptor, BindGroupEntry, BindingResource, BufferBinding, BufferInitDescriptor,
        CommandEncoderDescriptor, ComputePassDescriptor, ComputePipelineDescriptor, PipelineCompilationOptions,
        PipelineLayoutDescriptor, ShaderModuleDescriptor,
    };
    use acacia_rhi::{
        BackendId, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages,
        ShaderStages,
    };
    use acacia_shader::VariantKey;
    use bytemuck::Zeroable;

    use crate::gpu::GpuStep;
    use crate::render::draw_ring::draw_slot_stride;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let backend = match gpu.backend().id {
        id if id == BackendId::METAL => acacia_core::ShaderBackend::Metal,
        id if id == BackendId::WGPU => acacia_core::ShaderBackend::Wgpu,
        _ => acacia_core::ShaderBackend::Ash,
    };
    let shaders = acacia_shader_aot::build_shader_library(
        &[("acacia-vfx", crate::shader_registry::SHADER_VARIANT_SETS)],
        &[backend],
    )
    .expect("vfx shaders bake");

    let step_size = std::mem::size_of::<GpuStep>() as u64;
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty,
        count: None,
    };
    let storage = BindingType::Buffer {
        ty: BufferBindingType::Storage { read_only: false },
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let bgl = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                entry(
                    0,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: Some(step_size),
                    },
                ),
                entry(1, storage),
                entry(2, storage),
                entry(3, storage),
                entry(4, storage),
            ])
            .with_label("test_compact_bgl"),
        )
        .unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("test_compact_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        })
        .unwrap();
    let package = shaders
        .package(&VariantKey::new("vfx_particle_compact", BTreeSet::new()))
        .unwrap();
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("test_compact_mod"),
            package,
        })
        .unwrap();
    let pipeline = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("test_compact_reset"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_reset"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })
        .unwrap();

    let stride = draw_slot_stride(256, gpu.min_uniform_buffer_offset_alignment()) as usize;
    let mut step_bytes = vec![0u8; stride * 2];
    let step_data = GpuStep {
        misc: [0, 0, 0, 6],
        ..GpuStep::zeroed()
    };
    step_bytes[stride..stride + step_size as usize].copy_from_slice(bytemuck::bytes_of(&step_data));

    let step_buf = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("step"),
            contents: &step_bytes,
            usage: BufferUsages::UNIFORM,
        })
        .unwrap();
    let particles_buf = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("particles"),
            contents: &[0u8; 96],
            usage: BufferUsages::STORAGE,
        })
        .unwrap();
    let alive_buf = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("alive"),
            contents: &[0u8; 16],
            usage: BufferUsages::STORAGE,
        })
        .unwrap();
    let dead_buf = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("dead"),
            contents: bytemuck::cast_slice(&[99u32, 0]),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        })
        .unwrap();
    let indirect_buf = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("indirect"),
            contents: bytemuck::cast_slice(&[1u32, 77, 2, 3, 4]),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        })
        .unwrap();

    let bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("test_compact_bg"),
            layout: &bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &step_buf,
                        offset: 0,
                        size: Some(step_size),
                    }),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: particles_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: alive_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: dead_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: indirect_buf.as_entire_binding(),
                },
            ],
        })
        .unwrap();

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("test_dispatch"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
        super::encode::dispatch(&mut pass, &pipeline, &bind_group, stride as u32, 1);
    }
    gpu.submit(encoder.finish()).unwrap();

    let indirect_bytes = pollster::block_on(gpu.read_buffer(&indirect_buf, 0..20, None)).unwrap();
    let dead_bytes = pollster::block_on(gpu.read_buffer(&dead_buf, 0..8, None)).unwrap();
    assert_eq!(bytemuck::cast_slice::<u8, u32>(&indirect_bytes), &[6, 0, 0, 0, 0]);
    assert_eq!(bytemuck::cast_slice::<u8, u32>(&dead_bytes), &[0, 0]);
}

#[test]
fn prepare_gpu_particles_records_simulate_and_sort_in_gpu_profiler() {
    use acacia_render::GpuProfiler;
    use acacia_rhi::{BackendId, GraphicsFeatures};
    use acacia_shader::ShaderVariantCache;

    use crate::effect::SortMode;
    use crate::test_support::components::TestGpuSystem;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let required = GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    if !gpu.features().contains(required) {
        return;
    }
    let backend = match gpu.backend().id {
        id if id == BackendId::METAL => acacia_core::ShaderBackend::Metal,
        id if id == BackendId::WGPU => acacia_core::ShaderBackend::Wgpu,
        _ => acacia_core::ShaderBackend::Ash,
    };
    let shaders = acacia_shader_aot::build_shader_library(
        &[
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
            ("acacia-vfx", crate::shader_registry::SHADER_VARIANT_SETS),
        ],
        &[backend],
    )
    .expect("vfx and render shaders bake");

    let mut effect = crate::test_support::rate_effect(120.0, 2.0);
    effect.render.sort = SortMode::ByDistance;
    let compiled_effect = CompiledEffect::compile(&effect);
    let effect_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(crate::loader::ParticleEffectLoader);
    let value = acacia_binary::to_value(effect).expect("effect serializes");
    let bytes = acacia_binary::binary_value::encode(&value).unwrap();
    let handle = server.load_from_bytes::<ParticleEffect>(effect_id, &bytes);
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);

    let mut emitter = TestGpuSystem::from_ref(AssetRef::new(effect_id));
    let inputs = crate::simulate::core::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);
    emitter.simulate_compiled(&compiled_effect, 0.1, inputs);

    let mut world = World::new();
    world.register_component::<TestGpuSystem>("TestGpuSystem");
    crate::test_support::components::register_gpu_executor(&mut world);
    crate::test_support::components::register_view(&mut world);
    crate::engine::set_gpu_particle_readback(&mut world, false);
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(Arc::new(shaders)));
    world.insert_resource(server);
    world.insert_resource(GpuProfiler::new(&gpu).expect("GPU profiler requires timestamps"));

    let entity = world.spawn();
    world.add_component(entity, emitter);

    prepare_gpu_particles_system(&mut world);
    gpu.poll_wait().expect("GPU particle simulation completes");

    let frames = world.resource_mut::<GpuProfiler>().resolve(&gpu).unwrap();
    let names: Vec<&str> = frames
        .iter()
        .flat_map(|frame| frame.passes.iter().map(|pass| pass.name.as_str()))
        .collect();
    assert_eq!(names, ["vfx_gpu_simulate", "vfx_gpu_sort"]);
    assert_eq!(world.resource::<GpuProfiler>().dropped_frames(), 0);
}
