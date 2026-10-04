//! The crate's one integration test binary.

mod advanced_integration_lod;
mod extract_instance_buffer;
mod failure_gpu_cull_zero_instances;
mod failure_indirect_fallback_equivalence;
mod gpu_cull_cpu_parity;
mod indirect_fallback;
mod lod_monotonicity_proptest;
#[cfg(feature = "shader-authoring")]
mod shader_registry;
