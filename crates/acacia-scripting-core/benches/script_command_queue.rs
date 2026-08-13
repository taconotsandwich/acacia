use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases_with_setup};
use acacia_core::Entity;
use acacia_ecs::command::{CommandQueue, Commands};
use acacia_ecs::component::Component;
use acacia_ecs::{World, WorldAccess};
use acacia_scripting_core::script_commands::{push_command, take_commands, CoreCommand};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::types::{FfiQuat, FfiTransform3D, FfiVec3};
use acacia_scripting_core::{
    CallbackMask, GCHandle, ManagedScriptEntry, ManagedScriptStore, ScriptTypeId,
};
use criterion::{
    criterion_group, criterion_main, measurement::WallTime, BenchmarkGroup, Criterion, Throughput,
};
use std::hint::black_box;
use std::time::Duration;

mod script_command_queue_allocation;

use script_command_queue_allocation::measure_allocations;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetainedTransform([u64; 4]);

impl Component for RetainedTransform {
    fn name() -> &'static str {
        "RetainedTransform"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetainedVelocity([u64; 2]);

impl Component for RetainedVelocity {
    fn name() -> &'static str {
        "RetainedVelocity"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetainedHealth(u64);

impl Component for RetainedHealth {
    fn name() -> &'static str {
        "RetainedHealth"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetainedTeam(u32);

impl Component for RetainedTeam {
    fn name() -> &'static str {
        "RetainedTeam"
    }
}

#[derive(Clone, Copy, Debug)]
struct StructuralMarker;

impl Component for StructuralMarker {
    fn name() -> &'static str {
        "StructuralMarker"
    }
}

struct StructuralFixture {
    world: World,
    entities: Vec<Entity>,
    commands: CommandQueue,
    scripts: ManagedScriptStore,
    sample_seed: u64,
}

impl StructuralFixture {
    fn new(entity_count: usize, sample_seed: u64) -> Self {
        let mut world = World::new();
        let entities = world.spawn_batch((0..entity_count).map(|index| {
            (
                RetainedTransform([index as u64 ^ sample_seed, 2, 3, 4]),
                RetainedVelocity([(index as u64 + 5) ^ sample_seed, 6]),
                RetainedHealth((index as u64 + 7) ^ sample_seed),
                RetainedTeam(((index as u64 ^ sample_seed) % 4) as u32),
            )
        }));

        let fixture = Self {
            world,
            entities,
            commands: CommandQueue::new(),
            scripts: ManagedScriptStore::new(),
            sample_seed,
        };
        fixture.assert_base_state();
        fixture
    }

