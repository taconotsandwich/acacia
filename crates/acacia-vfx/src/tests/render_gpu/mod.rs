use super::*;

use crate::effect::{ParticleEffect, SubEmitterDesc};
use crate::gpu::{GpuChildStep, GpuStepPlan};
use acacia_core::AssetRef;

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
        position: Vec3::new(1.0, 2.0, 3.0),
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
        emitter_velocity: Vec3::X,
    };
    let effect = compiled(&ParticleEffect::default());
    let gpu = main_step(&plan, &step, &effect, 100, 6);
    assert_eq!(gpu.time[..2], [0.5, 1.5]);
    assert_eq!(gpu.spawn, [100, 9, 2, 3]);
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
            seed: 5,
            dt: 0.25,
            time: 2.0,
            trail: None,
        };
        let step = child_step(&child, 64, 6);
        assert_eq!(step.spawn, [64, 4, kind, 0]);
        assert_eq!(step.time[..2], [0.25, 2.0]);
        assert_eq!(step.misc[0], 5);
    }
}

#[test]
fn readback_counts_split_into_emitter_samples() {
    let first = GpuEmitterId {
        entity: Entity::new(1, 0),
        dimension: ParticleDimension::D3,
    };
    let second = GpuEmitterId {
        entity: Entity::new(1, 0),
        dimension: ParticleDimension::D2,
    };
    let entries = [
        ReadbackEntry {
            id: first,
            frame: 8,
            children: 2,
        },
        ReadbackEntry {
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
                    frame: 8,
                    alive: 10,
                    children: 7,
                }
            ),
            (
                second,
                AliveSample {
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
fn readbacks_run_every_few_frames_one_at_a_time() {
    let mut readback = AliveReadback::default();
    assert!(readback.due(0));
    assert!(!readback.due(1));
    assert!(readback.due(READBACK_INTERVAL));
    readback.in_flight = true;
    assert!(!readback.due(READBACK_INTERVAL));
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
    assert_eq!(
        events_capacity(1000, &effect),
        0,
        "no sub-emitters, no events"
    );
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
    assert_eq!(
        GpuDrawShape::of(&compiled(&effect)),
        GpuDrawShape::Billboard
    );
    effect.render.mode = RenderMode::Trail;
    assert_eq!(GpuDrawShape::of(&compiled(&effect)), GpuDrawShape::Trail);
    // A mesh mode without a mesh keeps drawing billboards, as on the CPU.
    effect.render.mode = RenderMode::Mesh;
    assert_eq!(
        GpuDrawShape::of(&compiled(&effect)),
        GpuDrawShape::Billboard
    );
}
