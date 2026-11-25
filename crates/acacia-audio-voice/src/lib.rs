pub mod drift;
#[cfg(feature = "ffi")]
mod ffi;
pub mod stream;
pub mod voice;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
