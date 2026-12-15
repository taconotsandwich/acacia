use crate::viewport::{PublishedFrames, ViewportRenderer};
use acacia_editor::session::FrameSlotExporter;
use std::{
    fmt,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

use acacia_editor::play::frame_handles::FRAME_SLOT_USAGE;
use acacia_editor::play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor::play::{FrameDescriptor, PlayError, SharedFrameSlots};
use acacia_editor::{
    dock::controller::DockState,
    play::{PlayModeBackend, PlayStepResult, PlayUICanvasSnapshot, PlayViewport, PresentTarget, RenderedFrame},
    session::EditorSession,
};
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{TexelCopyTextureInfo, Texture};
use acacia_node::NodeFile;
use acacia_rhi::{BufferDataLayout, Extent3d, Origin3d, TextureAspect};

use crate::viewport_world::shared_test_gpu;
use acacia_editor_host::{
    game_view_metrics::RenderBufferMetrics,
    render_coordinator::{
        RenderCoordinator, VisibleRenderers,
        tick::{EditorFrameUpdate, EditorSurfaceMetrics},
    },
    viewport_input::ViewportInput,
};

/// The device a session that takes the Game View's textures draws on, as
/// the play child does, and the textures it imported for its ring.
pub(crate) struct SessionGpu {
    device: GpuDevice,
    shared: Option<SharedFrameSlots>,
    slots: Vec<Texture>,
}

impl fmt::Debug for SessionGpu {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("SessionGpu").finish_non_exhaustive()
    }
}

impl SessionGpu {
    /// A device of its own on the renderers' adapter, as the play child
    /// makes.
    pub(crate) fn new() -> Self {
        let config = acacia_gpu::test_helpers::gpu_test_graphics_config();
        Self {
            device: GpuDevice::new_with_config(&config).expect("a second device on the adapter"),
            shared: None,
            slots: Vec::new(),
        }
    }

    /// Keep the textures shared for the ring the session is told of next.
    pub(crate) fn share(&mut self, slots: SharedFrameSlots) {
        self.shared = Some(slots);
    }

    /// Import the textures shared for `ring` when it keeps its frames on the
    /// GPU.
    pub(crate) fn import(&mut self, ring: &FrameRing) -> Result<(), PlayError> {
        self.slots.clear();
        if ring.storage() != FrameStorage::Gpu {
            return Ok(());
        }
        let shared = self
            .shared
            .take()
            .filter(|shared| shared.descriptor == ring.descriptor())
            .ok_or_else(|| PlayError::FramesNotShared("no textures for the ring".to_owned()))?;
        let descriptor = crate::frame_slots::slot_descriptor(
            ring.descriptor().texture_size(),
            ring.descriptor().texture_format(),
            FRAME_SLOT_USAGE,
        );
        self.slots = shared
            .memories
            .into_iter()
            .map(|memory| self.device.import_shared_texture(&descriptor, memory))
            .collect::<Result<_, _>>()
            .map_err(|error| PlayError::FramesNotShared(error.to_string()))?;
        Ok(())
    }

    /// Draw `frame` into a free slot, and mark it Ready once the GPU has.
    pub(crate) fn present(&self, ring: &FrameRing, frame: &[u8]) -> Result<(), PlayError> {
        let Some(slot) = ring.claim_write() else {
            return Ok(());
        };
        let drawn = self
            .device
            .write_texture(
                TexelCopyTextureInfo {
                    texture: &self.slots[slot],
                    mip_level: 0,
                    origin: Origin3d::default(),
                    aspect: TextureAspect::All,
                },
                frame,
                BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(ring.width() * 4),
                    rows_per_image: Some(ring.height()),
                },
                Extent3d {
                    width: ring.width(),
                    height: ring.height(),
                    depth_or_array_layers: 1,
                },
            )
            .and_then(|submission| self.device.wait_for(submission));
        match drawn {
            Ok(_) => {
                ring.commit_slot(slot);
                Ok(())
            }
            Err(error) => {
                ring.abandon_slot(slot);
                Err(PlayError::backend(error.to_string()))
            }
        }
    }
}

