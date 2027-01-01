//! A play session that draws its own frames shows them in the Game View as
//! it presented them, and the Game View reads nothing else of the game to
//! show them, whether it presents them through memory or into textures
//! the Game View shares with it.

use acacia_core::engine::ToGlam;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use acacia_ecs::Transform2D;
use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::{GAME_VIEW, VIEWPORT};
use acacia_editor::session::EditorSession;
use glam::Vec2;
use uuid::Uuid;

use crate::play_snapshot_tests::{position, world_2d};
use crate::viewport::gpu_ready_or_skip;
use acacia_editor::test_play_backend::{Backend, session};
use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::play_presentation::PlayPresentation;
use acacia_editor_host::render_coordinator::RenderCoordinator;
use acacia_editor_host::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use acacia_editor_host::viewport_input::ViewportInput;
use acacia_editor_host::world_view::WorldView;

#[path = "presented_game_view/shared_frames.rs"]
mod shared_frames;

use crate::play_tick_workload::{
    PresentingBackend, drawn, render, render_showing_game_view, tick_game_view_at, viewport,
};

/// 70 pixels make 280-byte rows, which the ring pads to 512, so a frame
/// that reaches the view row for row was not read as one tight block.
const WIDTH: u32 = 70;
const HEIGHT: u32 = 36;

/// The first pixel two frames of `WIDTH` pixels a row differ at.
fn first_difference(shown: &[u8], expected: &[u8]) -> Option<(usize, usize)> {
    let pixel = shown.chunks(4).zip(expected.chunks(4)).position(|(a, b)| a != b)?;
    Some((pixel % WIDTH as usize, pixel / WIDTH as usize))
}

/// One tick with only the Game View shown, at its own measured size.
fn tick_game_view(render: &RenderCoordinator, session: &mut EditorSession, dock: &DockState) -> EditorFrameUpdate {
    tick_game_view_at(render, session, dock, (WIDTH, HEIGHT))
}

/// One tick with the scene view and the Game View both shown, each at its
/// own measured size.
fn tick_both_views(render: &RenderCoordinator, session: &mut EditorSession, dock: &DockState) -> EditorFrameUpdate {
    assert!(dock.is_viewport_visible() && dock.is_game_view_visible());
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: Some(RenderBufferMetrics::new(64, 64, 1.0)),
            asset_preview: None,
            game_view: Some(RenderBufferMetrics::new(WIDTH, HEIGHT, 1.0)),
        },
        Instant::now(),
    )
}

/// What a renderer has done: the engine frames it ran, the size and scale
/// it draws at, and where its world puts `node`.
#[derive(Clone, Debug, PartialEq)]
struct RendererWork {
    frames: u64,
    size: (u32, u32),
    scale_factor: f64,
    node: Option<Vec2>,
}

fn work(renderer: &dyn WorldView, node: Uuid) -> RendererWork {
    let world = renderer.world().expect("the rendering World View keeps a world");
    RendererWork {
        frames: world
            .get_resource::<acacia_app::Time>()
            .map_or(0, |time| time.frame_count()),
        size: (renderer.width(), renderer.height()),
        scale_factor: renderer.scale_factor(),
        node: world
            .lookup_by_id(node)
            .and_then(|entity| world.get_component::<Transform2D>(entity))
            .map(|transform| transform.local_position())
            .to_glam(),
    }
}