    fn assert_base_state(&self) {
        let seed = self.sample_seed;
        assert_eq!(self.world.alive_count() as usize, self.entities.len());
        for (index, entity) in self.entities.iter().copied().enumerate() {
            assert_eq!(
                self.world.get::<RetainedTransform>(entity),
                Some(&RetainedTransform([index as u64 ^ seed, 2, 3, 4]))
            );
            assert_eq!(
                self.world.get::<RetainedVelocity>(entity),
                Some(&RetainedVelocity([(index as u64 + 5) ^ seed, 6]))
            );
            assert_eq!(
                self.world.get::<RetainedHealth>(entity),
                Some(&RetainedHealth((index as u64 + 7) ^ seed))
            );
            assert_eq!(
                self.world.get::<RetainedTeam>(entity),
                Some(&RetainedTeam(((index as u64 ^ seed) % 4) as u32))
            );
            assert!(self.world.get::<StructuralMarker>(entity).is_none());
        }
        assert!(self.commands.is_empty());
        assert!(self.scripts.is_empty());
    }
}

type StructuralCycle = fn(&mut StructuralFixture);

#[derive(Clone, Copy)]
struct StructuralCase {
    name: &'static str,
    transitions_per_entity: u64,
    cycle: StructuralCycle,
}

#[derive(Clone, Copy)]
struct ManagedScriptCase {
    name: &'static str,
    operations_per_entity: u64,
    cycle: StructuralCycle,
}

const ENTITY_COUNTS: [usize; 3] = [32, 256, 1024];

fn marker_direct_scalar(fixture: &mut StructuralFixture) {
    for entity in fixture.entities.iter().copied() {
        fixture.world.insert(entity, StructuralMarker);
    }
    for entity in fixture.entities.iter().copied() {
        assert!(fixture.world.remove::<StructuralMarker>(entity));
    }
}

fn marker_world_insert_batch(fixture: &mut StructuralFixture) {
    fixture.world.insert_batch(
        fixture
            .entities
            .iter()
            .copied()
            .map(|entity| (entity, (StructuralMarker,))),
    );
    for entity in fixture.entities.iter().copied() {
        assert!(fixture.world.remove::<StructuralMarker>(entity));
    }
}

fn marker_commands_scalar(fixture: &mut StructuralFixture) {
    {
        // SAFETY: this insert-command scope exclusively uses the fixture world
        // on the current thread until `commands` is dropped.
        let world = unsafe { WorldAccess::from_world(&mut fixture.world) };
        let mut commands = Commands::new(&mut fixture.commands, world);
        for entity in fixture.entities.iter().copied() {
            commands.insert(entity, StructuralMarker);
        }
    }
    assert!(fixture.commands.apply(&mut fixture.world));
    {
        // SAFETY: this remove-command scope exclusively uses the fixture world
        // on the current thread until `commands` is dropped.
        let world = unsafe { WorldAccess::from_world(&mut fixture.world) };
        let mut commands = Commands::new(&mut fixture.commands, world);
        for entity in fixture.entities.iter().copied() {
            commands.remove::<StructuralMarker>(entity);
        }
    }
    assert!(fixture.commands.apply(&mut fixture.world));
}

fn marker_commands_batch(fixture: &mut StructuralFixture) {
    {
        // SAFETY: this insert-batch scope exclusively uses the fixture world on
        // the current thread until `commands` is dropped.
        let world = unsafe { WorldAccess::from_world(&mut fixture.world) };
        let mut commands = Commands::new(&mut fixture.commands, world);
        commands.insert_batch(
            fixture
                .entities
                .iter()
                .copied()
                .map(|entity| (entity, (StructuralMarker,))),
        );
    }
    assert!(fixture.commands.apply(&mut fixture.world));
    {
        // SAFETY: this remove-batch scope exclusively uses the fixture world on
        // the current thread until `commands` is dropped.
        let world = unsafe { WorldAccess::from_world(&mut fixture.world) };
        let mut commands = Commands::new(&mut fixture.commands, world);
        commands.remove_batch::<StructuralMarker, _>(fixture.entities.iter().copied());
    }
    assert!(fixture.commands.apply(&mut fixture.world));
}

fn script_slot(entity: Entity, handle_offset: u64) -> ScriptSlot {
    let entity_bits = ((entity.generation() as u64) << 32) | entity.index() as u64;
    ScriptSlot::new(
        GCHandle(entity.index() as u64 + handle_offset),
        entity_bits,
        CallbackMask::NONE,
    )
}

fn fixed_fields(entity: Entity) -> Vec<u8> {
    let mut fields = Vec::with_capacity(16);
    fields.extend_from_slice(&u64::from(entity.index()).to_le_bytes());
    let tag = 0x424c_4f42_u64 | (u64::from(entity.generation()) << 32);
    fields.extend_from_slice(&tag.to_le_bytes());
    fields
}

fn managed_attach_remove_empty(fixture: &mut StructuralFixture) {
    let script_type_id = ScriptTypeId(1);
    for entity in fixture.entities.iter().copied() {
        fixture
            .scripts
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(script_slot(entity, 1), Vec::new()),
                0,
            )
            .expect("managed script insert");
    }
    for entity in fixture.entities.iter().copied() {
        let removed = fixture
            .scripts
            .remove(entity, script_type_id)
            .expect("managed script removal");
        assert!(removed.fixed_fields().is_empty());
    }
}

