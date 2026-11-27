//! Shared-texture presentation and logical idle/new-frame updates.

use acacia_editor::play::frame_ring::{FrameRing, FrameStorage};

use super::{HEIGHT, WIDTH, first_difference, render, viewport};
use crate::play_tick_workload::{shares_textures, sharing_session};
use crate::viewport::gpu_ready_or_skip;

#[test]
fn a_game_view_capture_equals_the_frame_the_play_session_draws_into_shared_textures() {
    let render = render();
    if !gpu_ready_or_skip(render.test_views().game_view.gpu_ready()) {
        render.shutdown();
        return;
    }
    let mut session = sharing_session(&render);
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
    let render = render();
    if !gpu_ready_or_skip(render.test_views().game_view.gpu_ready()) {
        render.shutdown();
        return;
    }
    let mut session = sharing_session(&render);
    super::paused_resize(&render, &mut session);
    render.shutdown();
}

#[test]
fn idle_and_new_play_frames_preserve_the_game_view_updates() {
    let render = render();
    if !gpu_ready_or_skip(render.test_views().game_view.gpu_ready()) {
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