/// Play shows the frames the session draws in the Game View, and the
/// editor's own copy of the game behind it neither runs, draws, resizes nor
/// follows the running world, through ticks, a step and a capture. The
/// scene view still shows the running world's transforms.
#[test]
fn play_shows_the_sessions_frames_while_the_editors_game_view_stays_idle() {
    let node = Uuid::new_v4();
    let authored = world_2d(&[(node, [0.0, 0.0])]);
    let (render, _, _, observations) = render_showing_game_view(|viewport, _, game_view| {
        if !gpu_ready_or_skip(game_view.gpu_ready()) {
            return None;
        }
        game_view.reload_runtime_world(&authored).unwrap();
        let viewport = viewport.observe(move |view| {
            view.world()
                .and_then(|world| world.lookup_by_id(node))
                .map(|_| position(view, node))
        });
        let game_view = game_view.observe(move |view| work(view, node));
        Some((viewport, game_view))
    });
    let Some((viewport, game_view)) = observations else {
        render.shutdown();
        return;
    };
    let session = Rc::new(RefCell::new(session(PresentingBackend {
        live: Some(world_2d(&[(node, [4.0, 5.0])])),
        ..PresentingBackend::default()
    })));
    session.borrow_mut().presentation_mut().game_view.profile_index = 0;
    let idle = game_view.borrow().clone();
    let dock = Rc::new(RefCell::new(DockState::new()));
    let play = PlayPresentation::new(&session, &render, &dock, &Rc::default());
    play.enter(None).unwrap();
    render.seed_play_world(&authored).unwrap();
    assert!(dock.borrow_mut().float_panel(GAME_VIEW));
    dock.borrow_mut().select_panel(VIEWPORT);

    let mut shown = None;
    for _ in 0..3 {
        let update = tick_both_views(&render, &mut session.borrow_mut(), &dock.borrow());
        assert_eq!(update.surfaces.play_error, None);
        shown = update.surfaces.game_view_frame.or(shown);
    }
    assert_eq!(
        viewport.borrow().expect("the scene view holds the running node"),
        Vec2::new(4.0, 5.0),
        "the scene view shows the running world's transforms"
    );
    let shown = shown.expect("the Game View showed the session's frames");
    assert_eq!((shown.width, shown.height), (WIDTH, HEIGHT));
    play.pause().unwrap();
    play.step(None, 1).unwrap();
    let (_, width, height) = render
        .capture_session_game_view(&mut session.borrow_mut(), None, None)
        .unwrap_or_else(|error| panic!("the Game View captured no frame: {error}"));
    assert_eq!(
        (width, height),
        (WIDTH, HEIGHT),
        "a capture in Play is at the size Play draws at"
    );

    assert_eq!(
        *game_view.borrow(),
        idle,
        "the editor's Game View renderer worked during Play"
    );
    play.exit().unwrap();
    render.shutdown();
}

/// Without the session's frames the Game View shows nothing of Play, and a
/// capture of it says so rather than drawing the editor's own copy.
#[test]
fn a_game_view_capture_in_play_without_the_sessions_frames_fails() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let mut session = session(Backend::default());
    session.enter_play_mode().unwrap();
    assert!(session.play_frames().is_none());

    let error = render
        .capture_session_game_view(&mut session, Some(WIDTH), Some(HEIGHT))
        .expect_err("the Game View has no frame of Play to capture");
    assert!(
        matches!(
            error,
            acacia_editor_host::render_coordinator::RenderCoordinatorError::PlayDrawsNoFrames
        ),
        "the error names the missing frames: {error}"
    );
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn a_game_view_capture_equals_the_frame_the_play_session_renders() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let mut session = session(PresentingBackend::default());
    session.set_play_viewport(viewport(32, 16)).unwrap();
    session.enter_play_mode().unwrap();

    let (captured, width, height) = render
        .capture_session_game_view(&mut session, Some(WIDTH), Some(HEIGHT))
        .unwrap_or_else(|error| panic!("the Game View captured no frame: {error}"));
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
fn a_game_view_capture_waits_for_presentation_without_advancing_paused_play() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let mut session = session(PresentingBackend {
        hold_frames: true,
        ..PresentingBackend::default()
    });
    session.set_play_viewport(viewport(WIDTH, HEIGHT)).unwrap();
    session.enter_play_mode().unwrap();
    session.pause_play_mode().unwrap();
    session.step_play_mode(1).unwrap();
    assert_eq!(session.play_status().frame, 1);

    let capture = render.capture_session_game_view(&mut session, Some(WIDTH), Some(HEIGHT));
    let frame = session.play_status().frame;
    session.exit_play_mode().unwrap();
    render.shutdown();

    let error = capture.expect_err("the submitted frame was never presented");
    assert!(
        matches!(
            error,
            acacia_editor_host::render_coordinator::RenderCoordinatorError::PlayFrameTimeout { .. }
        ),
        "{error}"
    );
    assert_eq!(frame, 1, "capture advanced the paused game while its frame was pending");
}

