use std::time::{Duration, Instant};

use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_gpu::{ExchangeFrame, GpuDevice, TextureConsumer};

use super::*;
use crate::viewport::readback::{poll_readback, start_texture_readback};
use acacia_editor_host::viewport_contract::{Presentation, PublishedSurface};

pub fn presented(
    renderer: &mut ViewportRenderer,
    surface: ViewportSurfaceKind,
) -> PublishedSurface {
    match renderer.present(surface) {
        Presentation::Published(published) => published,
        Presentation::Busy => panic!("nothing samples these frames, so a texture is always spare"),
        Presentation::Unavailable => panic!("the viewport presents on a GPU"),
    }
}

/// The pixels of the frame `frames` shows, read back the way a capture
/// reads its own target. The frame is handed back as sampled by that read,
/// as the UI hands back a frame it drew.
pub fn read_back(gpu: &GpuDevice, frames: &TextureConsumer) -> (ExchangeFrame, Vec<u8>) {
    let frame = frames.latest().expect("a presented frame is shown");
    let mut pending = Some(
        start_texture_readback(gpu, &frame.texture, frame.width, frame.height)
            .expect("read the presented texture back"),
    );
    let mut pixels = Vec::new();
    let deadline = Instant::now() + acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT;
    while !poll_readback(&mut pending, &mut pixels, gpu) {
        assert!(
            pending.is_some(),
            "the presented texture holds no rendered frame"
        );
        assert!(
            Instant::now() < deadline,
            "reading the presented texture timed out"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let read = gpu
        .poll()
        .expect("poll the device")
        .latest_completed
        .expect("the read completed");
    frames.mark_sampled(frame.generation, read);
    (frame, pixels)
}

#[test]
fn presented_frames_are_never_read_back() {
    const FRAMES: u64 = 8;
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 48, gpu);
    let before = renderer.last_frame.clone();

    for _ in 0..FRAMES {
        presented(&mut renderer, ViewportSurfaceKind::EditorWorld);
    }
    let frame = renderer
        .published_frames()
        .consumer()
        .and_then(|frames| frames.latest())
        .expect("the last presented frame is the latest");

    assert_eq!(frame.generation, FRAMES, "every frame was published");
    assert!(
        !renderer.has_pending_readback(),
        "presenting started a readback"
    );
    assert_eq!(
        renderer.completed_readbacks, 0,
        "presenting read frames back"
    );
    assert!(
        renderer.last_frame == before,
        "presenting replaced the captured pixels"
    );
}
