//! Vulkan Video capability queries shared by the Vulkan-capable RHI backends.
//!
//! `acacia-rhi-ash` drives Vulkan directly and `acacia-rhi-wgpu` borrows the
//! Vulkan device wgpu owns; both answer `RhiDevice::video_decode_profile_support`
//! with the probe here. It sits below the backends so that neither links the
//! other: a release player links exactly one backend crate, and the build's
//! release-graph guard rejects a second one.

use acacia_rhi::{BackendId, Fact, RhiError, RhiResult, VideoDecodeProfile};
use acacia_vulkan_host::{
    has_av1_video_decode_queue, has_extension, is_unsupported_video_profile_result,
    query_av1_video_capabilities, video_queue_dependencies_available,
};
use ash::vk;

/// Query a video decode profile on an existing Vulkan physical device.
///
/// # Safety
///
/// `physical_device` must belong to `instance`, both handles must remain live
/// for the call, and `api_version` must not exceed the API version available
/// from their loader and physical device.
pub unsafe fn video_decode_profile_support(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
    profile: VideoDecodeProfile,
) -> RhiResult<Fact<bool>> {
    let api_version = api_version.min(vk::API_VERSION_1_3);
    match profile {
        VideoDecodeProfile::Av1Main8Bit420 => {
            av1_video_decode_support(entry, instance, physical_device, api_version)
        }
    }
}

/// The caller upholds `video_decode_profile_support`'s safety contract.
fn av1_video_decode_support(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
) -> RhiResult<Fact<bool>> {
    // SAFETY: the physical device belongs to this live instance and ash owns
    // the temporary extension-property storage.
    let extensions = unsafe { instance.enumerate_device_extension_properties(physical_device) }
        .map_err(|error| backend_error("enumerate Vulkan video decode extensions", error))?;
    // SAFETY: the physical device belongs to this live Vulkan 1.1 instance.
    let synchronization2 = has_extension(&extensions, ash::khr::synchronization2::NAME);
    if !video_queue_dependencies_available(api_version, synchronization2)
        || !has_extension(&extensions, ash::khr::video_queue::NAME)
        || !has_extension(&extensions, ash::khr::video_decode_queue::NAME)
        || !has_extension(&extensions, ash::khr::video_decode_av1::NAME)
        // SAFETY: the physical device belongs to this live Vulkan 1.1 instance.
        || !unsafe { has_av1_video_decode_queue(instance, physical_device) }
    {
        return Ok(Fact::exact(false));
    }

    // SAFETY: the physical device belongs to this live instance, per the
    // caller's contract.
    profile_result(
        unsafe { query_av1_video_capabilities(entry, instance, physical_device) }.map(|_| ()),
    )
}

fn profile_result(result: Result<(), vk::Result>) -> RhiResult<Fact<bool>> {
    match result {
        Ok(()) => Ok(Fact::exact(true)),
        Err(result) if is_unsupported_video_profile_result(result) => Ok(Fact::exact(false)),
        Err(result) => Err(backend_error(
            "query Vulkan AV1 video decode capabilities",
            result,
        )),
    }
}

/// The backend error the RHI reports for a failed Vulkan call, in the shape
/// the ash backend gives its own Vulkan errors.
fn backend_error(operation: &'static str, error: vk::Result) -> RhiError {
    RhiError::Backend {
        backend: BackendId::VULKAN,
        code: format!("{error:?}"),
        message: format!("{operation}: {error}"),
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
