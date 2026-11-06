//! A play session that draws its own frames shows them in the Game View as
//! it presented them, and the Game View reads nothing else of the game to
//! show them, whether it presents them through memory or into textures
//! the Game View shares with it.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use acacia_ecs::LocalTransform2D;
use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::{GAME_VIEW, VIEWPORT};
use acacia_editor::play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor::play::{
    PlayError, PlayModeBackend, PlayStepResult, PlayUiCanvasSnapshot, PlayViewport, PresentTarget,
    RenderedFrame, SharedFrameSlots,
};
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;
use glam::Vec2;
use uuid::Uuid;

use crate::game_view_metrics::RenderBufferMetrics;
use crate::play_presentation::PlayPresentation;
use crate::render_coordinator::play_snapshot_tests::{position, world_2d};
use crate::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_play_backend::{Backend, session};
use crate::viewport::{ViewportRenderer, gpu_ready_or_skip};
use crate::viewport_input::ViewportInput;

#[path = "presented_game_view/shared_frames.rs"]
mod shared_frames;

use shared_frames::SessionGpu;

/// 70 pixels make 280-byte rows, which the ring pads to 512, so a frame
/// that reaches the view row for row was not read as one tight block.
const WIDTH: u32 = 70;
const HEIGHT: u32 = 36;

/// A play session that draws its own frames, as the play child does: every
/// step presents a frame into the ring the editor named, and a RenderFrame
/// request writes the frame the session would draw now.
#[derive(Debug, Default)]
struct PresentingBackend {
    world: Option<NodeFile>,
    /// What the running game reports in place of the world it entered with.
    live: Option<NodeFile>,
    ring: Option<FrameRing>,
    frame: u8,
    /// How often the editor read the game's UI canvases.
    canvas_reads: Arc<AtomicUsize>,
    /// The device the session draws on when it takes the Game View's
    /// textures; without one it presents through memory.
    gpu: Option<SessionGpu>,
    /// Simulate a submitted frame whose presentation has not completed.
    hold_frames: bool,
}

/// The frame the game draws on `frame`: every pixel names where it is.
fn drawn(width: u32, height: u32, frame: u8) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, frame, 255]))
        .collect()
}

impl PresentingBackend {
    fn repaint(&self) -> Result<(), PlayError> {
        if let Some(ring) = self
            .ring
            .as_ref()
            .filter(|_| self.world.is_some() && !self.hold_frames)
        {
            let frame = drawn(ring.width(), ring.height(), self.frame);
            match self
                .gpu
                .as_ref()
                .filter(|_| ring.storage() == FrameStorage::Gpu)
            {
                Some(gpu) => gpu.present(ring, &frame)?,
                None => {
                    if let Some(mut slot) = ring.begin_write() {
                        let (row, stride) = (ring.width() as usize * 4, ring.row_stride() as usize);
                        for (y, pixels) in frame.chunks(row).enumerate() {
                            slot.bytes_mut()[y * stride..y * stride + row].copy_from_slice(pixels);
                        }
                        slot.commit();
                    }
                }
            }
        }
        Ok(())
    }
}