fn managed_attach_remove_fixed(fixture: &mut StructuralFixture) {
    let script_type_id = ScriptTypeId(1);
    for entity in fixture.entities.iter().copied() {
        fixture
            .scripts
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(script_slot(entity, 1), fixed_fields(entity)),
                16,
            )
            .expect("managed script insert");
    }
    for entity in fixture.entities.iter().copied() {
        let removed = fixture
            .scripts
            .remove(entity, script_type_id)
            .expect("managed script removal");
        assert_eq!(removed.fixed_fields().len(), 16);
    }
}

fn managed_attach_two_remove_two(fixture: &mut StructuralFixture) {
    let first_type_id = ScriptTypeId(1);
    let second_type_id = ScriptTypeId(2);
    for entity in fixture.entities.iter().copied() {
        fixture
            .scripts
            .insert(
                entity,
                first_type_id,
                ManagedScriptEntry::new(script_slot(entity, 1), fixed_fields(entity)),
                16,
            )
            .expect("first managed script insert");
        fixture
            .scripts
            .insert(
                entity,
                second_type_id,
                ManagedScriptEntry::new(script_slot(entity, 2), fixed_fields(entity)),
                16,
            )
            .expect("second managed script insert");
    }
    for entity in fixture.entities.iter().copied() {
        assert!(fixture.scripts.remove(entity, first_type_id).is_some());
        assert!(fixture.scripts.remove(entity, second_type_id).is_some());
    }
}

const MARKER_CASES: [StructuralCase; 4] = [
    StructuralCase {
        name: "direct_scalar",
        transitions_per_entity: 2,
        cycle: marker_direct_scalar,
    },
    StructuralCase {
        name: "world_insert_batch",
        transitions_per_entity: 2,
        cycle: marker_world_insert_batch,
    },
    StructuralCase {
        name: "commands_scalar",
        transitions_per_entity: 2,
        cycle: marker_commands_scalar,
    },
    StructuralCase {
        name: "commands_batch",
        transitions_per_entity: 2,
        cycle: marker_commands_batch,
    },
];

const SCRIPT_CASES: [ManagedScriptCase; 3] = [
    ManagedScriptCase {
        name: "managed_empty_fields",
        operations_per_entity: 2,
        cycle: managed_attach_remove_empty,
    },
    ManagedScriptCase {
        name: "managed_fixed_16",
        operations_per_entity: 2,
        cycle: managed_attach_remove_fixed,
    },
    ManagedScriptCase {
        name: "managed_two_fixed_16",
        operations_per_entity: 4,
        cycle: managed_attach_two_remove_two,
    },
];

fn expected_transitions(case: StructuralCase, entity_count: usize) -> u64 {
    case.transitions_per_entity * entity_count as u64
}

fn run_checked_cycle(fixture: &mut StructuralFixture, case: StructuralCase) {
    let epoch = fixture.world.structural_epoch();
    (case.cycle)(fixture);
    assert_eq!(
        fixture.world.structural_epoch() - epoch,
        expected_transitions(case, fixture.entities.len())
    );
    fixture.assert_base_state();
}

fn warmed_fixture(
    entity_count: usize,
    case: StructuralCase,
    sample_seed: u64,
) -> StructuralFixture {
    let mut fixture = StructuralFixture::new(entity_count, sample_seed);
    run_checked_cycle(&mut fixture, case);
    for _ in 0..3 {
        (case.cycle)(&mut fixture);
    }
    fixture.assert_base_state();
    fixture
}

fn print_allocation_sample(entity_count: usize, case: StructuralCase, sample_seed: u64) {
    let mut fixture = warmed_fixture(entity_count, case, sample_seed);
    let epoch = fixture.world.structural_epoch();
    let sample = measure_allocations(|| (case.cycle)(&mut fixture));
    let transitions = expected_transitions(case, entity_count);
    assert_eq!(fixture.world.structural_epoch() - epoch, transitions);
    fixture.assert_base_state();
    println!(
        "structural_allocations case={} entities={} allocations={} bytes={} allocations_per_transition={:.6} bytes_per_transition={:.3}",
        case.name,
        entity_count,
        sample.count,
        sample.bytes,
        sample.count as f64 / transitions as f64,
        sample.bytes as f64 / transitions as f64,
    );
}

