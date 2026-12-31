#![forbid(unsafe_code)]

pub mod drift;
pub mod engine;
pub mod stream;
pub mod voice;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
