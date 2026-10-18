//! A play session that draws its own frames shows them in the Game View as
//! it presented them, and the Game View reads nothing else of the game to
//! show them.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use acacia_editor::dock::controller::DockState;
use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::play::{
    PlayError, PlayModeBackend, PlayStepResult, PlayUiCanvasSnapshot, PlayViewport, PresentTarget,
    RenderedFrame,
};
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;

use crate::game_view_metrics::RenderBufferMetrics;
use crate::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_play_backend::session;
use crate::viewport::{gpu_ready_or_skip, ViewportRenderer};
use crate::viewport_input::ViewportInput;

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
    ring: Option<FrameRing>,
    frame: u8,
    /// How often the editor read the game's UI canvases.
    canvas_reads: Arc<AtomicUsize>,
}

/// The frame the game draws on `frame`: every pixel names where it is.
fn drawn(width: u32, height: u32, frame: u8) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, frame, 255]))
        .collect()
}

impl PlayModeBackend for PresentingBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let ring = FrameRing::open(&present.ring_path, present.generation)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        self.ring = Some(ring);
        Ok(())
    }

    fn enter(&mut self, world: &NodeFile, _root: &Path) -> Result<PlayStepResult, PlayError> {
        self.world = Some(world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.frame = self.frame.wrapping_add(frames as u8);
        if let Some(ring) = self.ring.as_ref().filter(|_| frames > 0) {
            if let Some(mut slot) = ring.begin_write() {
                let (row, stride) = (ring.width() as usize * 4, ring.row_stride() as usize);
                let frame = drawn(ring.width(), ring.height(), self.frame);
                for (y, pixels) in frame.chunks(row).enumerate() {
                    slot.bytes_mut()[y * stride..y * stride + row].copy_from_slice(pixels);
                }
                slot.commit();
            }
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
        self.world.clone().ok_or(PlayError::NotActive)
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
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: Some(RenderBufferMetrics::new(WIDTH, HEIGHT, 1.0)),
        },
        Instant::now(),
    )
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
