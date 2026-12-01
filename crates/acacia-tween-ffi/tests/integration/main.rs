use acacia_benchmark_support::ThreadCountingAllocator;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[cfg(feature = "dimension-3d")]
mod allocations;
#[cfg(feature = "audio")]
mod audio;
mod diagnostics;
#[cfg(feature = "dimension-3d")]
mod ffi;
#[cfg(feature = "dimension-3d")]
mod performance;
