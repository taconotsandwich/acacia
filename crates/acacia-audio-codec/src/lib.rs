#![forbid(unsafe_code)]

pub mod stream;

pub use stream::buffers::StreamBufferOptionsInternal;
pub use stream::decoder::AudioDecoder;
pub use stream::source::StreamSourceInternal;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
