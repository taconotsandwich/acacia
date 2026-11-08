use std::ptr::NonNull;

use acacia_rhi::{
    Extent3d, MemoryIntent, RhiError, SharedMemoryHandle, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages,
};
use objc2_metal::{MTLCopyAllDevices, MTLDevice, MTLOrigin, MTLRegion, MTLSize, MTLTexture};

use super::ExportedLayout;
use crate::macos::{capabilities::adapter_info, device::MetalDevice};

const WIDTH: u32 = 8;
const HEIGHT: u32 = 4;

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

fn frame(width: u32) -> TextureDescriptor {
    TextureDescriptor {
        label: Some("shared frame".to_string()),
        size: Extent3d {
            width,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

fn layout() -> ExportedLayout {
    let descriptor = frame(WIDTH);
    ExportedLayout {
        registry_id: 41,
        width: WIDTH,
        height: HEIGHT,
        format: descriptor.format.stable_code(),
        usage: descriptor.usage.bits(),
    }
}

fn region() -> MTLRegion {
    MTLRegion {
        origin: MTLOrigin { x: 0, y: 0, z: 0 },
        size: MTLSize {
            width: WIDTH as usize,
            height: HEIGHT as usize,
            depth: 1,
        },
    }
}

#[test]
fn an_exported_layout_survives_the_trip_and_fits_the_same_descriptor() {
    let decoded = ExportedLayout::decode(&layout().encode()).expect("the layout decodes");

    assert_eq!(decoded, layout());
    decoded
        .check(41, &frame(WIDTH))
        .expect("the same device shows the surface as the same descriptor");
}

#[test]
fn a_surface_from_another_device_is_refused_as_unsupported() {
    let refused = layout().check(42, &frame(WIDTH));

    assert!(matches!(refused, Err(RhiError::Unsupported { .. })));
}

#[test]
fn a_surface_exported_for_another_descriptor_is_refused() {
    let refused = layout().check(41, &frame(WIDTH * 2));

    assert!(matches!(refused, Err(RhiError::InvalidDescriptor { .. })));
}

#[test]
fn bytes_another_backend_wrote_are_not_a_metal_layout() {
    let mut bytes = layout().encode();
    bytes[..4].copy_from_slice(b"AVK1");

    assert!(matches!(
        ExportedLayout::decode(&bytes),
        Err(RhiError::InvalidDescriptor { .. })
    ));
    assert!(matches!(
        ExportedLayout::decode(&layout().encode()[..20]),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

/// The exporting device hands a Mach send right over; the importing device looks the surface up
/// from it, so pixels one texture holds are the pixels the other reads.
#[test]
fn a_texture_another_device_imports_shows_the_same_pixels() {
    let exporter = open_device();
    let importer = open_device();
    let (exported, memory) = exporter
        .create_shared_texture_impl(&frame(WIDTH))
        .expect("Metal exported a shared texture");
    assert!(matches!(memory.handle, SharedMemoryHandle::MachPort(_)));
    let imported = importer
        .import_shared_texture_impl(&frame(WIDTH), memory)
        .expect("Metal imported the shared texture");

    let written: Vec<u8> = (0..WIDTH * HEIGHT * 4).map(|byte| byte as u8).collect();
    let row = WIDTH as usize * 4;
    {
        let textures = exporter.textures.lock();
        let texture = &textures
            .get(exported)
            .expect("the export is registered")
            .value
            .argument();
        // SAFETY: the bytes hold the whole region at `row` bytes per row.
        unsafe {
            texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                region(),
                0,
                NonNull::from(written.as_slice()).cast(),
                row,
            );
        }
    }
    let mut read = vec![0_u8; written.len()];
    {
        let textures = importer.textures.lock();
        let texture = &textures
            .get(imported)
            .expect("the import is registered")
            .value
            .argument();
        // SAFETY: the buffer holds the whole region at `row` bytes per row.
        unsafe {
            texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                NonNull::from(read.as_mut_slice()).cast(),
                row,
                region(),
                0,
            );
        }
    }

    assert_eq!(read, written);
}

#[test]
fn memory_is_imported_only_for_the_descriptor_it_was_exported_with() {
    let exporter = open_device();
    let importer = open_device();
    let (_, memory) = exporter
        .create_shared_texture_impl(&frame(WIDTH))
        .expect("Metal exported a shared texture");

    let refused = importer.import_shared_texture_impl(&frame(WIDTH * 2), memory);

    assert!(matches!(refused, Err(RhiError::InvalidDescriptor { .. })));
}
