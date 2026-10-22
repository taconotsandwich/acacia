//! AV1 hardware decoding through `VK_KHR_video_decode_av1`.
//!
//! The backend parses AV1 OBUs itself because Vulkan Video accepts decoded
//! slice metadata rather than parsing a compressed elementary stream. It uses
//! the Vulkan logical device already owned by Acacia's renderer, which only
//! the native Vulkan backend of Linux and Windows exposes.
//!
//! macOS has no Vulkan driver that decodes video; VideoToolbox decodes there.
#![cfg(any(target_os = "linux", target_os = "windows"))]

mod av1;
mod backend;
mod barrier;
mod decoder;
mod probe;
mod session;

pub use backend::VulkanBackend;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
