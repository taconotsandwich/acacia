use std::time::{Duration, Instant};

use acacia_gpu::{BufferPool, BufferStore, GpuTextureId, TexturePool};
use acacia_rhi::Color;

use super::*;
use crate::frame_target::{FrameTargetDescriptor, FrameTargetKind};
use crate::{AcaciaRenderer, RenderOutputDescriptor, drive_render_pipeline, engine::RhiRenderGraph};

const WIDTH: u32 = 5;
const HEIGHT: u32 = 3;

/// A clear colour every 8-bit format stores exactly, unconverted.
const CLEAR: Color = Color {
    r: 1.0,
    g: 0.0,
    b: 51.0 / 255.0,
    a: 1.0,
};
const CLEAR_RGBA: [u8; 4] = [255, 0, 51, 255];

fn capture_world() -> World {
    let mut world = World::new();
    install_screen_capture(&mut world);
    world
}

fn request(world: &mut World) -> ReadbackHandle {
    let mut readbacks = world.remove_resource::<ReadbackRegistry>().unwrap();
    let handle = world.resource_mut::<ScreenCaptureRequests>().request(&mut readbacks);
    world.insert_resource(readbacks);
    handle
}

fn status(world: &World, handle: ReadbackHandle) -> Option<ReadbackStatus> {
    world.resource::<ReadbackRegistry>().status(handle)
}

fn waiting(world: &World) -> bool {
    world.resource::<ScreenCaptureRequests>().is_waiting()
}

/// A swapchain target that rendered a frame but whose texture no store
/// holds, so it cannot be copied.
fn rendered_swapchain() -> FrameTarget {
    let target = FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        WIDTH,
        HEIGHT,
        TextureFormat::Bgra8UnormSrgb,
    );
    target.record_rendered();
    target
}

#[test]
fn installing_keeps_the_resources_already_there() {
    let mut world = capture_world();
    let handle = request(&mut world);

    install_screen_capture(&mut world);

    assert!(waiting(&world));
    assert_eq!(status(&world, handle), Some(ReadbackStatus::Pending));
}

#[test]
fn a_frame_off_the_screen_or_not_rendered_leaves_requests_waiting() {
    let mut world = capture_world();
    let handle = request(&mut world);
    let off_screen = rendered_swapchain().off_screen();
    let not_rendered = FrameTarget::imported(
        FrameTargetKind::Swapchain,
        GpuTextureId::PLACEHOLDER,
        WIDTH,
        HEIGHT,
        TextureFormat::Bgra8UnormSrgb,
    );
    let editor = FrameTarget::imported(
        FrameTargetKind::EditorViewport,
        GpuTextureId::PLACEHOLDER,
        WIDTH,
        HEIGHT,
        TextureFormat::Rgba8UnormSrgb,
    );
    editor.record_rendered();

    for target in [&off_screen, &not_rendered, &editor, &off_screen] {
        capture_screen(&mut world, target);
    }

    assert!(waiting(&world));
    assert_eq!(status(&world, handle), Some(ReadbackStatus::Pending));
}

#[test]
fn a_screen_that_cannot_be_copied_fails_requests_on_their_second_frame() {
    let mut world = capture_world();
    let first = request(&mut world);
    let target = rendered_swapchain();

    capture_screen(&mut world, &target);
    let second = request(&mut world);
    assert_eq!(status(&world, first), Some(ReadbackStatus::Pending));

    capture_screen(&mut world, &target);
    assert_eq!(
        status(&world, first),
        Some(ReadbackStatus::Failed(ReadbackError::ScreenNotCopyable))
    );
    assert_eq!(
        status(&world, second),
        Some(ReadbackStatus::Pending),
        "a request met its first uncopyable frame"
    );

    capture_screen(&mut world, &target);
    assert_eq!(
        status(&world, second),
        Some(ReadbackStatus::Failed(ReadbackError::ScreenNotCopyable))
    );
    assert!(!waiting(&world));
}

#[test]
fn released_requests_stop_waiting() {
    let mut world = capture_world();
    let handle = request(&mut world);
    assert!(world.resource_mut::<ReadbackRegistry>().release(handle));

    capture_screen(&mut world, &rendered_swapchain());

    assert!(!waiting(&world));
}

