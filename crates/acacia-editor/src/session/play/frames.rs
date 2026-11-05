use std::any::Any;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::play::frame_handles::SharedTextureMemory;
use crate::play::frame_ring::{FrameRing, FrameStorage, ring_directory};
use crate::play::{
    FrameDescriptor, PlayError, PlayLog, PlayLogLevel, PlayModeBackend, PlayViewport,
    PresentTarget, SharedFrameSlots,
};

/// Every ring this editor makes has a generation of its own, so a target the
/// session still holds never names a ring made after it.
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// Makes the GPU textures behind the slots of a ring that keeps its frames on
/// the GPU, on the device the Game View samples them with, in memory the play
/// session can map.
pub trait FrameSlotExporter: fmt::Debug + Send + Sync {
    /// One texture matching `descriptor` per slot of a ring, made as
    /// [`FRAME_SLOT_USAGE`](crate::play::frame_handles::FRAME_SLOT_USAGE)
    /// says the slots are used, and the memory behind each.
    fn export(&self, descriptor: FrameDescriptor) -> Result<ExportedFrameSlots, String>;
}

/// The textures behind the slots of one ring, in slot order.
pub struct ExportedFrameSlots {
    /// The memory the play session maps each texture by.
    pub memories: Vec<SharedTextureMemory>,
    /// The textures, of a type only the exporter's own side knows; the
    /// Game View samples them through
    /// [`EditorSession::play_frame_textures`](crate::session::EditorSession::play_frame_textures).
    pub textures: SlotTextures,
}

/// Textures a [`FrameSlotExporter`] made, kept with their ring.
pub type SlotTextures = Arc<dyn Any + Send + Sync>;

/// One ring a session was told to present into, and the textures behind its
/// slots when it keeps its frames on the GPU.
#[derive(Debug)]
pub(super) struct PresentedRing {
    ring: FrameRing,
    textures: Option<SlotTextures>,
}

/// The rings a play session that draws its own frames presents into.
#[derive(Debug)]
pub(super) struct PlayFrames {
    /// The ring the session was last told to present into.
    current: PresentedRing,
    /// The ring shown before a resize, kept until the session has presented
    /// into `current`, so the Game View never goes blank in between.
    previous: Option<PresentedRing>,
    scale: f64,
}

impl PlayFrames {
    pub(super) fn new(ring: PresentedRing, scale: f64) -> Self {
        Self {
            current: ring,
            previous: None,
            scale,
        }
    }

    /// Let the file of the ring the session presents into go, now the
    /// session maps it, so a crash on either side leaves none behind. A file
    /// that cannot go now goes with the ring.
    pub(super) fn unlink(&mut self) {
        let _ = self.current.ring.unlink();
    }

    /// The size the session presents at.
    pub(super) fn size(&self) -> (u32, u32) {
        (self.current.ring.width(), self.current.ring.height())
    }

    /// Whether the session already presents at `viewport`'s size and scale.
    pub(super) fn fits(&self, viewport: PlayViewport) -> bool {
        self.size() == (viewport.width, viewport.height) && self.scale == viewport.scale_factor
    }

    /// Whether the session presents into GPU textures.
    pub(super) fn on_gpu(&self) -> bool {
        self.current.textures.is_some()
    }

    /// Present into `ring` from now on. The ring shown so far stays until
    /// the session presents into the new one.
    pub(super) fn replace(&mut self, ring: PresentedRing, scale: f64) {
        let shown = std::mem::replace(&mut self.current, ring);
        if has_frame(&shown.ring) {
            self.previous = Some(shown);
        }
        self.scale = scale;
    }

    /// Let go of the ring shown before a resize once the session has
    /// presented into the new one.
    pub(super) fn settle(&mut self) {
        if has_frame(&self.current.ring) {
            self.previous = None;
        }
    }

    /// The ring holding the frame to show.
    pub(super) fn shown(&self) -> &FrameRing {
        &self.shown_ring().ring
    }

    /// The textures behind the slots of the ring [`Self::shown`] returns,
    /// when it keeps its frames on the GPU.
    pub(super) fn shown_textures(&self) -> Option<&(dyn Any + Send + Sync)> {
        self.shown_ring().textures.as_deref()
    }

