use std::sync::{Arc, Barrier};

use acacia_ecs::World;

use super::super::*;
use super::support::{CAPTURE, CONCURRENT_EPOCHS, concurrent_dispatch, phase_entry, world};
use crate::dispatch::ScriptDispatcher;
use crate::script_packet::{ScriptDispatchPhase, ScriptStorageEpoch};

#[test]
fn concurrent_world_callbacks_observe_strictly_increasing_epochs() {
    CONCURRENT_EPOCHS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    let barrier = Arc::new(Barrier::new(9));
    let threads = (0..8)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                let mut world = World::new();
                world.insert_resource(ScriptDispatcher {
                    dispatch_packet: Some(concurrent_dispatch),
                });
                world.insert_resource(ScriptStorageEpoch::default());
                world.insert_resource(ManagedDispatchState::default());
                dispatch_phase(
                    &mut world,
                    ScriptDispatchPhase::Update,
                    0.0,
                    &[phase_entry(0)],
                );
            })
        })
        .collect::<Vec<_>>();
    barrier.wait();
    for thread in threads {
        thread.join().unwrap();
    }

    let epochs = CONCURRENT_EPOCHS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert_eq!(epochs.len(), 8);
    assert!(epochs.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn active_publication_refreshes_after_an_interleaved_world_dispatch() {
    let mut active_world = world();
    let publication =
        crate::script_mutation::begin_script_storage_mutation_publication(&mut active_world, true)
            .unwrap()
            .unwrap();
    let publication_epoch = publication.revision().get();
    let mut other_world = world();

    assert!(dispatch_phase(
        &mut other_world,
        ScriptDispatchPhase::Update,
        0.0,
        &[phase_entry(0)],
    ));
    let other_epoch = CAPTURE.with(|capture| capture.borrow().headers[0].storage_epoch);
    assert!(other_epoch > publication_epoch);

    assert!(dispatch_phase(
        &mut active_world,
        ScriptDispatchPhase::Update,
        0.0,
        &[phase_entry(1)],
    ));
    let refreshed_epoch = CAPTURE.with(|capture| capture.borrow().headers[1].storage_epoch);
    assert!(refreshed_epoch > other_epoch);
    assert_eq!(publication.revision().get(), refreshed_epoch);
    assert_eq!(
        publication.finish(&mut active_world, &[]).get(),
        refreshed_epoch
    );
}
