use std::sync::Arc;

use acacia_rhi::{Fact, GraphicsFeatures, RhiDevice, VideoDecodeProfile};
use acacia_vulkan_host::{AV1_DECODE_EXTENSIONS, VideoQueueFamily, video_queue_families};
use ash::vk;

use super::VulkanInterop;
use crate::vulkan::live_device::live_adapters as gpu_or_skip;

/// The oracle is the device's own profile fact plus the queue families the
/// physical device reports, never the setup code under test.
#[test]
fn every_adapter_that_decodes_av1_opens_a_gated_video_decode_queue() {
    for (index, live) in gpu_or_skip().into_iter().enumerate() {
        let Some(device) = live.open(GraphicsFeatures::empty()) else {
            continue;
        };
        let owner: Arc<dyn RhiDevice> = Arc::new(device);
        let decodes = owner
            .video_decode_profile_support(VideoDecodeProfile::Av1Main8Bit420)
            .unwrap_or_else(|error| panic!("adapter {index} profile query failed: {error}"))
            == Fact::exact(true);
        let interop = VulkanInterop::from_rhi(Arc::clone(&owner)).expect("an ash device exposes its Vulkan handles");

        if decodes {
            let family = interop
                .queue_family_index()
                .unwrap_or_else(|| panic!("adapter {index} decodes AV1 but opened no decode queue"));
            let queue = interop.queue_index().expect("a recorded family has a queue index");
            // Video queue properties are defined only where the profile fact found
            // the video extensions, so only a decoding adapter is asked for them.
            // SAFETY: the interop retains the device that owns this instance
            // and its physical device.
            let families = unsafe { video_queue_families(interop.instance(), interop.physical_device()) };
            let reported = families[family as usize];
            assert!(reported.decodes_av1(), "adapter {index} family {family}");
            assert!(queue < reported.queue_count, "adapter {index} queue {queue}");
            let transfers = |family: &VideoQueueFamily| family.queue_flags.contains(vk::QueueFlags::TRANSFER);
            assert_eq!(
                transfers(&reported),
                families.iter().any(|family| family.decodes_av1() && transfers(family)),
                "adapter {index} opens a decode family that also transfers whenever one exists"
            );
            for extension in AV1_DECODE_EXTENSIONS {
                assert!(interop.has_device_extension(extension), "adapter {index} {extension:?}");
            }
            assert_eq!(
                interop.has_device_extension(ash::khr::synchronization2::NAME),
                interop.api_version() < vk::API_VERSION_1_3,
                "adapter {index} enables synchronization2 as an extension only below Vulkan 1.3"
            );
            assert_eq!(interop.with_video_queue(|queue| queue != vk::Queue::null()), Some(true));
        } else {
            assert_eq!(interop.queue_family_index(), None, "adapter {index}");
            assert_eq!(interop.queue_index(), None, "adapter {index}");
            assert_eq!(interop.with_video_queue(|_| ()), None, "adapter {index}");
            for extension in AV1_DECODE_EXTENSIONS {
                assert!(
                    !interop.has_device_extension(extension),
                    "adapter {index} {extension:?}"
                );
            }
        }
        eprintln!("adapter {index}: opens an AV1 decode queue: {decodes}");
    }
}

#[test]
fn the_interop_hands_out_the_device_it_was_taken_from() {
    let Some(device) = gpu_or_skip()
        .into_iter()
        .next()
        .and_then(|live| live.open(GraphicsFeatures::empty()))
    else {
        return;
    };
    let expected = device.owner.raw().handle();
    let render_queue = (device.owner.queue_family_index(), device.owner.queue());
    let owner: Arc<dyn RhiDevice> = Arc::new(device);
    let interop = VulkanInterop::from_rhi(Arc::clone(&owner)).expect("an ash device");
    assert_eq!(interop.device().handle(), expected);
    assert_eq!(interop.render_queue_family_index(), render_queue.0);
    assert_eq!(interop.with_render_queue(|queue| queue), Some(render_queue.1));
    assert!(interop.api_version() >= vk::API_VERSION_1_1);
    let clone = interop.clone();
    drop(owner);
    drop(interop);
    // The clone still owns the device, so its handles stay valid.
    // SAFETY: the clone retains the RHI device that owns this logical device.
    unsafe { clone.device().device_wait_idle() }.expect("the retained device is live");
}

/// The profile fact answers true only after the same capability query
/// succeeded, so every adapter it accepts must report usable AV1 limits. Every
/// other adapter is asked too: the extension guard must answer for it without
/// calling into a driver that lacks the extensions.
#[test]
fn every_adapter_that_decodes_av1_reports_its_decode_capabilities() {
    for (index, live) in gpu_or_skip().into_iter().enumerate() {
        let Some(device) = live.open(GraphicsFeatures::empty()) else {
            continue;
        };
        let owner: Arc<dyn RhiDevice> = Arc::new(device);
        let decodes = owner
            .video_decode_profile_support(VideoDecodeProfile::Av1Main8Bit420)
            .unwrap_or_else(|error| panic!("adapter {index} profile query failed: {error}"))
            == Fact::exact(true);
        let interop = VulkanInterop::from_rhi(owner).expect("an ash device");
        let answer = interop.av1_decode_capabilities();
        if !decodes {
            eprintln!(
                "adapter {index}: AV1 capabilities without decode support: {:?}",
                answer.err()
            );
            continue;
        }
        let capabilities = answer.unwrap_or_else(|result| panic!("adapter {index} capability query: {result:?}"));
        assert!(capabilities.max_dpb_slots > 0, "adapter {index}");
        assert!(
            capabilities.max_coded_extent.width >= capabilities.min_coded_extent.width
                && capabilities.max_coded_extent.height >= capabilities.min_coded_extent.height,
            "adapter {index} coded extents"
        );
        assert!(
            capabilities.decode_flags.intersects(
                vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_COINCIDE
                    | vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_DISTINCT
            ),
            "adapter {index} reports a decode output mode"
        );
    }
}

#[test]
fn interop_exposes_texture_image_and_queues_video_frame_sync() {
    use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureHandle, TextureUsages};
    use ash::vk::Handle as _;

    let Some(device) = gpu_or_skip()
        .into_iter()
        .next()
        .and_then(|live| live.open(GraphicsFeatures::empty()))
    else {
        return;
    };
    let texture = device
        .create_texture(&TextureDescriptor::new(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        ))
        .expect("create vulkan texture");
    let owner: Arc<dyn RhiDevice> = Arc::new(device);
    let interop = VulkanInterop::from_rhi(Arc::clone(&owner)).expect("an ash device");

    let image = interop.texture_image(texture).expect("owned texture exposes vk::Image");
    assert_ne!(image, vk::Image::null());
    let missing = TextureHandle::from_parts(999_999, 1).expect("invalid handle");
    assert_eq!(interop.texture_image(missing), None);

    let sem1 = vk::Semaphore::from_raw(11);
    let sem2 = vk::Semaphore::from_raw(22);
    assert_eq!(interop.queue_video_frame_sync(texture, Some(sem1), Some(0), None), None);
    assert_eq!(
        interop.queue_video_frame_sync(texture, Some(sem2), Some(0), None),
        Some(sem1)
    );
    owner.destroy(acacia_rhi::ObjectHandle::Texture(texture)).ok();
}