fn bench_structural_cases(c: &mut Criterion, sample_seed: u64) {
    for entity_count in ENTITY_COUNTS {
        for case in MARKER_CASES {
            print_allocation_sample(entity_count, case, sample_seed);
        }
    }

    let mut group = c.benchmark_group("structural_marker_toggle");
    group.sample_size(20);
    group.warm_up_time(Duration::from_millis(300));
    group.measurement_time(Duration::from_millis(900));
    criterion_parameterized_cases_with_setup!(
        group,
        [
            (
                "scripting-rs.marker.direct-scalar.32",
                (MARKER_CASES[0], 32_usize)
            ),
            (
                "scripting-rs.marker.world-insert-batch.32",
                (MARKER_CASES[1], 32_usize)
            ),
            (
                "scripting-rs.marker.commands-scalar.32",
                (MARKER_CASES[2], 32_usize)
            ),
            (
                "scripting-rs.marker.commands-batch.32",
                (MARKER_CASES[3], 32_usize)
            ),
            (
                "scripting-rs.marker.direct-scalar.256",
                (MARKER_CASES[0], 256_usize)
            ),
            (
                "scripting-rs.marker.world-insert-batch.256",
                (MARKER_CASES[1], 256_usize)
            ),
            (
                "scripting-rs.marker.commands-scalar.256",
                (MARKER_CASES[2], 256_usize)
            ),
            (
                "scripting-rs.marker.commands-batch.256",
                (MARKER_CASES[3], 256_usize)
            ),
            (
                "scripting-rs.marker.direct-scalar.1024",
                (MARKER_CASES[0], 1_024_usize)
            ),
            (
                "scripting-rs.marker.world-insert-batch.1024",
                (MARKER_CASES[1], 1_024_usize)
            ),
            (
                "scripting-rs.marker.commands-scalar.1024",
                (MARKER_CASES[2], 1_024_usize)
            ),
            (
                "scripting-rs.marker.commands-batch.1024",
                (MARKER_CASES[3], 1_024_usize)
            ),
        ],
        |case_group: &mut BenchmarkGroup<'_, WallTime>, &(case, entity_count)| {
            case_group.throughput(Throughput::Elements(expected_transitions(
                case,
                entity_count,
            )));
        },
        |b, &(case, entity_count)| {
            let mut fixture = warmed_fixture(entity_count, case, sample_seed);
            let transitions = expected_transitions(case, entity_count);
            let epoch = fixture.world.structural_epoch();
            b.iter(|| (case.cycle)(black_box(&mut fixture)));
            let measured_transitions = fixture.world.structural_epoch() - epoch;
            assert_eq!(measured_transitions % transitions, 0);
            fixture.assert_base_state();
        },
    );
    group.finish();
}

fn expected_managed_operations(case: ManagedScriptCase, entity_count: usize) -> u64 {
    case.operations_per_entity * entity_count as u64
}

fn run_checked_managed_cycle(fixture: &mut StructuralFixture, case: ManagedScriptCase) {
    let epoch = fixture.world.structural_epoch();
    (case.cycle)(fixture);
    assert_eq!(fixture.world.structural_epoch(), epoch);
    fixture.assert_base_state();
}

fn warmed_managed_fixture(
    entity_count: usize,
    case: ManagedScriptCase,
    sample_seed: u64,
) -> StructuralFixture {
    let mut fixture = StructuralFixture::new(entity_count, sample_seed);
    run_checked_managed_cycle(&mut fixture, case);
    for _ in 0..3 {
        (case.cycle)(&mut fixture);
    }
    fixture.assert_base_state();
    fixture
}

