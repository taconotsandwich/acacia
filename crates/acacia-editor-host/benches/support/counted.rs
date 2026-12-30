//! Shared instruction-count harness for editor scripting benchmarks.

use std::hint::black_box;

use acacia_benchmark_support::Instructions;
use criterion::{Bencher, measurement::Measurement};

/// Count `work` alone: `setup` builds what it runs on and `check` validates
/// what it left, both outside the Callgrind instruction window.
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
            let result = black_box(work(&mut state));
            let _ = Instructions.end(());
            drop(filler);
            check(&state, &result);
        }
        Instructions.zero()
    });
}

/// Fill heap gaps left by `setup` so allocations inside the measured block do
/// not depend on previous runs' free lists.
pub fn heap_filler() -> Vec<Vec<u8>> {
    (0..512).map(|_| black_box(Vec::with_capacity(128 * 1024))).collect()
}
