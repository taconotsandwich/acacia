use std::sync::atomic::{AtomicU64, Ordering};

use crate::play::frame_ring::{ring_directory, FrameRing, FrameRingError, FrameStorage};
use crate::play::{PlayViewport, PresentTarget};

/// Every ring this editor makes has a generation of its own, so a target the
/// session still holds never names a ring made after it.
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// The rings a play session that draws its own frames presents into.
#[derive(Debug)]
pub(super) struct PlayFrames {
    /// The ring the session was last told to present into.
    current: FrameRing,
    /// The ring shown before a resize, kept until the session has presented
    /// into `current`, so the Game View never goes blank in between.
    previous: Option<FrameRing>,
    scale: f64,
}

impl PlayFrames {
    pub(super) fn new(ring: FrameRing, scale: f64) -> Self {
        Self {
            current: ring,
            previous: None,
            scale,
        }
    }

    /// A new ring of `viewport`'s size, and the target that names it.
    pub(super) fn ring(
        viewport: PlayViewport,
    ) -> Result<(FrameRing, PresentTarget), FrameRingError> {
        let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        let ring_path = ring_directory().join(format!(
            "play-frames-{}-{generation}-{}.ring",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let ring = FrameRing::create(
            &ring_path,
            generation,
            viewport.width,
            viewport.height,
            FrameStorage::Memory,
        )?;
        let target = PresentTarget {
            ring_path,
            generation,
            width: viewport.width,
            height: viewport.height,
            scale: viewport.scale_factor,
        };
        Ok((ring, target))
    }

    /// Let the file of the ring the session presents into go, now the
    /// session maps it, so a crash on either side leaves none behind. A file
    /// that cannot go now goes with the ring.
    pub(super) fn unlink(&mut self) {
        let _ = self.current.unlink();
    }

    /// The size the session presents at.
    pub(super) fn size(&self) -> (u32, u32) {
        (self.current.width(), self.current.height())
    }

    /// Whether the session already presents at `viewport`'s size and scale.
    pub(super) fn fits(&self, viewport: PlayViewport) -> bool {
        self.size() == (viewport.width, viewport.height) && self.scale == viewport.scale_factor
    }

    /// Present into `ring` from now on. The ring shown so far stays until
    /// the session presents into the new one.
    pub(super) fn replace(&mut self, ring: FrameRing, scale: f64) {
        let shown = std::mem::replace(&mut self.current, ring);
        if has_frame(&shown) {
            self.previous = Some(shown);
        }
        self.scale = scale;
    }

    /// Let go of the ring shown before a resize once the session has
    /// presented into the new one.
    pub(super) fn settle(&mut self) {
        if has_frame(&self.current) {
            self.previous = None;
        }
    }

    /// The ring holding the frame to show.
    pub(super) fn shown(&self) -> &FrameRing {
        match &self.previous {
            Some(previous) if !has_frame(&self.current) => previous,
            _ => &self.current,
        }
    }
}

fn has_frame(ring: &FrameRing) -> bool {
    ring.newest_sequence() > 0
}