fn print_managed_allocation_sample(entity_count: usize, case: ManagedScriptCase, sample_seed: u64) {
    let mut fixture = warmed_managed_fixture(entity_count, case, sample_seed);
    let epoch = fixture.world.structural_epoch();
    let sample = measure_allocations(|| (case.cycle)(&mut fixture));
    let operations = expected_managed_operations(case, entity_count);
    assert_eq!(fixture.world.structural_epoch(), epoch);
    fixture.assert_base_state();
    println!(
        "managed_script_allocations case={} entities={} allocations={} bytes={} allocations_per_operation={:.6} bytes_per_operation={:.3}",
        case.name,
        entity_count,
        sample.count,
        sample.bytes,
        sample.count as f64 / operations as f64,
        sample.bytes as f64 / operations as f64,
    );
}

fn bench_managed_script_cases(c: &mut Criterion, sample_seed: u64) {
    for entity_count in ENTITY_COUNTS {
        for case in SCRIPT_CASES {
            print_managed_allocation_sample(entity_count, case, sample_seed);
        }
    }

    let mut group = c.benchmark_group("managed_script_attach_detach");
    group.sample_size(20);
    group.warm_up_time(Duration::from_millis(300));
    group.measurement_time(Duration::from_millis(900));
    criterion_parameterized_cases_with_setup!(
        group,
        [
            (
                "scripting-rs.managed.empty-fields.32",
                (SCRIPT_CASES[0], 32_usize)
            ),
            (
                "scripting-rs.managed.fixed-16.32",
                (SCRIPT_CASES[1], 32_usize)
            ),
            (
                "scripting-rs.managed.two-fixed-16.32",
                (SCRIPT_CASES[2], 32_usize)
            ),
            (
                "scripting-rs.managed.empty-fields.256",
                (SCRIPT_CASES[0], 256_usize)
            ),
            (
                "scripting-rs.managed.fixed-16.256",
                (SCRIPT_CASES[1], 256_usize)
            ),
            (
                "scripting-rs.managed.two-fixed-16.256",
                (SCRIPT_CASES[2], 256_usize)
            ),
            (
                "scripting-rs.managed.empty-fields.1024",
                (SCRIPT_CASES[0], 1_024_usize)
            ),
            (
                "scripting-rs.managed.fixed-16.1024",
                (SCRIPT_CASES[1], 1_024_usize)
            ),
            (
                "scripting-rs.managed.two-fixed-16.1024",
                (SCRIPT_CASES[2], 1_024_usize)
            ),
        ],
        |case_group: &mut BenchmarkGroup<'_, WallTime>, &(case, entity_count)| {
            case_group.throughput(Throughput::Elements(expected_managed_operations(
                case,
                entity_count,
            )));
        },
        |b, &(case, entity_count)| {
            let mut fixture = warmed_managed_fixture(entity_count, case, sample_seed);
            let epoch = fixture.world.structural_epoch();
            b.iter(|| (case.cycle)(black_box(&mut fixture)));
            assert_eq!(fixture.world.structural_epoch(), epoch);
            fixture.assert_base_state();
        },
    );
    group.finish();
}

fn bench_transform_command_queue(c: &mut Criterion, sample_seed: u64) {
    let sample_offset = (sample_seed % 31) as f32;
    let transform = FfiTransform3D {
        position: FfiVec3 {
            x: 1.0 + sample_offset,
            y: 2.0,
            z: 3.0,
        },
        rotation: FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    };

    criterion_case!(c, "scripting-rs.command-queue.transform-1024", |b| {
        b.iter(|| {
            for index in 0..1024 {
                push_command(CoreCommand::SetTransform {
                    entity: Entity::new(index, 1),
                    transform,
                });
            }
            black_box(take_commands());
        });
    });
}

fn benchmark_suite(c: &mut Criterion) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["core"])
        .expect("core sample must be valid before scripting benchmarks run");
    let sample_seed = samples.workload_seed("core").unwrap();
    bench_transform_command_queue(c, sample_seed);
    bench_marker_structural_transitions(c, sample_seed);
    bench_managed_script_store(c, sample_seed);
}

fn bench_marker_structural_transitions(c: &mut Criterion, sample_seed: u64) {
    bench_structural_cases(c, sample_seed);
}

fn bench_managed_script_store(c: &mut Criterion, sample_seed: u64) {
    bench_managed_script_cases(c, sample_seed);
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
