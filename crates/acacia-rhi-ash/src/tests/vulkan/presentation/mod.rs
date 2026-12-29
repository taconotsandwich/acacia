mod window;

use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    AttachmentOps, BufferDataLayout, BufferDescriptor, BufferHandle, BufferReadback, BufferTextureCopyView,
    BufferUsages, Color, ColorAttachment, CommandPacket, CompositeAlphaMode, Extent3d, FrameOperation,
    GraphicsFeatures, LoadOp, MemoryIntent, ObjectHandle, OrderedSubmission, Origin3d, PresentMode,
    RenderPassDescriptor, RenderPassPacket, RhiDevice, SharedSurfaceTarget, StoreOp, SubmissionId,
    SurfaceConfiguration, SurfaceDescriptor, SurfaceFrame, SurfaceHandle, TextureAspect, TextureCopyView,
    TextureFormat, TextureUsages, TextureViewDescriptor, TransferCommand, TransferPacket,
};

use super::{
    device::VulkanDevice,
    live_device::live_adapter,
    submission::queue_wait_tests::{finishes_during_wait, submit_unsignaled},
    surface_types::FrameSubmissionState,
};
use window::XWindow;

fn acquire(device: &VulkanDevice, surface: SurfaceHandle) -> SurfaceFrame {
    match device.acquire_surface_frame(surface, Waker::noop()).unwrap() {
        Poll::Ready(frame) => frame,
        Poll::Pending => panic!("Vulkan acquisition is synchronous"),
    }
}

fn configured_surface(device: &VulkanDevice, window: XWindow) -> (SurfaceHandle, SurfaceConfiguration) {
    let surface = device
        .create_surface(SurfaceDescriptor {
            label: Some("live Vulkan presentation regression".into()),
            target: SharedSurfaceTarget::new(Arc::new(window)),
        })
        .unwrap();
    let capabilities = device.surface_capabilities(surface).unwrap();
    let format = [
        TextureFormat::Bgra8Unorm,
        TextureFormat::Rgba8Unorm,
        TextureFormat::Bgra8UnormSrgb,
        TextureFormat::Rgba8UnormSrgb,
    ]
    .into_iter()
    .find(|format| capabilities.formats.contains(format))
    .unwrap();
    let configuration = SurfaceConfiguration {
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        format,
        width: 64,
        height: 48,
        present_mode: PresentMode::Fifo,
        alpha_mode: CompositeAlphaMode::Opaque,
        desired_maximum_frame_latency: 2,
        view_formats: Vec::new(),
    };
    device.configure_surface(surface, &configuration).unwrap();
    (surface, configuration)
}

fn submission(operations: Vec<FrameOperation>) -> OrderedSubmission {
    OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations,
        }],
    }
}

