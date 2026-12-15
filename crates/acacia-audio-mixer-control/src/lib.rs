//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#![forbid(unsafe_code)]

pub mod control;
pub mod inspection;
pub mod preset;

#[cfg(any(test, feature = "test-support"))]
pub mod fixture;

#[cfg(any(test, feature = "test-support"))]
#[path = "tests/support/typed_effect.rs"]
pub mod test_effect;

pub mod script;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
