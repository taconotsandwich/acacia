//! A session that takes the textures the Game View shares draws its frames
//! into them on a device of its own, as the play child does, and the Game
//! View shows them where they landed.

use std::fmt;
#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(target_os = "linux")]
use acacia_editor::dock::controller::DockState;
#[cfg(target_os = "linux")]
use acacia_editor::panels::GAME_VIEW;
use acacia_editor::play::frame_handles::FRAME_SLOT_USAGE;
use acacia_editor::play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor::play::{FrameDescriptor, PlayError, SharedFrameSlots};
use acacia_gpu::api::{TexelCopyTextureInfo, Texture, TextureDescriptor};
use acacia_gpu::{
    Extent3d, GpuDevice, Origin3d, TexelCopyBufferLayout, TextureAspect, TextureDimension,
};

#[cfg(target_os = "linux")]
use super::tick_game_view_at;
use super::{HEIGHT, PresentingBackend, WIDTH, first_difference, render, viewport};
use crate::render_coordinator::RenderCoordinator;
use crate::test_play_backend::session;
use crate::viewport::gpu_ready_or_skip;
use crate::viewport_world::shared_test_gpu;

/// The device a session that takes the Game View's textures draws on, as
/// the play child does, and the textures it imported for its ring.
pub(super) struct SessionGpu {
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
    pub(super) fn new() -> Self {
        let config = acacia_gpu::test_helpers::gpu_test_graphics_config();
        Self {
            device: GpuDevice::new_with_config(&config).expect("a second device on the adapter"),
            shared: None,
            slots: Vec::new(),
        }
    }

    /// Keep the textures shared for the ring the session is told of next.
    pub(super) fn share(&mut self, slots: SharedFrameSlots) {
        self.shared = Some(slots);
    }

    /// Import the textures shared for `ring` when it keeps its frames on the
    /// GPU.
    pub(super) fn import(&mut self, ring: &FrameRing) -> Result<(), PlayError> {
        self.slots.clear();
        if ring.storage() != FrameStorage::Gpu {
            return Ok(());
        }
        let shared = self
            .shared
            .take()
            .filter(|shared| shared.descriptor == ring.descriptor())
            .ok_or_else(|| PlayError::FramesNotShared("no textures for the ring".to_owned()))?;
        let descriptor = slot_descriptor(ring.descriptor());
        self.slots = shared
            .memories
            .into_iter()
            .map(|memory| self.device.import_shared_texture(&descriptor, memory))
            .collect::<Result<_, _>>()
            .map_err(|error| PlayError::FramesNotShared(error.to_string()))?;
        Ok(())
    }

    /// Draw `frame` into a free slot, and mark it Ready once the GPU has.
    pub(super) fn present(&self, ring: &FrameRing, frame: &[u8]) -> Result<(), PlayError> {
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
                TexelCopyBufferLayout {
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

/// The texture behind each slot of a ring on the GPU, as the Game View
/// makes it.
fn slot_descriptor(descriptor: FrameDescriptor) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: Some("play frame slot"),
        size: descriptor.texture_size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: descriptor.texture_format(),
        usage: FRAME_SLOT_USAGE,
        view_formats: &[],
    }
}

/// Whether the renderers' device shares textures at all; where it does not,
/// Play presents through memory.
fn shares_textures() -> bool {
    shared_test_gpu()
        .expect("the renderers run on a GPU")
        .create_shared_texture(&slot_descriptor(FrameDescriptor::new(0, 1, 1).unwrap()))
        .is_ok()
}

/// A session that takes the Game View's textures, presenting into them where
/// the device shares textures.
fn sharing_session(render: &RenderCoordinator) -> acacia_editor::session::EditorSession {
    let mut session = session(PresentingBackend {
        gpu: Some(SessionGpu::new()),
        ..PresentingBackend::default()
    });
    session.set_play_frame_exporter(
        render
            .state()
            .game_view
            .frame_slot_exporter()
            .expect("the Game View makes textures to share"),
    );
    session
}

#[test]
fn a_game_view_capture_equals_the_frame_the_play_session_draws_into_shared_textures() {
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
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
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
        render.shutdown();
        return;
    }
    let mut session = sharing_session(&render);
    super::paused_resize(&render, &mut session);
    render.shutdown();
}

