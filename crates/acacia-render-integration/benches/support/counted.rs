//! What the benchmarks of a player share: the threads they run on, one counted
//! run between what sets it up and what checks it, and one frame.

use std::hint::black_box;

use acacia_app::{App, Time, engine::TimeState};
use acacia_benchmark_support::Instructions;
use acacia_ecs::FixedTimestep;
use criterion::{Bencher, measurement::Measurement};

/// Give the engine's thread pools one worker each. A count holds the
/// instructions of every thread, and each worker adds its start and its search
/// for work, so more of them would count the host's cores.
///
/// Call it first in `main`: the pools read these variables when they start.
pub fn use_one_worker() {
    for variable in ["RAYON_NUM_THREADS", "TOKIO_WORKER_THREADS"] {
        // SAFETY: `main` calls this before anything starts a thread, so no
        // other thread reads the environment meanwhile.
        unsafe { std::env::set_var(variable, "1") };
    }
}

/// Count `work` alone: `setup` builds what it runs on and `check` sees what it
/// left, both outside the count.
pub fn count<S, R>(
    b: &mut Bencher<'_, Instructions>,
    mut setup: impl FnMut() -> S,
    mut work: impl FnMut(&mut S) -> R,
    mut check: impl FnMut(&S, &R),
) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let mut state = setup();
            let filler = heap_filler();
            Instructions.start();
            let result = work(&mut state);
            let _ = Instructions.end(());
            drop(filler);
            check(&state, &result);
        }
        Instructions.zero()
    });
}

/// Memory that fills the gaps the setup left in the heap, held while the work
/// is counted. The gaps differ from run to run, and a vector that grows into
/// one is not copied, so the counted work must find none.
fn heap_filler() -> Vec<Vec<u8>> {
    (0..512).map(|_| black_box(Vec::with_capacity(128 * 1024))).collect()
}

/// Run one frame a fixed step long, as the loop of a player without a window
/// does.
pub fn frame(app: &mut App) {
    let step = app.world.resource::<FixedTimestep>().fixed_delta_secs;
    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(step);
    app.world.resource_mut::<FixedTimestep>().delta_secs = step;
    app.update_guarded().expect("the frame runs");
}
