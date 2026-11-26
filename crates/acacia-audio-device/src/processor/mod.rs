#[cfg(feature = "test-support")]
pub mod registry;

#[cfg(not(feature = "test-support"))]
mod registry;
pub use registry::AudioProcessorRegistry;

#[cfg(feature = "test-support")]
pub mod shared;

#[cfg(not(feature = "test-support"))]
mod shared;
pub use shared::AudioProcessors;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "../tests/processor/plugin.rs"]
mod plugin_tests;

#[cfg(test)]
#[path = "../tests/processor/registry.rs"]
mod registry_tests;

#[cfg(test)]
#[path = "../tests/processor/registry_memory.rs"]
mod registry_memory_tests;

#[cfg(test)]
#[path = "../tests/processor/shared.rs"]
mod shared_tests;