#[test]
fn dropped_requests_are_released_before_capture_and_in_post_render() {
    let mut world = capture_world();
    let pending = request(&mut world);
    world.resource::<ReadbackRegistry>().dropped_handles().push(pending);

    capture_screen(&mut world, &rendered_swapchain());

    assert!(!waiting(&world));
    assert_eq!(status(&world, pending), None);

    let finished = request(&mut world);
    assert!(
        world
            .resource_mut::<ReadbackRegistry>()
            .complete_image(finished, (1, 1), vec![1, 2, 3, 4])
    );
    world.resource::<ReadbackRegistry>().dropped_handles().push(finished);
    drain_dropped_readbacks_system(&mut world);
    assert_eq!(status(&world, finished), None);
    assert!(!waiting(&world));

    let headless_pending = request(&mut world);
    assert!(waiting(&world));
    world
        .resource::<ReadbackRegistry>()
        .dropped_handles()
        .push(headless_pending);
    drain_dropped_readbacks_system(&mut world);
    assert_eq!(status(&world, headless_pending), None);
    assert!(!waiting(&world));

    let pre_drained = request(&mut world);
    assert!(waiting(&world));
    assert!(world.resource_mut::<ReadbackRegistry>().release(pre_drained));
    drain_dropped_readbacks_system(&mut world);
    assert!(!waiting(&world));
}

/// A world that renders `descriptor`'s target on `gpu` with an empty
/// pipeline, which clears it.
fn render_world(gpu: GpuDevice, descriptor: &FrameTargetDescriptor) -> World {
    let mut world = capture_world();
    let mut textures = TextureStore::new();
    let target = descriptor.create(&gpu, &mut textures);
    world.insert_resource(target);
    world.insert_resource(textures);
    world.insert_resource(BufferStore::new());
    world.insert_resource(BufferPool::new());
    world.insert_resource(TexturePool::new());
    world.insert_resource(RhiRenderGraph::new(WIDTH, HEIGHT));
    world.insert_resource(AcaciaRenderer::new());
    crate::config::assemble_renderers(&mut world, &acacia_loader::RendererManifest::default()).unwrap();
    world.insert_resource(gpu);
    world
}

/// Render one frame cleared to [`CLEAR`] through the driver.
fn render_frame(world: &mut World) {
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(
                world,
                RenderOutputDescriptor {
                    color_clear: Some(CLEAR),
                    ..Default::default()
                },
            );
        },
    );
    let target = world.resource::<FrameTarget>();
    target.render_result().unwrap();
}

/// Poll `handle` until its worker finishes or a generous deadline passes.
fn poll_until_finished(world: &mut World, handle: ReadbackHandle) -> ReadbackStatus {
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        let status = world
            .resource_mut::<ReadbackRegistry>()
            .poll(handle, Some(&gpu))
            .unwrap();
        if status != ReadbackStatus::Pending || Instant::now() >= deadline {
            break status;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    world.insert_resource(gpu);
    status
}

/// Render one frame of `format` with a capture waiting, and return the
/// capture's pixels once it has read back at the frame's size.
fn capture_of(format: TextureFormat) -> Option<Vec<u8>> {
    let gpu = acacia_gpu_test_support::linked_gpu()?;
    let descriptor =
        FrameTargetDescriptor::new(FrameTargetKind::Test, "capture", WIDTH, HEIGHT, format).with_debug_readback();
    let mut world = render_world(gpu, &descriptor);
    let handle = request(&mut world);

    render_frame(&mut world);

    assert!(!waiting(&world), "the frame took the request");
    assert_eq!(poll_until_finished(&mut world, handle), ReadbackStatus::Done);
    let readbacks = world.resource::<ReadbackRegistry>();
    assert_eq!(readbacks.image_size(handle), Ok((WIDTH, HEIGHT)));
    Some(readbacks.get_data(handle).unwrap().to_vec())
}

#[test]
fn a_capture_reads_the_rendered_frame_back_as_tight_rgba_rows() {
    let Some(pixels) = capture_of(TextureFormat::Rgba8Unorm) else {
        return;
    };

    assert_eq!(pixels, CLEAR_RGBA.repeat((WIDTH * HEIGHT) as usize));
}

#[test]
fn a_capture_of_a_bgra_frame_reads_back_as_rgba() {
    let Some(pixels) = capture_of(TextureFormat::Bgra8Unorm) else {
        return;
    };

    assert_eq!(pixels, CLEAR_RGBA.repeat((WIDTH * HEIGHT) as usize));
}

#[test]
fn a_rendered_frame_without_copy_source_fails_the_capture_a_frame_later() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let descriptor = FrameTargetDescriptor::new(
        FrameTargetKind::Test,
        "uncopyable",
        WIDTH,
        HEIGHT,
        TextureFormat::Rgba8Unorm,
    );
    let mut world = render_world(gpu, &descriptor);
    let handle = request(&mut world);

    render_frame(&mut world);
    assert_eq!(status(&world, handle), Some(ReadbackStatus::Pending));

    render_frame(&mut world);
    assert_eq!(
        status(&world, handle),
        Some(ReadbackStatus::Failed(ReadbackError::ScreenNotCopyable))
    );
    assert_eq!(
        world.resource::<ReadbackRegistry>().image_size(handle),
        Err(ReadbackError::ScreenNotCopyable)
    );
}
