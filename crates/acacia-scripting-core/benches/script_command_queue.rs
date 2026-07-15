use acacia_core::Entity;
use acacia_ecs::command::{CommandQueue, Commands};
use acacia_ecs::component::Component;
use acacia_ecs::{UnsafeWorldCell, World};
use acacia_scripting_core::script_commands::{push_command, take_commands, CoreCommand};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::types::{FfiQuat, FfiTransform3D, FfiVec3};
use acacia_scripting_core::{
    CallbackMask, GCHandle, ManagedScriptEntry, ManagedScriptStore, ScriptTypeId,
};
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct CountingAllocator;

static ALLOCATION_MEASUREMENT_ACTIVE: AtomicBool = AtomicBool::new(false);

thread_local! {
    static COUNT_ALLOCATIONS: Cell<bool> = const { Cell::new(false) };
    static ALLOCATION_COUNT: Cell<u64> = const { Cell::new(0) };
    static ALLOCATED_BYTES: Cell<u64> = const { Cell::new(0) };
}

fn record_allocation(bytes: usize) {
    if !ALLOCATION_MEASUREMENT_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let enabled = COUNT_ALLOCATIONS.try_with(Cell::get).unwrap_or(false);
    if !enabled {
        return;
    }
    let _ = ALLOCATION_COUNT.try_with(|count| count.set(count.get().saturating_add(1)));
    let _ = ALLOCATED_BYTES.try_with(|total| total.set(total.get().saturating_add(bytes as u64)));
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record_allocation(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record_allocation(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if !pointer.is_null() {
            record_allocation(new_size);
        }
        pointer
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

#[derive(Clone, Copy, Debug)]
struct AllocationSample {
    count: u64,
    bytes: u64,
}

fn measure_allocations(run: impl FnOnce()) -> AllocationSample {
    COUNT_ALLOCATIONS.with(|enabled| {
        assert!(!enabled.replace(true));
        ALLOCATION_COUNT.set(0);
        ALLOCATED_BYTES.set(0);
        ALLOCATION_MEASUREMENT_ACTIVE.store(true, Ordering::Relaxed);
        run();
        ALLOCATION_MEASUREMENT_ACTIVE.store(false, Ordering::Relaxed);
        let sample = AllocationSample {
            count: ALLOCATION_COUNT.get(),
            bytes: ALLOCATED_BYTES.get(),
        };
        enabled.set(false);
        sample
    })
}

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
}

impl StructuralFixture {
    fn new(entity_count: usize) -> Self {
        let mut world = World::new();
        let entities = world.spawn_batch((0..entity_count).map(|index| {
            (
                RetainedTransform([index as u64, 2, 3, 4]),
                RetainedVelocity([index as u64 + 5, 6]),
                RetainedHealth(index as u64 + 7),
                RetainedTeam((index % 4) as u32),
            )
        }));

        let fixture = Self {
            world,
            entities,
            commands: CommandQueue::new(),
            scripts: ManagedScriptStore::new(),
        };
        fixture.assert_base_state();
        fixture
    }

    fn assert_base_state(&self) {
        assert_eq!(self.world.alive_count() as usize, self.entities.len());
        for (index, entity) in self.entities.iter().copied().enumerate() {
            assert_eq!(
                self.world.get::<RetainedTransform>(entity),
                Some(&RetainedTransform([index as u64, 2, 3, 4]))
            );
            assert_eq!(
                self.world.get::<RetainedVelocity>(entity),
                Some(&RetainedVelocity([index as u64 + 5, 6]))
            );
            assert_eq!(
                self.world.get::<RetainedHealth>(entity),
                Some(&RetainedHealth(index as u64 + 7))
            );
            assert_eq!(
                self.world.get::<RetainedTeam>(entity),
                Some(&RetainedTeam((index % 4) as u32))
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
        let world = unsafe { UnsafeWorldCell::new(&mut fixture.world) };
        let mut commands = Commands::new(&mut fixture.commands, world);
        for entity in fixture.entities.iter().copied() {
            commands.insert(entity, StructuralMarker);
        }
    }
    assert!(fixture.commands.apply(&mut fixture.world));
    {
        let world = unsafe { UnsafeWorldCell::new(&mut fixture.world) };
        let mut commands = Commands::new(&mut fixture.commands, world);
        for entity in fixture.entities.iter().copied() {
            commands.remove::<StructuralMarker>(entity);
        }
    }
    assert!(fixture.commands.apply(&mut fixture.world));
}

fn marker_commands_batch(fixture: &mut StructuralFixture) {
    {
        let world = unsafe { UnsafeWorldCell::new(&mut fixture.world) };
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
        let world = unsafe { UnsafeWorldCell::new(&mut fixture.world) };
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

fn warmed_fixture(entity_count: usize, case: StructuralCase) -> StructuralFixture {
    let mut fixture = StructuralFixture::new(entity_count);
    run_checked_cycle(&mut fixture, case);
    for _ in 0..3 {
        (case.cycle)(&mut fixture);
    }
    fixture.assert_base_state();
    fixture
}

fn print_allocation_sample(entity_count: usize, case: StructuralCase) {
    let mut fixture = warmed_fixture(entity_count, case);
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

fn bench_structural_cases(c: &mut Criterion, group_name: &str, cases: &[StructuralCase]) {
    for entity_count in ENTITY_COUNTS {
        for case in cases.iter().copied() {
            print_allocation_sample(entity_count, case);
        }
    }

    let mut group = c.benchmark_group(group_name);
    group.sample_size(20);
    group.warm_up_time(Duration::from_millis(300));
    group.measurement_time(Duration::from_millis(900));
    for entity_count in ENTITY_COUNTS {
        for case in cases.iter().copied() {
            let mut fixture = warmed_fixture(entity_count, case);
            let transitions = expected_transitions(case, entity_count);
            let epoch = fixture.world.structural_epoch();
            group.throughput(Throughput::Elements(transitions));
            group.bench_function(BenchmarkId::new(case.name, entity_count), |b| {
                b.iter(|| (case.cycle)(black_box(&mut fixture)));
            });
            let measured_transitions = fixture.world.structural_epoch() - epoch;
            assert_eq!(measured_transitions % transitions, 0);
            fixture.assert_base_state();
        }
    }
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

fn warmed_managed_fixture(entity_count: usize, case: ManagedScriptCase) -> StructuralFixture {
    let mut fixture = StructuralFixture::new(entity_count);
    run_checked_managed_cycle(&mut fixture, case);
    for _ in 0..3 {
        (case.cycle)(&mut fixture);
    }
    fixture.assert_base_state();
    fixture
}

fn print_managed_allocation_sample(entity_count: usize, case: ManagedScriptCase) {
    let mut fixture = warmed_managed_fixture(entity_count, case);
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

fn bench_managed_script_cases(c: &mut Criterion) {
    for entity_count in ENTITY_COUNTS {
        for case in SCRIPT_CASES {
            print_managed_allocation_sample(entity_count, case);
        }
    }

    let mut group = c.benchmark_group("managed_script_attach_detach");
    group.sample_size(20);
    group.warm_up_time(Duration::from_millis(300));
    group.measurement_time(Duration::from_millis(900));
    for entity_count in ENTITY_COUNTS {
        for case in SCRIPT_CASES {
            let mut fixture = warmed_managed_fixture(entity_count, case);
            let operations = expected_managed_operations(case, entity_count);
            let epoch = fixture.world.structural_epoch();
            group.throughput(Throughput::Elements(operations));
            group.bench_function(BenchmarkId::new(case.name, entity_count), |b| {
                b.iter(|| (case.cycle)(black_box(&mut fixture)));
            });
            assert_eq!(fixture.world.structural_epoch(), epoch);
            fixture.assert_base_state();
        }
    }
    group.finish();
}

fn bench_transform_command_queue(c: &mut Criterion) {
    let transform = FfiTransform3D {
        position: FfiVec3 {
            x: 1.0,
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

    c.bench_function("deferred_transform_command_queue_1024", |b| {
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

fn bench_marker_structural_transitions(c: &mut Criterion) {
    bench_structural_cases(c, "structural_marker_toggle", &MARKER_CASES);
}

fn bench_managed_script_store(c: &mut Criterion) {
    bench_managed_script_cases(c);
}

criterion_group!(
    benches,
    bench_transform_command_queue,
    bench_marker_structural_transitions,
    bench_managed_script_store
);
criterion_main!(benches);