fn clear(device: &VulkanDevice, frame: &SurfaceFrame, color: Color) -> FrameOperation<'static> {
    let view = device
        .create_texture_view(frame.texture, &TextureViewDescriptor::default())
        .unwrap();
    FrameOperation::Render(RenderPassPacket {
        descriptor: RenderPassDescriptor {
            label: None,
            color_attachments: vec![Some(ColorAttachment {
                view,
                resolve_target: None,
                ops: AttachmentOps {
                    load: LoadOp::Clear(color),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        },
        commands: Vec::new(),
    })
}

fn copy(frame: &SurfaceFrame, destination: BufferHandle) -> FrameOperation<'static> {
    FrameOperation::Transfer(TransferPacket {
        label: None,
        commands: vec![TransferCommand::CopyTextureToBuffer {
            source: TextureCopyView {
                texture: frame.texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            destination: BufferTextureCopyView {
                buffer: destination,
                layout: BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(48),
                },
            },
            size: Extent3d {
                width: 64,
                height: 48,
                depth_or_array_layers: 1,
            },
        }],
    })
}

fn assert_capture(device: &VulkanDevice, buffer: BufferHandle, after: SubmissionId, format: TextureFormat, red: bool) {
    let mut future = device.read_buffer(BufferReadback {
        buffer,
        range: 0..64 * 48 * 4,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
        panic!("Vulkan readback completes in one poll");
    };
    let bytes = bytes.unwrap();
    let bgra = matches!(format, TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb);
    let expected = if !red {
        [0, 255, 0, 255]
    } else if bgra {
        [0, 0, 255, 255]
    } else {
        [255, 0, 0, 255]
    };
    assert_eq!(bytes.len(), 64 * 48 * 4);
    assert!(
        bytes.as_chunks::<4>().0.iter().all(|pixel| *pixel == expected),
        "capture reads the rendered frame before its final presentation transition: {:?}",
        &bytes[..4]
    );
}

#[test]
fn live_surface_renders_captures_presents_and_reuses_acquired_images() {
    let Some(window) = XWindow::open() else {
        return;
    };
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let (surface, configuration) = configured_surface(&device, window);
    let readback = device
        .create_buffer(&BufferDescriptor {
            label: None,
            size: 64 * 48 * 4,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            memory: MemoryIntent::CpuReadback,
        })
        .unwrap();
    for index in 0..18 {
        let frame = acquire(&device, surface);
        let texture = frame.texture;
        let red = index % 2 == 0;
        let render = clear(
            &device,
            &frame,
            Color {
                r: if red { 1.0 } else { 0.0 },
                g: if red { 0.0 } else { 1.0 },
                b: 0.0,
                a: 1.0,
            },
        );
        match index % 3 {
            0 => {
                device
                    .submit_with_present(submission(vec![render]), &[frame.token])
                    .unwrap();
                assert!(device.submit(submission(vec![copy(&frame, readback)])).is_err());
            }
            1 => {
                device.submit(submission(vec![render])).unwrap();
                let after = device
                    .submit_with_present(submission(vec![copy(&frame, readback)]), &[frame.token])
                    .unwrap();
                assert_capture(&device, readback, after, configuration.format, red);
            }
            _ => {
                device.submit(submission(vec![render])).unwrap();
            }
        }
        device.present_surface_frame(frame).unwrap();
        assert!(
            device
                .create_texture_view(texture, &TextureViewDescriptor::default())
                .is_err(),
            "present retires the acquired texture and its transient views"
        );
    }
    // Empty presentation and discard must also consume acquisition without leaving a semaphore
    // wait or a retired image behind. Discard requires swapchain recreation in core Vulkan.
    device.present_surface_frame(acquire(&device, surface)).unwrap();
    device.discard_surface_frame(acquire(&device, surface)).unwrap();
    assert!(device.acquire_surface_frame(surface, Waker::noop()).is_err());
    device.configure_surface(surface, &configuration).unwrap();
    device.present_surface_frame(acquire(&device, surface)).unwrap();
    device.destroy(ObjectHandle::Buffer(readback)).unwrap();
    device.destroy(ObjectHandle::Surface(surface)).unwrap();
}

#[test]
fn live_two_surfaces_share_a_final_submission_and_retire_independently() {
    let Some(first_window) = XWindow::open() else {
        return;
    };
    let second_window = XWindow::open().unwrap();
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let (first, _) = configured_surface(&device, first_window);
    let (second, _) = configured_surface(&device, second_window);
    for _ in 0..4 {
        let left = acquire(&device, first);
        let right = acquire(&device, second);
        let operations = vec![
            clear(&device, &left, Color::BLACK),
            clear(&device, &right, Color::BLACK),
        ];
        device
            .submit_with_present(submission(operations), &[left.token, right.token])
            .unwrap();
        device.present_surface_frame(left).unwrap();
        device.present_surface_frame(right).unwrap();
    }
    device.destroy(ObjectHandle::Surface(first)).unwrap();
    device.destroy(ObjectHandle::Surface(second)).unwrap();
}

#[test]
fn live_other_threads_use_the_device_while_a_presented_frame_finishes() {
    let Some(window) = XWindow::open() else {
        return;
    };
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let (surface, _) = configured_surface(&device, window);
    let earlier_waits = device.fence_waits.load(std::sync::atomic::Ordering::SeqCst);

    let frame_0 = acquire(&device, surface);
    let render_0 = clear(&device, &frame_0, Color::BLACK);
    device
        .submit_with_present(submission(vec![render_0]), &[frame_0.token])
        .unwrap();
    let (held, fence) = submit_unsignaled(&device);
    device
        .surface_frames
        .submitted(frame_0.token, FrameSubmissionState::Ready(held));
    device.present_surface_frame(frame_0).unwrap();
    assert_eq!(
        device.fence_waits.load(std::sync::atomic::Ordering::SeqCst),
        earlier_waits,
        "presenting frame 0 must not wait on its own submission"
    );

    let frame_1 = acquire(&device, surface);
    let render_1 = clear(&device, &frame_1, Color::BLACK);
    device
        .submit_with_present(submission(vec![render_1]), &[frame_1.token])
        .unwrap();
    device.present_surface_frame(frame_1).unwrap();
    assert_eq!(
        device.fence_waits.load(std::sync::atomic::Ordering::SeqCst),
        earlier_waits,
        "presenting frame 1 must not wait while only two frames are in flight"
    );

    let frame_2 = acquire(&device, surface);
    let render_2 = clear(&device, &frame_2, Color::BLACK);
    device
        .submit_with_present(submission(vec![render_2]), &[frame_2.token])
        .unwrap();
    let (finished, presented) = finishes_during_wait(
        &device,
        fence,
        || device.present_surface_frame(frame_2),
        || {
            let buffer = device
                .create_buffer(&BufferDescriptor {
                    label: None,
                    size: 16,
                    usage: BufferUsages::COPY_DST,
                    memory: MemoryIntent::GpuOnly,
                })
                .unwrap();
            device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
        },
    );

    assert!(finished, "a resource waited for another thread's two-back present wait");
    presented.unwrap();
    device.destroy(ObjectHandle::Surface(surface)).unwrap();
}

#[test]
fn live_configure_surface_resizes_without_waiting_and_retires_old_swapchain() {
    let Some(window) = XWindow::open() else {
        return;
    };
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let (surface, mut configuration) = configured_surface(&device, window);
    let frame = acquire(&device, surface);
    let render = clear(&device, &frame, Color::BLACK);
    device
        .submit_with_present(submission(vec![render]), &[frame.token])
        .unwrap();
    let (held, fence) = submit_unsignaled(&device);
    device
        .surface_frames
        .submitted(frame.token, FrameSubmissionState::Ready(held));
    device.present_surface_frame(frame).unwrap();

    let (old_last_submission, slot_last_submission) = {
        let surfaces = crate::vulkan::device::lock(&device.surfaces);
        let configured = surfaces.get(surface).unwrap().configuration.as_ref().unwrap();
        (
            configured.last_submission,
            configured.acquire_semaphores[0].last_submission,
        )
    };
    assert_eq!(old_last_submission, Some(held));
    assert_eq!(slot_last_submission, Some(held));

    let waits_before = device.fence_waits.load(std::sync::atomic::Ordering::SeqCst);
    configuration.width = 96;
    configuration.height = 64;
    device.configure_surface(surface, &configuration).unwrap();
    assert_eq!(
        device.fence_waits.load(std::sync::atomic::Ordering::SeqCst),
        waits_before,
        "resizing must not wait on fences"
    );
    assert_eq!(
        crate::vulkan::device::lock(&device.surfaces)
            .get(surface)
            .unwrap()
            .retired_swapchains
            .len(),
        1,
        "in-flight old swapchain must remain alive until a later submission finishes"
    );

    // SAFETY: fence was registered by submit_unsignaled and no other thread uses the queue.
    unsafe { device.owner.raw().queue_submit(device.owner.queue(), &[], fence) }.unwrap();
    device.poll(acacia_rhi::PollMode::WaitFor(held)).unwrap();
    let next = acquire(&device, surface);
    assert_eq!(
        crate::vulkan::device::lock(&device.surfaces)
            .get(surface)
            .unwrap()
            .retired_swapchains
            .len(),
        1,
        "retired swapchain must wait for a strictly later submission"
    );
    device.present_surface_frame(next).unwrap();
    let later = device
        .submit(OrderedSubmission {
            label: None,
            packets: Vec::new(),
        })
        .unwrap();
    device.poll(acacia_rhi::PollMode::WaitFor(later)).unwrap();
    let final_frame = acquire(&device, surface);
    assert!(
        crate::vulkan::device::lock(&device.surfaces)
            .get(surface)
            .unwrap()
            .retired_swapchains
            .is_empty(),
        "retired swapchain must drop once a later submission completes"
    );
    device.present_surface_frame(final_frame).unwrap();
    device.destroy(ObjectHandle::Surface(surface)).unwrap();
}

#[cfg(debug_assertions)]
fn create_transient_bind_group(
    device: &VulkanDevice,
    label: &str,
) -> (
    acacia_rhi::BufferHandle,
    acacia_rhi::BindGroupLayoutHandle,
    acacia_rhi::BindGroupHandle,
) {
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some(format!("{label} buffer")),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout(&acacia_rhi::BindGroupLayoutDescriptor {
            label: Some(format!("{label} layout")),
            entries: vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(64),
                },
                count: None,
            }],
        })
        .unwrap();
    let group = device
        .create_bind_group(&acacia_rhi::BindGroupDescriptor {
            label: Some(label.to_owned()),
            layout,
            entries: vec![acacia_rhi::BindGroupEntry {
                binding: 0,
                resource: acacia_rhi::BindingResource::Buffer(acacia_rhi::BufferBinding {
                    buffer,
                    offset: 0,
                    size: None,
                }),
            }],
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
        })
        .unwrap();
    (buffer, layout, group)
}

