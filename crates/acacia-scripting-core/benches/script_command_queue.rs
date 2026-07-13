use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::command::{CommandQueue, Commands};
use acacia_ecs::component::Component;
use acacia_ecs::{UnsafeWorldCell, World};
use acacia_scripting_core::script_commands::{push_command, take_commands, CoreCommand};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::types::{FfiQuat, FfiTransform3D, FfiVec3};
use acacia_scripting_core::{CallbackMask, GCHandle};
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::mem;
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
    script_slot: ComponentTypeId,
    field_blob: ComponentTypeId,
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

        let script_slot = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            script_slot,
            Layout::new::<ScriptSlot>(),
            None,
            Some(ScriptSlot::clone_into_ptr),
            "StructuralBenchScriptSlot",
        );
        let field_blob = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            field_blob,
            Layout::new::<[u64; 2]>(),
            None,
            None,
            "StructuralBenchFieldBlob",
        );

        let fixture = Self {
            world,
            entities,
            commands: CommandQueue::new(),
            script_slot,
            field_blob,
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
            assert!(!self.world.has_component_by_id(entity, self.script_slot));
            assert!(!self.world.has_component_by_id(entity, self.field_blob));
        }
        assert!(self.commands.is_empty());
    }
}

type StructuralCycle = fn(&mut StructuralFixture);

#[derive(Clone, Copy)]
struct StructuralCase {
    name: &'static str,
    transitions_per_entity: u64,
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

fn script_slot(entity: Entity) -> ScriptSlot {
    let entity_bits = ((entity.generation() as u64) << 32) | entity.index() as u64;
    ScriptSlot::new(
        GCHandle(entity.index() as u64 + 1),
        entity_bits,
        CallbackMask::NONE,
    )
}

fn script_field_blob(entity: Entity) -> [u64; 2] {
    [entity.index() as u64, 0x424c_4f42]
}

fn detach_script_components(
    world: &mut World,
    script_slot: ComponentTypeId,
    field_blob: ComponentTypeId,
    entity: Entity,
) {
    assert_eq!(world.remove_component_by_id(entity, script_slot), Ok(true));
    assert_eq!(world.remove_component_by_id(entity, field_blob), Ok(true));
}

fn script_attach_scalar(fixture: &mut StructuralFixture) {
    for entity in fixture.entities.iter().copied() {
        let slot = script_slot(entity);
        let blob = script_field_blob(entity);
        unsafe {
            fixture
                .world
                .add_component_by_id(
                    entity,
                    fixture.script_slot,
                    (&slot as *const ScriptSlot).cast(),
                    mem::size_of::<ScriptSlot>(),
                )
                .expect("script slot registration");
            fixture
                .world
                .add_component_by_id(
                    entity,
                    fixture.field_blob,
                    (&blob as *const [u64; 2]).cast(),
                    mem::size_of::<[u64; 2]>(),
                )
                .expect("field blob registration");
        }
    }
    for entity in fixture.entities.iter().copied() {
        detach_script_components(
            &mut fixture.world,
            fixture.script_slot,
            fixture.field_blob,
            entity,
        );
    }
}

fn script_slot_only(fixture: &mut StructuralFixture) {
    for entity in fixture.entities.iter().copied() {
        let slot = script_slot(entity);
        unsafe {
            fixture
                .world
                .add_component_by_id(
                    entity,
                    fixture.script_slot,
                    (&slot as *const ScriptSlot).cast(),
                    mem::size_of::<ScriptSlot>(),
                )
                .expect("script slot registration");
        }
    }
    for entity in fixture.entities.iter().copied() {
        assert_eq!(
            fixture
                .world
                .remove_component_by_id(entity, fixture.script_slot),
            Ok(true)
        );
    }
}

fn script_attach_component_batch(fixture: &mut StructuralFixture) {
    for entity in fixture.entities.iter().copied() {
        let slot = script_slot(entity);
        let blob = script_field_blob(entity);
        let components = [
            (
                fixture.script_slot,
                (&slot as *const ScriptSlot).cast::<u8>(),
                mem::size_of::<ScriptSlot>(),
            ),
            (
                fixture.field_blob,
                (&blob as *const [u64; 2]).cast::<u8>(),
                mem::size_of::<[u64; 2]>(),
            ),
        ];
        unsafe {
            fixture
                .world
                .add_components_by_id(entity, &components)
                .expect("script component batch");
        }
    }
    for entity in fixture.entities.iter().copied() {
        detach_script_components(
            &mut fixture.world,
            fixture.script_slot,
            fixture.field_blob,
            entity,
        );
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

const SCRIPT_CASES: [StructuralCase; 3] = [
    StructuralCase {
        name: "dynamic_slot_only",
        transitions_per_entity: 2,
        cycle: script_slot_only,
    },
    StructuralCase {
        name: "dynamic_slot_blob_scalar",
        transitions_per_entity: 4,
        cycle: script_attach_scalar,
    },
    StructuralCase {
        name: "dynamic_slot_blob_batch",
        transitions_per_entity: 3,
        cycle: script_attach_component_batch,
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

fn bench_script_structural_transitions(c: &mut Criterion) {
    bench_structural_cases(c, "structural_script_attach_detach", &SCRIPT_CASES);
}

criterion_group!(
    benches,
    bench_transform_command_queue,
    bench_marker_structural_transitions,
    bench_script_structural_transitions
);
criterion_main!(benches);
