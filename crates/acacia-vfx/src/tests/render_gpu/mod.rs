use super::*;

use crate::effect::{ParticleEffect, SubEmitterDesc};
use crate::gpu::{GpuChildStep, GpuStepPlan};
use acacia_core::AssetRef;

mod collision;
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
    // `unstable::run_gpu_particles` runs the executor as `PreRender` does: a
    // draw list left from an earlier frame never reaches this frame's pass.
    let mut world = World::new();
    world.insert_resource(GpuDrawList {
        items: vec![GpuDrawItem {
            id: GpuEmitterId {
                entity: Entity::new(3, 0),
                dimension: ParticleDimension::D3,
                instance: crate::gpu::GpuInstance::default(),
            },
            sub: None,
            effect: compiled(&ParticleEffect::default()),
            shape: GpuDrawShape::Billboard,
            position: Vec3::ZERO,
            sorting_order: 0,
        }],
    });
    crate::unstable::run_gpu_particles(&mut world);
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
    };
    let second = GpuEmitterId {
        entity: Entity::new(1, 0),
        dimension: ParticleDimension::D2,
        instance: crate::gpu::GpuInstance::default(),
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