#[cfg(debug_assertions)]
#[test]
fn live_multiple_surfaces_uncompleted_frames_past_six_advances_do_not_panic() {
    let Some(w0) = XWindow::open() else {
        return;
    };
    let windows = [
        w0,
        XWindow::open().unwrap(),
        XWindow::open().unwrap(),
        XWindow::open().unwrap(),
    ];
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let surfaces: Vec<_> = windows
        .into_iter()
        .map(|window| configured_surface(&device, window).0)
        .collect();
    let (buffer, layout, in_flight) = create_transient_bind_group(&device, "window_a_frame_1");
    let (_blocker_id, blocker_fence) =
        super::submission::queue_wait_tests::submit_unsignaled_with_bind_group(&device, in_flight);
    device.destroy(ObjectHandle::BindGroup(in_flight)).unwrap();

    // Four surfaces with two presents in flight each: 8 advances (> 6) while nothing has completed.
    let mut last_id = None;
    for _round in 0..2 {
        for &surface in &surfaces {
            let frame = acquire(&device, surface);
            let render = clear(&device, &frame, Color::BLACK);
            let id = device
                .submit_with_present(submission(vec![render]), &[frame.token])
                .unwrap();
            last_id = Some(id);
            device.present_surface_frame(frame).unwrap();
        }
    }

    super::submission::queue_wait_tests::signal(&device, blocker_fence);
    device.poll(acacia_rhi::PollMode::WaitFor(last_id.unwrap())).unwrap();
    for surface in surfaces {
        device.destroy(ObjectHandle::Surface(surface)).unwrap();
    }
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "leaked_multi_surface_transient")]
fn live_stale_transient_kept_across_multiple_surfaces_panics_naming_label() {
    let Some(w0) = XWindow::open() else {
        panic!("leaked_multi_surface_transient (skipped without X11)");
    };
    let windows = [w0, XWindow::open().unwrap(), XWindow::open().unwrap()];
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        panic!("leaked_multi_surface_transient (skipped without adapter)");
    };
    let surfaces: Vec<_> = windows
        .into_iter()
        .map(|window| configured_surface(&device, window).0)
        .collect();
    let (_buffer, _layout, _leaked) = create_transient_bind_group(&device, "leaked_multi_surface_transient");

    let mut last_id = None;
    for _round in 0..4 {
        for &surface in &surfaces {
            let frame = acquire(&device, surface);
            let render = clear(&device, &frame, Color::BLACK);
            let id = device
                .submit_with_present(submission(vec![render]), &[frame.token])
                .unwrap();
            last_id = Some(id);
            device.present_surface_frame(frame).unwrap();
        }
    }
    if let Some(id) = last_id {
        let _ = device.poll(acacia_rhi::PollMode::WaitFor(id));
    }
}
