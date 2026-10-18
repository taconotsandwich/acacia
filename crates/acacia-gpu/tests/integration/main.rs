//! The crate's one integration test binary.

#[global_allocator]
static ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

mod gpu_phase_gate;
mod gpu_stress;
mod ordered_backend_recording;
mod texture_readback;
mod transfer_statistics;
mod upload_copies;
