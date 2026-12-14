use acacia_rhi::{
    Extent3d, GraphicsFeatures, MemoryIntent, ObjectHandle, RhiDevice, RhiError, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages,
};
use ash::vk;

use crate::vulkan::live_device::live_adapter;

use super::{
    opaque_fd::{DeviceIdentity, ExportedLayout, LAYOUT_TAG},
    resting_layout,
};

const IDENTITY: DeviceIdentity = DeviceIdentity {
    device_uuid: [1; vk::UUID_SIZE],
    driver_uuid: [2; vk::UUID_SIZE],
};

fn frame() -> TextureDescriptor {
    TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 1280,
            height: 720,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

fn exported(descriptor: &TextureDescriptor) -> ExportedLayout {
    ExportedLayout {
        tag: LAYOUT_TAG,
        device_uuid: IDENTITY.device_uuid,
        driver_uuid: IDENTITY.driver_uuid,
        allocation_size: 4 << 20,
        memory_type_index: 1,
        width: descriptor.size.width,
        height: descriptor.size.height,
        format: descriptor.format.stable_code(),
        usage: descriptor.usage.bits(),
    }
}

#[test]
fn an_exported_layout_survives_the_trip_and_fits_the_same_descriptor() {
    let layout = exported(&frame());
    let decoded = ExportedLayout::decode(&layout.encode()).unwrap();
    assert_eq!(decoded, layout);
    assert!(decoded.check(&IDENTITY, &frame()).is_ok());
}

#[test]
fn memory_from_another_device_or_driver_is_refused_as_unsupported() {
    let layout = exported(&frame());
    for identity in [
        DeviceIdentity {
            device_uuid: [9; vk::UUID_SIZE],
            ..IDENTITY
        },
        DeviceIdentity {
            driver_uuid: [9; vk::UUID_SIZE],
            ..IDENTITY
        },
    ] {
        assert!(matches!(
            layout.check(&identity, &frame()),
            Err(RhiError::Unsupported { .. })
        ));
    }
}

#[test]
fn memory_exported_for_another_descriptor_is_refused() {
    let layout = exported(&frame());
    let others = [
        TextureDescriptor {
            size: Extent3d {
                width: 1920,
                ..frame().size
            },
            ..frame()
        },
        TextureDescriptor {
            format: TextureFormat::Bgra8Unorm,
            ..frame()
        },
        TextureDescriptor {
            usage: TextureUsages::TEXTURE_BINDING,
            ..frame()
        },
    ];
    for descriptor in others {
        assert!(
            matches!(
                layout.check(&IDENTITY, &descriptor),
                Err(RhiError::InvalidDescriptor {
                    object: "shared texture",
                    ..
                })
            ),
            "{descriptor:?}"
        );
    }
}

#[test]
fn bytes_another_backend_wrote_are_not_a_vulkan_layout() {
    let mut foreign = exported(&frame());
    foreign.tag = *b"TEST";
    for bytes in [foreign.encode(), Vec::new(), vec![0xff; 3]] {
        assert!(matches!(
            ExportedLayout::decode(&bytes),
            Err(RhiError::InvalidDescriptor { .. })
        ));
    }
}

#[test]
fn a_sampled_shared_image_rests_ready_to_sample() {
    assert_eq!(
        resting_layout(TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING),
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
    assert_eq!(
        resting_layout(TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC),
        vk::ImageLayout::GENERAL
    );
}

#[test]
fn live_import_shared_texture_rejects_undersized_and_disallowed_memory_layouts() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let descriptor = frame();
    let (exported, memory) = device
        .create_shared_texture(&descriptor)
        .expect("live Vulkan device creates shared texture");
    let exported_layout = ExportedLayout::decode(&memory.layout).expect("exported layout decodes");

    let mut undersized = memory
        .try_clone()
        .expect("clone shared memory for undersized layout test");
    let mut small_layout = exported_layout.clone();
    small_layout.allocation_size = 1;
    undersized.layout = small_layout.encode();
    let error = device
        .import_shared_texture(&descriptor, undersized)
        .expect_err("undersized shared texture allocation fails import");
    assert!(
        matches!(
            error,
            RhiError::InvalidDescriptor {
                object: "shared texture",
                ..
            }
        ),
        "expected InvalidDescriptor for undersized layout, got {error:?}",
    );

    let mut bad_type = memory;
    let mut disallowed_layout = exported_layout;
    disallowed_layout.memory_type_index = 32;
    bad_type.layout = disallowed_layout.encode();
    let error = device
        .import_shared_texture(&descriptor, bad_type)
        .expect_err("disallowed shared texture memory type index fails import");
    assert!(
        matches!(
            error,
            RhiError::InvalidDescriptor {
                object: "shared texture",
                ..
            }
        ),
        "expected InvalidDescriptor for disallowed memory type, got {error:?}",
    );

    device
        .destroy(ObjectHandle::Texture(exported))
        .expect("destroy exported shared texture");
}
