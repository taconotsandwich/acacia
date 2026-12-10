use std::{
    future::Future,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferReadback, BufferTextureCopyView, BufferUsages, CommandPacket, Extent3d,
    FrameOperation, GraphicsFeatures, MemoryIntent, ObjectHandle, ObjectKind, OrderedSubmission, Origin3d, RhiDevice,
    RhiError, SamplerDescriptor, TextureAspect, TextureCopyView, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDescriptor, TransferCommand, TransferPacket,
};

use super::should_retry_transient;
use crate::vulkan::live_device::live_adapter;

#[test]
fn transient_retry_preserves_device_loss() {
    assert!(!should_retry_transient(&RhiError::DeviceLost {
        reason: "lost".to_string(),
    }));
    assert!(should_retry_transient(&RhiError::ResourceExhausted {
        reason: "lazy allocation unavailable".to_string(),
    }));
}

#[test]
fn live_resources_create_destroy_and_cascade_views() {
    let Some(live) = live_adapter() else {
        return;
    };
    if !live.adapter.capabilities.formats.iter().any(|capabilities| {
        capabilities.format == TextureFormat::Rgba8Unorm
            && capabilities.allowed_usages.contains(TextureUsages::TEXTURE_BINDING)
    }) {
        return;
    }
    let Some(device) = live.open(GraphicsFeatures::empty()) else {
        return;
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("live buffer".into()),
            size: 64,
            usage: BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("buffer creation succeeds");
    let texture = device
        .create_texture(&TextureDescriptor {
            label: Some("live texture".into()),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .expect("texture creation succeeds");
    let view = device
        .create_texture_view(texture, &TextureViewDescriptor::default())
        .expect("texture-view creation succeeds");
    let sampler = device
        .create_sampler(&SamplerDescriptor::default())
        .expect("sampler creation succeeds");

    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    assert!(matches!(
        device.destroy(ObjectHandle::TextureView(view)),
        Err(RhiError::InvalidHandle {
            kind: ObjectKind::TextureView,
            ..
        })
    ));
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
    device.destroy(ObjectHandle::Sampler(sampler)).unwrap();
}

#[test]
fn live_two_plane_texture_round_trips_each_plane_and_views_it_as_that_plane() {
    let Some(live) = live_adapter() else {
        return;
    };
    let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
    if !live
        .adapter
        .capabilities
        .formats
        .iter()
        .any(|capabilities| capabilities.format == TextureFormat::Nv12 && capabilities.allowed_usages.contains(usage))
    {
        return;
    }
    let Some(device) = live.open(GraphicsFeatures::empty()) else {
        return;
    };
    let texture = device
        .create_texture(&TextureDescriptor {
            label: Some("live two-plane texture".into()),
            size: Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Nv12,
            usage,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        })
        .expect("two-plane texture creation succeeds");
    let readback = device
        .create_buffer(&BufferDescriptor {
            label: Some("live two-plane readback".into()),
            size: 3_072,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .expect("readback buffer creation succeeds");
    // Eight rows of eight luma bytes, then four rows of four interleaved
    // chroma pairs: each plane at its own extent, eight bytes a row.
    let luma: Vec<u8> = (0..64).collect();
    let chroma: Vec<u8> = (100..132).collect();
    let plane = |aspect| TextureCopyView {
        texture,
        mip_level: 0,
        origin: Origin3d::default(),
        aspect,
    };
    let extent = |side| Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: 1,
    };
    let tight = BufferDataLayout {
        offset: 0,
        bytes_per_row: Some(8),
        rows_per_image: None,
    };
    let out = |offset| BufferTextureCopyView {
        buffer: readback,
        layout: BufferDataLayout {
            offset,
            bytes_per_row: Some(256),
            rows_per_image: None,
        },
    };
    let after = device
        .submit(OrderedSubmission {
            label: Some("live two-plane round trip".into()),
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: vec![
                        TransferCommand::WriteTexture {
                            destination: plane(TextureAspect::Plane0),
                            layout: tight,
                            size: extent(8),
                            data: luma.clone().into(),
                        },
                        TransferCommand::WriteTexture {
                            destination: plane(TextureAspect::Plane1),
                            layout: tight,
                            size: extent(4),
                            data: chroma.clone().into(),
                        },
                        TransferCommand::CopyTextureToBuffer {
                            source: plane(TextureAspect::Plane0),
                            destination: out(0),
                            size: extent(8),
                        },
                        TransferCommand::CopyTextureToBuffer {
                            source: plane(TextureAspect::Plane1),
                            destination: out(2_048),
                            size: extent(4),
                        },
                    ],
                })],
            }],
        })
        .expect("two-plane round trip submits");
    let mut future = device.read_buffer(BufferReadback {
        buffer: readback,
        range: 0..3_072,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
        panic!("Vulkan readback completes in its first poll");
    };
    let bytes = bytes.expect("two-plane readback succeeds");
    drop(future);
    for row in 0..8 {
        assert_eq!(
            bytes[row * 256..row * 256 + 8],
            luma[row * 8..row * 8 + 8],
            "luma row {row}"
        );
    }
    for row in 0..4 {
        let start = 2_048 + row * 256;
        assert_eq!(
            bytes[start..start + 8],
            chroma[row * 8..row * 8 + 8],
            "chroma row {row}"
        );
    }

    let view = |aspect, format| TextureViewDescriptor {
        aspect,
        format,
        ..TextureViewDescriptor::default()
    };
    let luma_view = device
        .create_texture_view(texture, &view(TextureAspect::Plane0, None))
        .expect("luma plane view creation succeeds");
    let chroma_view = device
        .create_texture_view(texture, &view(TextureAspect::Plane1, Some(TextureFormat::Rg8Unorm)))
        .expect("chroma plane view creation succeeds");
    assert!(
        device
            .create_texture_view(texture, &view(TextureAspect::All, None))
            .is_err()
    );

    device.destroy(ObjectHandle::TextureView(luma_view)).unwrap();
    device.destroy(ObjectHandle::TextureView(chroma_view)).unwrap();
    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    device.destroy(ObjectHandle::Buffer(readback)).unwrap();
}
