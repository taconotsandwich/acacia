use std::sync::{Arc, Barrier};

use acacia_ecs::World;

use super::super::*;
use super::support::{concurrent_dispatch, phase_entry, CONCURRENT_EPOCHS};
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
