#[cfg(feature = "ffi")]
use crate::processor::sdk;
use acacia_benchmark_support::audio_processor_fixture::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::{Arc, atomic::Ordering};
#[cfg(feature = "ffi")]
#[path = "processor/ffi.rs"]
mod ffi;
#[path = "processor/registry.rs"]
mod registry;
#[path = "processor/registry_memory.rs"]
mod registry_memory;

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "processor/plugin_inspection.rs"]
mod plugin_inspection;
