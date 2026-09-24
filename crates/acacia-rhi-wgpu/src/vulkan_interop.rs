//! Read-only Vulkan capability interop for portable RHI adapters.

use acacia_rhi::{Fact, RhiResult, VideoDecodeProfile};

#[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
pub(crate) fn query_video_decode_profile_support(
    adapter: &wgpu::Adapter,
    profile: VideoDecodeProfile,
) -> RhiResult<Fact<bool>> {
    // SAFETY: the returned guard is borrowed only for a synchronous,
    // side-effect-free physical-device capability query. No HAL object or raw
    // Vulkan handle is retained or destroyed.
    let Some(adapter) = (unsafe { adapter.as_hal::<wgpu::hal::api::Vulkan>() }) else {
        return Ok(Fact::unavailable());
    };
    let instance = adapter.shared_instance();
    let api_version = instance.instance_api_version().min(
        adapter
            .physical_device_capabilities()
            .properties()
            .api_version,
    );
    // SAFETY: all handles and the available API version come from this live
    // HAL adapter and are borrowed only for the synchronous query.
    unsafe {
        acacia_vulkan_video_capabilities::video_decode_profile_support(
            instance.entry(),
            instance.raw_instance(),
            adapter.raw_physical_device(),
            api_version,
            profile,
        )
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "windows")))]
pub(crate) fn query_video_decode_profile_support(
    _adapter: &wgpu::Adapter,
    _profile: VideoDecodeProfile,
) -> RhiResult<Fact<bool>> {
    Ok(Fact::unavailable())
}