#[test]
fn a_running_game_view_shows_the_newest_frame_and_the_games_camera_without_reading_its_ui() {
    let (render, published, setup, ()) = render_showing_game_view(|_, _, _| ());
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let gpu = crate::viewport_world::shared_test_gpu().expect("the renderers run on a GPU");
    let canvas_reads = Arc::new(AtomicUsize::new(0));
    let mut session = session(PresentingBackend {
        canvas_reads: Arc::clone(&canvas_reads),
        ..PresentingBackend::default()
    });
    session.presentation_mut().game_view.profile_index = 0;
    let mut dock = DockState::new();
    dock.select_panel(acacia_editor::panels::GAME_VIEW);
    assert!(!dock.is_viewport_visible());
    // Play enters at 1x1 before the Game View is measured, as the toolbar's
    // Play does.
    session.set_play_viewport(viewport(1, 1)).unwrap();
    session.enter_play_mode().unwrap();

    const TICKS: u8 = 3;
    let mut shown = None;
    let mut camera = None;
    for _ in 0..TICKS {
        let update = tick_game_view(&render, &mut session, &dock);
        assert_eq!(update.surfaces.play_error, None);
        shown = update.surfaces.game_view_frame.or(shown);
        camera = update.surfaces.game_view_camera_status.or(camera);
    }
    assert_eq!(
        camera.as_deref(),
        Some("the game's camera on frame 3"),
        "the Game View describes the camera the game drew with"
    );
    assert!(shown.is_some(), "the Game View showed a frame");
    let frame = published
        .consumer()
        .and_then(|frames| frames.latest())
        .expect("the shown frame is published");
    assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
    let mut pixels = vec![0; (WIDTH * HEIGHT * 4) as usize];
    pollster::block_on(acacia_gpu::read_texture_rgba8_into(
        &gpu,
        &frame.texture,
        WIDTH,
        HEIGHT,
        &mut pixels,
        WIDTH as usize * 4,
    ))
    .expect("read the shown frame back");
    if let Some(pixel) = first_difference(&pixels, &drawn(WIDTH, HEIGHT, TICKS)) {
        panic!("the Game View shows a frame the session did not present last, from {pixel:?}");
    }
    assert_eq!(
        canvas_reads.load(Ordering::SeqCst),
        0,
        "the Game View read the game's UI to show frames the game drew"
    );
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn paused_resize_repaints_without_advancing_the_game() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let mut session = session(PresentingBackend::default());
    paused_resize(&render, &mut session);
    render.shutdown();
}

fn paused_resize(render: &RenderCoordinator, session: &mut EditorSession) {
    session.presentation_mut().game_view.profile_index = 0;
    session.set_play_viewport(viewport(32, 16)).unwrap();
    session.enter_play_mode().unwrap();
    session.step_play_mode(1).unwrap();
    session.pause_play_mode().unwrap();
    let frame = session.play_status().frame;
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let update = tick_game_view(render, session, &dock);
    assert_eq!(update.surfaces.play_error, None);
    let shown = update.surfaces.game_view_frame.expect("the resized frame");
    assert_eq!((shown.width, shown.height), (WIDTH, HEIGHT));
    assert_eq!(session.play_status().frame, frame);
    let (pixels, width, height) = render.capture_session_game_view(session, None, None).unwrap();
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(pixels, drawn(WIDTH, HEIGHT, frame as u8));
    session.exit_play_mode().unwrap();
}

#[test]
fn paused_capture_at_a_new_size_does_not_advance_the_game() {
    let (render, setup) = render();
    if !gpu_ready_or_skip(setup.game_view_ready) {
        render.shutdown();
        return;
    }
    let mut session = session(PresentingBackend::default());
    session.set_play_viewport(viewport(32, 16)).unwrap();
    session.enter_play_mode().unwrap();
    session.pause_play_mode().unwrap();
    let frame = session.play_status().frame;
    let (pixels, width, height) = render
        .capture_session_game_view(&mut session, Some(WIDTH), Some(HEIGHT))
        .unwrap();
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(session.play_status().frame, frame);
    assert_eq!(pixels, drawn(WIDTH, HEIGHT, frame as u8));
    session.exit_play_mode().unwrap();
    render.shutdown();
}
