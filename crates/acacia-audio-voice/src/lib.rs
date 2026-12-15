#![forbid(unsafe_code)]

pub mod drift;
pub mod stream;
pub mod voice;

pub mod script;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