impl PlayModeBackend for PresentingBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let ring = FrameRing::open(&present.ring_path, present.descriptor)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.import(&ring)?;
        }
        self.ring = Some(ring);
        self.repaint()
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        let gpu = self.gpu.as_mut().ok_or_else(|| {
            PlayError::FramesNotShared("this session presents through memory".to_owned())
        })?;
        gpu.share(slots);
        Ok(())
    }

    fn enter(&mut self, world: &NodeFile, _root: &Path) -> Result<PlayStepResult, PlayError> {
        self.world = Some(world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.frame = self.frame.wrapping_add(frames as u8);
        if frames > 0 {
            self.repaint()?;
        }
        Ok(PlayStepResult {
            frame: u64::from(self.frame),
            logs: Vec::new(),
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.world = None;
        self.ring = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        let world = self.world.as_ref().ok_or(PlayError::NotActive)?;
        Ok(self.live.as_ref().unwrap_or(world).clone())
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        self.canvas_reads.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }

    fn render_frame(
        &mut self,
        _world: &NodeFile,
        _root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        image::save_buffer(
            output,
            &drawn(width, height, self.frame),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| PlayError::backend(error.to_string()))?;
        Ok(RenderedFrame {
            path: output.to_path_buf(),
            width,
            height,
            non_blank: true,
            mean_luma: 0.0,
        })
    }

    fn camera_status(&self) -> Option<String> {
        Some(format!("the game's camera on frame {}", self.frame))
    }

    fn is_active(&self) -> bool {
        self.world.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        0,
    )
}

fn viewport(width: u32, height: u32) -> PlayViewport {
    PlayViewport {
        width,
        height,
        ..PlayViewport::default()
    }
}

/// The first pixel two frames of `WIDTH` pixels a row differ at.
fn first_difference(shown: &[u8], expected: &[u8]) -> Option<(usize, usize)> {
    let pixel = shown
        .chunks(4)
        .zip(expected.chunks(4))
        .position(|(a, b)| a != b)?;
    Some((pixel % WIDTH as usize, pixel / WIDTH as usize))
}

/// One tick with only the Game View shown, at its own measured size.
fn tick_game_view(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
) -> EditorFrameUpdate {
    tick_game_view_at(render, session, dock, (WIDTH, HEIGHT))
}

/// One tick with only the Game View shown, measured at `size`.
fn tick_game_view_at(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
    (width, height): (u32, u32),
) -> EditorFrameUpdate {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: Some(RenderBufferMetrics::new(width, height, 1.0)),
        },
        Instant::now(),
    )
}

/// One tick with the scene view and the Game View both shown, each at its
/// own measured size.
fn tick_both_views(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
) -> EditorFrameUpdate {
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
#[derive(Debug, PartialEq)]
struct RendererWork {
    frames: u64,
    size: (u32, u32),
    scale_factor: f64,
    node: Option<Vec2>,
}

fn work(renderer: &ViewportRenderer, node: Uuid) -> RendererWork {
    let world = &renderer.app.world;
    RendererWork {
        frames: world
            .get_resource::<acacia_app::Time>()
            .map_or(0, |time| time.frame_count()),
        size: (renderer.width(), renderer.height()),
        scale_factor: renderer.scale_factor(),
        node: world
            .lookup_by_id(node)
            .and_then(|entity| world.get_component::<LocalTransform2D>(entity))
            .map(|transform| transform.position),
    }
}

/// Play shows the frames the session draws in the Game View, and the
/// editor's own copy of the game behind it neither runs, draws, resizes nor
/// follows the running world, through ticks, a step and a capture. The
/// scene view still shows the running world's transforms.
#[test]
fn play_shows_the_sessions_frames_while_the_editors_game_view_stays_idle() {
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
        render.shutdown();
        return;
    }
    let node = Uuid::new_v4();
    let authored = world_2d(&[(node, [0.0, 0.0])]);
    let session = Rc::new(RefCell::new(session(PresentingBackend {
        live: Some(world_2d(&[(node, [4.0, 5.0])])),
        ..PresentingBackend::default()
    })));
    session
        .borrow_mut()
        .presentation_mut()
        .game_view
        .profile_index = 0;
    // The Game View holds the authored world, as edit mode leaves it.
    render
        .state_mut()
        .game_view
        .reload_runtime_world(&authored)
        .unwrap();
    let idle = work(&render.state().game_view, node);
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
        position(&render.state().viewport, node),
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
        work(&render.state().game_view, node),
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
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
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
        error.contains("frames"),
        "the error names the missing frames: {error}"
    );
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn a_game_view_capture_equals_the_frame_the_play_session_renders() {
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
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
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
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
    assert!(error.contains("presented no"), "{error}");
    assert_eq!(
        frame, 1,
        "capture advanced the paused game while its frame was pending"
    );
}

#[test]
fn a_running_game_view_shows_the_newest_frame_and_the_games_camera_without_reading_its_ui() {
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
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
    let shown = shown.expect("the Game View showed a frame");
    let frame = shown.frames.latest().expect("the shown frame is published");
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
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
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
    let (pixels, width, height) = render
        .capture_session_game_view(session, None, None)
        .unwrap();
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(pixels, drawn(WIDTH, HEIGHT, frame as u8));
    session.exit_play_mode().unwrap();
}

#[test]
fn paused_capture_at_a_new_size_does_not_advance_the_game() {
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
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
