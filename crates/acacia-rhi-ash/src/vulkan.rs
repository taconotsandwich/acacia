mod adapter;
mod allocation;
mod barriers;
mod bindings;
mod compute;
mod device;
mod device_rhi;
mod device_setup;
mod direct_writes;
mod error;
mod factory;
mod features;
mod formats;
mod image;
mod instance;
mod interop;
mod limits;
#[cfg(test)]
#[path = "tests/vulkan/live_device/mod.rs"]
mod live_device;
mod mappings;
mod memory;
#[cfg(test)]
#[path = "tests/vulkan/memory_fixtures/mod.rs"]
mod memory_fixtures;
mod pass_state;
mod pipeline_mappings;
mod pipeline_validation;
mod pipelines;
mod queries;
mod readback;
mod recording;
mod render;
mod render_attachments;
mod render_pipeline_validation;
mod render_pipelines;
mod resolver;
mod resources;
pub(crate) mod shader_interfaces;
pub(crate) mod shader_reflection;
mod shaders;
mod sharing;
mod staging;
mod submission;
mod submission_lifetime;
#[cfg(test)]
#[path = "tests/vulkan/submission_tests/mod.rs"]
mod submission_tests;
mod surface;
mod surface_config;
mod surface_mappings;
mod surface_platform;
mod surface_submission;
mod surface_types;
mod transfer;
mod transfer_layout;
mod video_capabilities;
mod video_decode_queue;

pub use factory::AshBackendFactory;
pub use interop::VulkanInterop;

#[cfg(all(test, target_os = "linux"))]
#[path = "tests/vulkan/presentation/mod.rs"]
mod presentation_tests;
pub use video_capabilities::{Av1DecodeCapabilities, video_decode_profile_support};