/// Render-thread CPU per paused Play tick, idle and showing a new frame.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a CPU measurement, for both adapters"]
fn the_editors_cpu_cost_per_play_tick() {
    let render = render();
    if !gpu_ready_or_skip(render.state().game_view.gpu_ready()) {
        render.shutdown();
        return;
    }
    let gpu = shared_test_gpu().expect("the renderers run on a GPU");
    let sharing = shares_textures();
    for size in [(1280, 720), (1920, 1080)] {
        for storage in [FrameStorage::Memory, FrameStorage::Gpu] {
            if storage == FrameStorage::Gpu && !sharing {
                eprintln!("shared texture measurement unavailable on this adapter");
                continue;
            }
            let (idle, presented) = cost_per_tick(&render, &gpu, size, storage);
            eprintln!(
                "{}x{} through {storage:?}: idle {idle:.3} us/tick; new frame {presented:.3} us/tick",
                size.0, size.1
            );
        }
    }
    render.shutdown();
}

#[cfg(target_os = "linux")]
fn cost_per_tick(
    render: &RenderCoordinator,
    gpu: &GpuDevice,
    (width, height): (u32, u32),
    storage: FrameStorage,
) -> (f64, f64) {
    const WARM_UP: usize = 10;
    const FRAMES: usize = 120;
    const IDLE_BATCH: u32 = 1000;
    let mut session = match storage {
        FrameStorage::Memory => session(PresentingBackend::default()),
        FrameStorage::Gpu => sharing_session(render),
    };
    session.presentation_mut().game_view.profile_index = 0;
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    session.set_play_viewport(viewport(width, height)).unwrap();
    session.enter_play_mode().unwrap();
    session.pause_play_mode().unwrap();
    assert_eq!(
        session.play_frames().map(FrameRing::storage),
        Some(storage),
        "Play presents through {storage:?}"
    );
    session.step_play_mode(1).unwrap();
    let first = tick_game_view_at(render, &mut session, &dock, (width, height));
    sample(gpu, &first.surfaces.game_view_frame.unwrap());
    for _ in 0..WARM_UP {
        tick_game_view_at(render, &mut session, &dock, (width, height));
    }
    let mut idle = Vec::new();
    for _ in 0..15 {
        let start = thread_cpu_time();
        for _ in 0..IDLE_BATCH {
            let update = tick_game_view_at(render, &mut session, &dock, (width, height));
            assert!(update.surfaces.game_view_frame.is_none());
            assert_eq!(update.surfaces.play_error, None);
        }
        idle.push((thread_cpu_time() - start) / IDLE_BATCH);
    }
    let mut presented = Vec::new();
    for frame in 0..WARM_UP + FRAMES {
        // The child produces its frame before the editor's timed tick.
        session.step_play_mode(1).unwrap();
        gpu.poll_wait().unwrap();
        let start = thread_cpu_time();
        let update = tick_game_view_at(render, &mut session, &dock, (width, height));
        let ticked = thread_cpu_time() - start;
        let shown = update
            .surfaces
            .game_view_frame
            .expect("a new frame is shown");
        sample(gpu, &shown);
        if frame >= WARM_UP {
            presented.push(ticked);
        }
    }
    session.exit_play_mode().unwrap();
    (median_us(idle), median_us(presented))
}

#[cfg(target_os = "linux")]
fn sample(gpu: &GpuDevice, surface: &crate::viewport_contract::PublishedSurface) {
    let frame = surface.frames.latest().unwrap();
    let submitted = gpu
        .submit(
            gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
                label: Some("play measurement sampling"),
            })
            .finish(),
        )
        .unwrap();
    surface.frames.mark_sampled(frame.generation, submitted);
    gpu.wait_for(submitted).unwrap();
}

#[cfg(target_os = "linux")]
fn thread_cpu_time() -> Duration {
    let mut stamp = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        // SAFETY: `stamp` is a live, aligned `timespec` on this frame that `clock_gettime`
        // writes once, and `CLOCK_THREAD_CPUTIME_ID` is a clock Linux always provides.
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut stamp) },
        0
    );
    Duration::new(
        stamp.tv_sec.try_into().unwrap(),
        stamp.tv_nsec.try_into().unwrap(),
    )
}

#[cfg(target_os = "linux")]
fn median_us(mut times: Vec<Duration>) -> f64 {
    times.sort();
    times[times.len() / 2].as_secs_f64() * 1_000_000.0
}