/// Whether the renderers' device shares textures at all; where it does not,
/// Play presents through memory.
pub(crate) fn shares_textures() -> bool {
    let descriptor = FrameDescriptor::new(0, 1, 1).unwrap();
    shared_test_gpu()
        .expect("the renderers run on a GPU")
        .create_shared_texture(&crate::frame_slots::slot_descriptor(
            descriptor.texture_size(),
            descriptor.texture_format(),
            FRAME_SLOT_USAGE,
        ))
        .is_ok()
}

/// A session that takes the Game View's textures, presenting into them where
/// the device shares textures.
pub(crate) fn sharing_session(exporter: Option<Arc<dyn FrameSlotExporter>>) -> acacia_editor::session::EditorSession {
    let mut session = session(PresentingBackend {
        gpu: Some(SessionGpu::new()),
        ..PresentingBackend::default()
    });
    session.set_play_frame_exporter(exporter.expect("the Game View makes textures to share"));
    session
}

fn session(backend: impl PlayModeBackend + Send + 'static) -> EditorSession {
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(backend).unwrap();
    session
}

/// A play session that draws its own frames, as the play child does: every
/// step presents a frame into the ring the editor named, and a RenderFrame
/// request writes the frame the session would draw now.
#[derive(Debug, Default)]
pub(crate) struct PresentingBackend {
    pub(crate) world: Option<NodeFile>,
    /// What the running game reports in place of the world it entered with.
    pub(crate) live: Option<NodeFile>,
    pub(crate) ring: Option<FrameRing>,
    pub(crate) frame: u8,
    /// How often the editor read the game's UI canvases.
    pub(crate) canvas_reads: Arc<AtomicUsize>,
    /// The device the session draws on when it takes the Game View's
    /// textures; without one it presents through memory.
    pub(crate) gpu: Option<SessionGpu>,
    /// Simulate a submitted frame whose presentation has not completed.
    pub(crate) hold_frames: bool,
}

/// The frame the game draws on `frame`: every pixel names where it is.
pub(crate) fn drawn(width: u32, height: u32, frame: u8) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, frame, 255]))
        .collect()
}

impl PresentingBackend {
    fn repaint(&self) -> Result<(), PlayError> {
        if let Some(ring) = self.ring.as_ref().filter(|_| self.world.is_some() && !self.hold_frames) {
            let frame = drawn(ring.width(), ring.height(), self.frame);
            match self.gpu.as_ref().filter(|_| ring.storage() == FrameStorage::Gpu) {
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
        let gpu = self
            .gpu
            .as_mut()
            .ok_or_else(|| PlayError::FramesNotShared("this session presents through memory".to_owned()))?;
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
            failed_loads: Vec::new(),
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

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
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
            failed_loads: Vec::new(),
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

#[doc(hidden)]
pub struct RenderSetup {
    pub viewport_ready: bool,
    pub game_view_ready: bool,
    pub exporter: Option<Arc<dyn FrameSlotExporter>>,
}

#[cfg(all(test, feature = "test-control"))]
pub(crate) fn render() -> (RenderCoordinator, RenderSetup) {
    let (render, _, setup, ()) = render_showing_game_view(|_, _, _| ());
    (render, setup)
}

/// The renderers, and where the Game View publishes the frames it shows.
#[doc(hidden)]
pub fn render_showing_game_view<T>(
    configure: impl FnOnce(&mut ViewportRenderer, &mut ViewportRenderer, &mut ViewportRenderer) -> T,
) -> (RenderCoordinator, PublishedFrames, RenderSetup, T) {
    let mut game_view = ViewportRenderer::new(1, 1);
    let mut viewport = ViewportRenderer::new(1, 1);
    let mut asset_preview = ViewportRenderer::new(1, 1);
    let data = configure(&mut viewport, &mut asset_preview, &mut game_view);
    let setup = RenderSetup {
        viewport_ready: viewport.gpu_ready(),
        game_view_ready: game_view.gpu_ready(),
        exporter: acacia_editor_host::world_view::WorldView::frame_slot_exporter(&game_view),
    };
    let frames = game_view.published_frames();
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(asset_preview),
            game_view: Box::new(game_view),
        }),
        0,
    );
    (render, frames, setup, data)
}

pub(crate) fn viewport(width: u32, height: u32) -> PlayViewport {
    PlayViewport {
        width,
        height,
        ..PlayViewport::default()
    }
}

/// One tick with only the Game View shown, measured at `size`.
pub(crate) fn tick_game_view_at(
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

pub struct PlayTickWorkload {
    render: RenderCoordinator,
    frames: PublishedFrames,
    gpu: GpuDevice,
    session: EditorSession,
    dock: DockState,
    size: (u32, u32),
    presented: Option<EditorFrameUpdate>,
}

/// Failure setting up the Play tick GPU workload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayTickWorkloadError {
    GameViewGpuUnavailable,
    GpuUnavailable,
    TextureSharingUnsupported,
}

impl std::fmt::Display for PlayTickWorkloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GameViewGpuUnavailable => write!(f, "the Game View GPU is unavailable"),
            Self::GpuUnavailable => write!(f, "the renderers require a GPU"),
            Self::TextureSharingUnsupported => write!(f, "this adapter cannot share Play frame textures"),
        }
    }
}

