//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

pub mod processor;
pub use processor::NativeEffectFactoryInternal;
pub use processor::spatializer::NativeSpatializerFactoryInternal;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
