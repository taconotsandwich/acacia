use acacia_rhi::{
    Extent3d, MemoryIntent, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use objc2_metal::{
    MTLCopyAllDevices, MTLDevice, MTLHazardTrackingMode, MTLResource, MTLStorageMode,
};

use crate::macos::{capabilities::adapter_info, device::MetalDevice};

fn open_device() -> MetalDevice {
    let devices = MTLCopyAllDevices();
    let native = devices
        .iter()
        .next()
        .expect("this host exposes a Metal device");
    let info = adapter_info(0, &native);
    let queue = native
        .newCommandQueue()
        .expect("Metal allocated a command queue");
    MetalDevice::new(native, queue, info)
}

/// A producer renders into a texture that a consumer then samples on the same
/// queue, with no fence or event between them. That is only ordered while
/// Metal tracks the texture's hazards, and the frame stays on the GPU only
/// while its storage is private.
#[test]
fn a_sampled_attachment_texture_is_private_and_hazard_tracked() {
    let device = open_device();
    let texture = device
        .create_texture_impl(&TextureDescriptor {
            label: Some("sampled attachment".to_string()),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .expect("Metal allocated the texture");
    let textures = device.textures.lock();
    let native = &textures
        .get(texture)
        .expect("the texture remains registered")
        .value
        .argument();
    eprintln!(
        "sampled attachment: storage {:?}, hazard tracking {:?}",
        native.storageMode(),
        native.hazardTrackingMode()
    );
    assert_eq!(native.storageMode(), MTLStorageMode::Private);
    assert_eq!(native.hazardTrackingMode(), MTLHazardTrackingMode::Tracked);
}
