//! Shared-texture presentation and logical idle/new-frame updates.

use acacia_editor::play::FrameDescriptor;
use acacia_editor::play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor_host::viewport_contract::Presentation;

use super::{HEIGHT, WIDTH, first_difference, render, viewport};
use crate::play_tick_workload::{shares_textures, sharing_session};
use crate::viewport::{ViewportRenderer, gpu_ready_or_skip};
use crate::viewport_world::shared_test_gpu;

#[test]
fn a_game_view_capture_equals_the_frame_the_play_session_draws_into_shared_textures() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let mut session = sharing_session(setup.exporter.clone());
    session.set_play_viewport(viewport(32, 16)).unwrap();
    session.enter_play_mode().unwrap();

    // The capture moves Play to a ring of its size, with textures of their
    // own.
    let (captured, width, height) = render
        .capture_session_game_view(&mut session, Some(WIDTH), Some(HEIGHT))
        .unwrap_or_else(|error| panic!("the Game View captured no frame: {error}"));
    let expected = if shares_textures() {
        FrameStorage::Gpu
    } else {
        FrameStorage::Memory
    };
    assert_eq!(
        session.play_frames().map(FrameRing::storage),
        Some(expected),
        "Play presents into shared textures wherever the device shares them"
    );
    let temp = tempfile::tempdir().unwrap();
    let output = temp.path().join("frame.png");
    session.render_play_frame(&output, WIDTH, HEIGHT).unwrap();
    let rendered = image::open(&output).unwrap().to_rgba8().into_raw();

    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(captured.len(), rendered.len(), "the frames differ in size");
    if let Some(pixel) = first_difference(&captured, &rendered) {
        panic!("the Game View capture differs from the session's own capture at {pixel:?}");
    }
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn paused_resize_repaints_shared_textures_without_advancing_the_game() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let mut session = sharing_session(setup.exporter.clone());
    super::paused_resize(&render, &mut session);
    render.shutdown();
}

#[test]
fn idle_and_new_play_frames_preserve_the_game_view_updates() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let sharing = shares_textures();
    render.shutdown();
    for size in [(1280, 720), (1920, 1080)] {
        for storage in [FrameStorage::Memory, FrameStorage::Gpu] {
            if storage == FrameStorage::Gpu && !sharing {
                continue;
            }
            let mut workload = crate::play_tick_workload::PlayTickWorkload::new(size, storage)
                .expect("prepare the Game View correctness workload");
            workload.idle_ticks(2);
            workload.prepare_frame();
            workload.presented_tick();
            workload.sample_presented_frame();
        }
    }
}

#[test]
fn the_game_view_holds_one_slot_between_frames_so_the_session_always_has_one_to_draw_into() {
    let Some(gpu) = shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(WIDTH, HEIGHT, gpu);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    if !shares_textures() {
        eprintln!("skip: the device does not share textures");
        return;
    }
    let descriptor = FrameDescriptor::new(1, WIDTH, HEIGHT).unwrap();
    renderer
        .frame_slot_exporter()
        .expect("the renderer runs on a GPU")
        .export(descriptor)
        .expect("share the slot textures");
    let temp = tempfile::tempdir().unwrap();
    let ring = FrameRing::create(
        &temp.path().join("game.ring"),
        descriptor,
        FrameStorage::Gpu,
    )
    .expect("create the ring");

    // The test stands in for the session: it presents two frames, and the
    // Game View shows each and reads it back, as the UI samples it.
    for _ in 0..2 {
        let slot = ring
            .claim_write()
            .expect("the session has a slot to draw into");
        ring.commit_slot(slot);
        assert!(
            matches!(
                renderer.present_ring_frame(&ring),
                Presentation::Published(_)
            ),
            "the Game View shows the newest frame"
        );
        renderer
            .read_presented_frame()
            .expect("read the shown frame back");
    }
    // A frame the Game View has not shown yet takes a third slot.
    let slot = ring.claim_write().expect("a slot for the unshown frame");
    ring.commit_slot(slot);

    assert!(
        ring.claim_write().is_some(),
        "the Game View kept a slot it neither shows nor samples, so the session drops its next frame"
    );
}