    fn shown_ring(&self) -> &PresentedRing {
        match &self.previous {
            Some(previous) if !has_frame(&self.current.ring) => previous,
            _ => &self.current,
        }
    }
}

fn has_frame(ring: &FrameRing) -> bool {
    ring.newest_sequence() > 0
}

/// Whether the rings this editor makes keep their frames on the GPU. The
/// first ring the session cannot use textures for turns sharing off for
/// good, as the cause -- a session on another adapter, a driver that cannot
/// map the memory -- stays, and the console says so once.
#[derive(Debug, Default)]
pub(super) struct FrameSharing {
    exporter: Option<Arc<dyn FrameSlotExporter>>,
    refused: bool,
    /// Why sharing went off, until the console says so.
    unreported: Option<String>,
}

impl FrameSharing {
    pub(super) fn set_exporter(&mut self, exporter: Arc<dyn FrameSlotExporter>) {
        self.exporter = Some(exporter);
    }

    /// Make a ring of `viewport`'s size and tell `backend` to present into
    /// it: on the GPU while the editor can share textures with the session,
    /// and in memory otherwise.
    pub(super) fn present(
        &mut self,
        backend: &mut (dyn PlayModeBackend + Send),
        viewport: PlayViewport,
    ) -> Result<PresentedRing, PlayError> {
        if let Some(exporter) = self.exporter.as_deref().filter(|_| !self.refused) {
            match present_on_gpu(backend, exporter, viewport) {
                Err(PlayError::FramesNotShared(reason)) => self.refuse(reason),
                presented => return presented,
            }
        }
        let (ring, target) = new_ring(viewport, FrameStorage::Memory)?;
        backend.set_present(target)?;
        Ok(PresentedRing {
            ring,
            textures: None,
        })
    }

    /// Show frames through memory from now on, as the session cannot use
    /// the textures shared with it, for `reason`.
    pub(super) fn refuse(&mut self, reason: String) {
        if !self.refused {
            self.refused = true;
            self.unreported = Some(reason);
        }
    }

    /// The console line saying why frames go through memory, once.
    pub(super) fn take_report(&mut self) -> Option<PlayLog> {
        self.unreported.take().map(|reason| {
            PlayLog::new(
                PlayLogLevel::Info,
                format!(
                    "The Game View copies Play's frames through memory, as the play \
                     session cannot draw into the editor's textures: {reason}"
                ),
                "play",
            )
        })
    }
}

/// Share the slots of a new ring on the GPU with `backend`, then tell it to
/// present into the ring.
fn present_on_gpu(
    backend: &mut (dyn PlayModeBackend + Send),
    exporter: &dyn FrameSlotExporter,
    viewport: PlayViewport,
) -> Result<PresentedRing, PlayError> {
    let (ring, target) = new_ring(viewport, FrameStorage::Gpu)?;
    let exported = exporter
        .export(ring.descriptor())
        .map_err(PlayError::FramesNotShared)?;
    backend.share_frame_slots(SharedFrameSlots {
        descriptor: ring.descriptor(),
        memories: exported.memories,
    })?;
    backend.set_present(target)?;
    Ok(PresentedRing {
        ring,
        textures: Some(exported.textures),
    })
}

/// A new ring of `viewport`'s size keeping its frames in `storage`, and the
/// target that names it.
fn new_ring(
    viewport: PlayViewport,
    storage: FrameStorage,
) -> Result<(FrameRing, PresentTarget), PlayError> {
    let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
    let ring_directory = ring_directory()
        .map_err(|error| PlayError::backend(format!("frame ring directory: {error}")))?;
    let ring_path = ring_directory.join(format!(
        "play-frames-{}-{generation}-{}.ring",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    let descriptor = FrameDescriptor::new(generation, viewport.width, viewport.height)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    let ring = FrameRing::create(&ring_path, descriptor, storage)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    let target = PresentTarget {
        ring_path,
        descriptor,
        scale: viewport.scale_factor,
    };
    Ok((ring, target))
}
