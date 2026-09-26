use alloc::sync::Arc;
use core::alloc::Layout;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use acacia_core::{ComponentTypeId, DropFn, Entity};

use crate::column::ByteColumn;
use crate::command::Commands;
use crate::component::Component;
use crate::query::{Active, With};
use crate::schedule::{Phase, Schedule};
use crate::world::World;

const SPAWNS_PER_SYSTEM: usize = 128;
const SPAWN_SYSTEMS: usize = 2;
const TOTAL_SPAWNS: usize = SPAWNS_PER_SYSTEM * SPAWN_SYSTEMS;
const TRANSFERRED_VALUES: usize = 1;
const RETAINED_SOURCE_VALUES: usize = 2;
const TOTAL_BLOB_VALUES: usize = TRANSFERRED_VALUES + RETAINED_SOURCE_VALUES;

static OWNERSHIP_ZST_DROPS: AtomicUsize = AtomicUsize::new(0);

struct OwnershipZst;

impl Component for OwnershipZst {
    fn name() -> &'static str {
        "OwnershipZst"
    }
}

impl Drop for OwnershipZst {
    fn drop(&mut self) {
        OWNERSHIP_ZST_DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OwnershipObservation {
    scheduled_alive: u32,
    spawn_counts: [usize; SPAWN_SYSTEMS],
    scheduled_handles: Vec<Entity>,
    queried_handles: Vec<Entity>,
    drops_after_spawn: usize,
    source_len_after_transfer: usize,
    destination_len_after_transfer: usize,
    drops_after_transfer: usize,
    drops_after_source_drop: usize,
    drops_after_destination_drop: usize,
    alive_after_partial_despawn: u32,
    survivor_handles: Vec<Entity>,
    drops_after_partial_despawn: usize,
    final_drops: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnershipMismatch {
    SpawnCount,
    SpawnSystemCounts,
    SpawnHandleCardinality,
    DuplicateSpawnHandle,
    SpawnHandles,
    SpawnProjection,
    PrematureSpawnDrop,
    TransferCardinality,
    PrematureTransferDrop,
    SourceDropCount,
    DestinationDropCount,
    PartialDespawnCount,
    SurvivorHandles,
    PartialDespawnDropCount,
    FinalDropCount,
}

fn qualify_ownership(observation: &OwnershipObservation) -> Result<(), OwnershipMismatch> {
    let expected_handles: Vec<_> = (0..TOTAL_SPAWNS as u32)
        .map(|index| Entity::new(index, 1))
        .collect();
    let expected_survivors: Vec<_> = expected_handles
        .iter()
        .copied()
        .skip(1)
        .step_by(2)
        .collect();

    if observation.scheduled_alive != TOTAL_SPAWNS as u32 {
        return Err(OwnershipMismatch::SpawnCount);
    }
    if observation.spawn_counts != [SPAWNS_PER_SYSTEM; SPAWN_SYSTEMS] {
        return Err(OwnershipMismatch::SpawnSystemCounts);
    }
    if observation.scheduled_handles.len() != TOTAL_SPAWNS {
        return Err(OwnershipMismatch::SpawnHandleCardinality);
    }
    if observation
        .scheduled_handles
        .windows(2)
        .any(|handles| handles[0] == handles[1])
    {
        return Err(OwnershipMismatch::DuplicateSpawnHandle);
    }
    if observation.scheduled_handles != expected_handles {
        return Err(OwnershipMismatch::SpawnHandles);
    }
    if observation.queried_handles != expected_handles {
        return Err(OwnershipMismatch::SpawnProjection);
    }
    if observation.drops_after_spawn != 0 {
        return Err(OwnershipMismatch::PrematureSpawnDrop);
    }
    if observation.source_len_after_transfer != RETAINED_SOURCE_VALUES
        || observation.destination_len_after_transfer != TRANSFERRED_VALUES
    {
        return Err(OwnershipMismatch::TransferCardinality);
    }
    if observation.drops_after_transfer != 0 {
        return Err(OwnershipMismatch::PrematureTransferDrop);
    }
    if observation.drops_after_source_drop != RETAINED_SOURCE_VALUES {
        return Err(OwnershipMismatch::SourceDropCount);
    }
    if observation.drops_after_destination_drop != TOTAL_BLOB_VALUES {
        return Err(OwnershipMismatch::DestinationDropCount);
    }
    if observation.alive_after_partial_despawn != (TOTAL_SPAWNS / 2) as u32 {
        return Err(OwnershipMismatch::PartialDespawnCount);
    }
    if observation.survivor_handles != expected_survivors {
        return Err(OwnershipMismatch::SurvivorHandles);
    }
    if observation.drops_after_partial_despawn != TOTAL_BLOB_VALUES + TOTAL_SPAWNS / 2 {
        return Err(OwnershipMismatch::PartialDespawnDropCount);
    }
    if observation.final_drops != TOTAL_BLOB_VALUES + TOTAL_SPAWNS {
        return Err(OwnershipMismatch::FinalDropCount);
    }

    Ok(())
}

fn spawn_zsts(mut commands: Commands, handles: &Arc<Mutex<Vec<Entity>>>) {
    let mut spawned = Vec::with_capacity(SPAWNS_PER_SYSTEM);
    for _ in 0..SPAWNS_PER_SYSTEM {
        spawned.push(commands.spawn((OwnershipZst,)));
    }
    handles.lock().expect("spawn handle log").extend(spawned);
}

fn zst_byte_column(counter: Arc<AtomicUsize>) -> ByteColumn {
    let layout = Layout::new::<OwnershipZst>();
    ByteColumn::new(
        ComponentTypeId::of::<OwnershipZst>(),
        layout,
        Some(DropFn::new(layout, move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        })),
        None,
    )
}

fn push_owned_zst(storage: &mut ByteColumn) {
    core::mem::forget(OwnershipZst);
    storage.push_bytes(&[]);
}

// Spawns from two systems on a real worker pool, so it needs `parallel`.
#[cfg(feature = "parallel")]
#[test]
fn parallel_spawn_and_zst_transfer_have_exact_ownership_semantics() {
    OWNERSHIP_ZST_DROPS.store(0, Ordering::SeqCst);
    let first_handles = Arc::new(Mutex::new(Vec::with_capacity(SPAWNS_PER_SYSTEM)));
    let second_handles = Arc::new(Mutex::new(Vec::with_capacity(SPAWNS_PER_SYSTEM)));
    let mut world = World::new();
    let mut schedule = Schedule::new();

    {
        let handles = Arc::clone(&first_handles);
        schedule.add_system(Phase::Update, move |commands: Commands| {
            spawn_zsts(commands, &handles);
        });
    }
    {
        let handles = Arc::clone(&second_handles);
        schedule.add_system(Phase::Update, move |commands: Commands| {
            spawn_zsts(commands, &handles);
        });
    }

    rayon::ThreadPoolBuilder::new()
        .num_threads(SPAWN_SYSTEMS)
        .build()
        .expect("parallel ownership test pool")
        .install(|| schedule.run_once(&mut world));

    let scheduled_alive = world.alive_count();
    let first_handles = first_handles
        .lock()
        .expect("first spawn handle log")
        .clone();
    let second_handles = second_handles
        .lock()
        .expect("second spawn handle log")
        .clone();
    let spawn_counts = [first_handles.len(), second_handles.len()];
    let mut scheduled_handles = first_handles;
    scheduled_handles.extend(second_handles);
    scheduled_handles.sort_unstable();
    let mut queried_handles = Vec::new();
    world.query_each::<Entity, Active, With<OwnershipZst>>(|entity| queried_handles.push(entity));
    queried_handles.sort_unstable();
    let drops_after_spawn = OWNERSHIP_ZST_DROPS.load(Ordering::SeqCst);

    let byte_drops = Arc::new(AtomicUsize::new(0));
    let mut source = zst_byte_column(Arc::clone(&byte_drops));
    let mut destination = zst_byte_column(Arc::clone(&byte_drops));
    for _ in 0..TOTAL_BLOB_VALUES {
        push_owned_zst(&mut source);
    }
    destination.push_bytes(source.row(1));
    source.swap_remove_forget(1);
    let source_len_after_transfer = source.len();
    let destination_len_after_transfer = destination.len();
    let drops_after_transfer = byte_drops.load(Ordering::SeqCst);
    drop(source);
    let drops_after_source_drop = byte_drops.load(Ordering::SeqCst);
    drop(destination);
    let drops_after_destination_drop = byte_drops.load(Ordering::SeqCst);

    for entity in scheduled_handles.iter().copied().step_by(2) {
        assert!(world.despawn(entity), "expected a live spawned entity");
    }
    let alive_after_partial_despawn = world.alive_count();
    let mut survivor_handles = Vec::new();
    world.query_each::<Entity, Active, With<OwnershipZst>>(|entity| survivor_handles.push(entity));
    survivor_handles.sort_unstable();
    let drops_after_partial_despawn =
        byte_drops.load(Ordering::SeqCst) + OWNERSHIP_ZST_DROPS.load(Ordering::SeqCst);
    drop(world);
    let final_drops =
        byte_drops.load(Ordering::SeqCst) + OWNERSHIP_ZST_DROPS.load(Ordering::SeqCst);

    let observation = OwnershipObservation {
        scheduled_alive,
        spawn_counts,
        scheduled_handles,
        queried_handles,
        drops_after_spawn,
        source_len_after_transfer,
        destination_len_after_transfer,
        drops_after_transfer,
        drops_after_source_drop,
        drops_after_destination_drop,
        alive_after_partial_despawn,
        survivor_handles,
        drops_after_partial_despawn,
        final_drops,
    };

    assert_eq!(qualify_ownership(&observation), Ok(()));

    let mut duplicate_handle = observation.clone();
    duplicate_handle.scheduled_handles[1] = duplicate_handle.scheduled_handles[0];
    assert_eq!(
        qualify_ownership(&duplicate_handle),
        Err(OwnershipMismatch::DuplicateSpawnHandle)
    );

    let mut premature_transfer_drop = observation;
    premature_transfer_drop.drops_after_transfer = 1;
    assert_eq!(
        qualify_ownership(&premature_transfer_drop),
        Err(OwnershipMismatch::PrematureTransferDrop)
    );
}