impl std::error::Error for PlayTickWorkloadError {}

impl PlayTickWorkload {
    pub fn new(size: (u32, u32), storage: FrameStorage) -> Result<Self, PlayTickWorkloadError> {
        let (render, frames, setup, ()) = render_showing_game_view(|_, _, _| ());
        if !setup.game_view_ready {
            render.shutdown();
            return Err(PlayTickWorkloadError::GameViewGpuUnavailable);
        }
        let gpu = shared_test_gpu().ok_or(PlayTickWorkloadError::GpuUnavailable)?;
        if storage == FrameStorage::Gpu && !shares_textures() {
            render.shutdown();
            return Err(PlayTickWorkloadError::TextureSharingUnsupported);
        }
        let mut session = match storage {
            FrameStorage::Memory => session(PresentingBackend::default()),
            FrameStorage::Gpu => sharing_session(setup.exporter),
        };
        session.presentation_mut().game_view.profile_index = 0;
        let mut dock = DockState::new();
        dock.select_panel(acacia_editor::panels::GAME_VIEW);
        session.set_play_viewport(viewport(size.0, size.1)).unwrap();
        session.enter_play_mode().unwrap();
        session.pause_play_mode().unwrap();
        assert_eq!(session.play_frames().map(FrameRing::storage), Some(storage));
        let mut workload = Self {
            render,
            frames,
            gpu,
            session,
            dock,
            size,
            presented: None,
        };
        workload.prepare_frame();
        workload.presented_tick();
        workload.sample_presented_frame();
        workload.idle_ticks(10);
        Ok(workload)
    }

    #[cfg(feature = "benchmarks")]
    pub fn adapter_identity(&self) -> String {
        format!("{:?}", self.gpu.adapter_info())
    }

    pub fn idle_ticks(&mut self, count: u32) {
        for _ in 0..count {
            let update = tick_game_view_at(&self.render, &mut self.session, &self.dock, self.size);
            assert!(update.surfaces.game_view_frame.is_none());
            assert_eq!(update.surfaces.play_error, None);
        }
    }

    pub fn prepare_frame(&mut self) {
        assert!(self.presented.is_none(), "sample the previous frame first");
        self.session.step_play_mode(1).unwrap();
        self.gpu.poll_wait().unwrap();
    }

    pub fn presented_tick(&mut self) {
        self.presented = Some(tick_game_view_at(
            &self.render,
            &mut self.session,
            &self.dock,
            self.size,
        ));
    }

    pub fn sample_presented_frame(&mut self) {
        let update = self.presented.take().expect("tick before sampling");
        assert_eq!(update.surfaces.play_error, None);
        assert!(update.surfaces.game_view_frame.is_some(), "a new frame is shown");
        let frames = self.frames.consumer().expect("the Game View published its frames");
        let frame = frames.latest().unwrap();
        let submitted = self
            .gpu
            .submit(
                self.gpu
                    .create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
                        label: Some("play benchmark sampling"),
                    })
                    .finish(),
            )
            .unwrap();
        frames.mark_sampled(frame.generation, submitted);
        self.gpu.wait_for(submitted).unwrap();
    }
}

impl Drop for PlayTickWorkload {
    fn drop(&mut self) {
        self.session.exit_play_mode().unwrap();
        self.render.shutdown();
    }
}
