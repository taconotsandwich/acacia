use super::{MarkerWriter, PlaybackState, RenderProgress, VoiceMonitor};
use crate::voice::monitor::VoiceMonitorInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::vector::DspVec;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
};

/// Producer-side staging transferred with its PCM. Device consumption publishes
/// atomics; marker delivery and payload destruction remain on the producer.
#[derive(Clone)]
pub struct DeliveryQueue(Arc<DeliveryData>);

struct DeliveryData {
    publications: Mutex<DspVec<Publication>>,
    streams: Mutex<DspVec<crate::voice::stream::playback::StreamPlayback>>,
    consumed: AtomicU64,
    generation: AtomicU64,
    memory: acacia_audio_core::AudioMemory,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

pub(super) struct DeliveryRoute {
    queue: DeliveryQueue,
    writer: Arc<MarkerDelivery>,
    state: AtomicU8,
    rendered: AtomicBool,
    generation: u64,
    _storage: Arc<acacia_audio_core::memory::MemoryReservation>,
}

struct MarkerDelivery {
    writer: Mutex<Option<MarkerWriter>>,
    _storage: Arc<acacia_audio_core::memory::MemoryReservation>,
}

impl std::ops::Deref for MarkerDelivery {
    type Target = Mutex<Option<MarkerWriter>>;
    fn deref(&self) -> &Self::Target {
        &self.writer
    }
}

pub(super) fn storage_bytes() -> u64 {
    (acacia_audio_core::memory::arc_storage_bytes::<DeliveryRoute>()
        + acacia_audio_core::memory::arc_storage_bytes::<MarkerDelivery>()
        + acacia_audio_core::memory::arc_storage_bytes::<
            acacia_audio_core::memory::MemoryReservation,
        >()) as u64
}

impl Default for DeliveryQueue {
    fn default() -> Self {
        Self::new(&acacia_audio_core::AudioMemory::default())
            .expect("unlimited standalone delivery queue")
    }
}

enum Publication {
    State {
        monitor: VoiceMonitor,
        state: PlaybackState,
        sample: u64,
        delivered: bool,
    },
    Progress {
        monitor: VoiceMonitor,
        progress: RenderProgress,
        writer: Arc<MarkerDelivery>,
        consumed: Option<std::ops::Range<u64>>,
    },
}

impl DeliveryQueue {
    pub fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<DeliveryData>() as u64,
        )?;
        Ok(Self(Arc::new(DeliveryData {
            publications: Mutex::new(DspVec::retaining_capacity()),
            streams: Mutex::new(DspVec::retaining_capacity()),
            consumed: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            memory: memory.clone(),
            _storage: storage,
        })))
    }

    /// Admit both payload arrays before commands or source reads can publish.
    pub(crate) fn prepare(
        &self,
        publications: usize,
        streams: usize,
    ) -> Result<(), acacia_audio_core::AudioError> {
        let mut pending = self
            .0
            .publications
            .lock()
            .expect("audio publication admission");
        let mut playback = self.0.streams.lock().expect("stream playback admission");
        let pending_growth = pending.prepare_growth(publications, &self.0.memory)?;
        let playback_growth = playback.prepare_growth(streams, &self.0.memory)?;
        pending.commit_growth(pending_growth);
        playback.commit_growth(playback_growth);
        Ok(())
    }

    pub(crate) fn stage_stream(&self, progress: crate::voice::stream::playback::StreamPlayback) {
        self.0
            .streams
            .lock()
            .expect("stream playback staging")
            .push_reserved(progress);
    }

    pub fn set_consumed(&self, sample: u64) {
        self.0.consumed.store(sample, Ordering::Relaxed);
    }

    pub fn retire(&self, sample: u64) {
        self.0.generation.fetch_add(1, Ordering::Relaxed);
        self.0
            .streams
            .lock()
            .expect("stream playback retirement")
            .clear();
        for publication in self
            .0
            .publications
            .lock()
            .expect("audio publication retirement")
            .drain()
        {
            let monitor = match publication {
                Publication::State { monitor, .. } | Publication::Progress { monitor, .. } => {
                    monitor
                }
            };
            monitor.update(PlaybackState::Stopped, sample);
        }
    }
}

impl std::fmt::Debug for DeliveryQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeliveryQueue")
    }
}

impl VoiceMonitor {
    pub(crate) fn route_delivery(&mut self, queue: DeliveryQueue) {
        self.route_voice_delivery(queue, &mut None);
    }

    /// Routes the monitor of a voice built before it had a route. That voice
    /// already holds the only marker writer, which moves to the route here, so
    /// the markers it defers still reach the monitor and reach it once.
    pub(crate) fn route_voice_delivery(
        &mut self,
        queue: DeliveryQueue,
        held: &mut Option<MarkerWriter>,
    ) {
        if self.1.is_none() {
            let writer = held.take().or_else(|| self.0.timeline.take_marker_writer());
            self.1 = Some(Arc::new(DeliveryRoute {
                generation: queue.0.generation.load(Ordering::Relaxed),
                queue,
                writer: Arc::new(MarkerDelivery {
                    writer: Mutex::new(writer),
                    _storage: Arc::clone(&self.0.delivery_storage),
                }),
                state: AtomicU8::new(self.read().state as u8),
                rendered: AtomicBool::new(false),
                _storage: Arc::clone(&self.0.delivery_storage),
            }));
            // Apple initializes its pthread mutex on first lock. Do that while
            // preparing the route, before its first consumed block is recycled.
            drop(
                self.1
                    .as_ref()
                    .expect("prepared route")
                    .writer
                    .lock()
                    .expect("new marker delivery"),
            );
        }
    }

    pub(super) fn defer_status(&self, state: PlaybackState, sample: u64) -> bool {
        let Some(route) = &self.1 else {
            return false;
        };
        if route.generation != route.queue.0.generation.load(Ordering::Relaxed) {
            Self(Arc::clone(&self.0), None).update(PlaybackState::Stopped, sample);
            return true;
        }
        let previous = route.state.load(Ordering::Relaxed);
        // Each prepared block carries its current state. If an earlier block
        // misses its deadline, the next copied block still publishes playback.
        if !PlaybackState::from_code(previous).is_terminal() {
            route.state.store(state as u8, Ordering::Relaxed);
            let mut publications = route
                .queue
                .0
                .publications
                .lock()
                .expect("audio status staging");
            // A voice cancelled before rendering owns no queued PCM. Retire it
            // now, even while globally paused, so play/stop loops do not retain
            // an unlimited number of unheard monitors behind the frozen clock.
            if state.is_terminal() && !route.rendered.load(Ordering::Relaxed) {
                publications.retain(|publication| {
                    !matches!(publication, Publication::State { monitor, .. } if monitor == self)
                });
                Self(Arc::clone(&self.0), None)
                    .update(state, route.queue.0.consumed.load(Ordering::Relaxed));
                return true;
            }
            // Multiple controls at the same render boundary have no audio
            // between them; only the final state at that sample is observable.
            let pending = publications
                .iter_mut()
                .rev()
                .find(|publication| match publication {
                    Publication::State {
                        monitor,
                        sample: at,
                        ..
                    } => monitor == self && *at == sample,
                    Publication::Progress { .. } => false,
                });
            if let Some(Publication::State { state: queued, .. }) = pending {
                *queued = state;
            } else {
                publications.push_reserved(Publication::State {
                    monitor: Self(Arc::clone(&self.0), None),
                    state,
                    sample,
                    delivered: false,
                });
            }
        }
        true
    }

    pub(super) fn defer_progress(&self, progress: RenderProgress) {
        let route = self.1.as_ref().expect("deferred monitor");
        route.rendered.store(true, Ordering::Relaxed);
        route
            .queue
            .0
            .publications
            .lock()
            .expect("audio timeline staging")
            .push_reserved(Publication::Progress {
                monitor: Self(Arc::clone(&self.0), None),
                progress,
                writer: Arc::clone(&route.writer),
                consumed: None,
            });
    }
}

#[cfg(feature = "test-support")]
pub mod batch;
#[cfg(not(feature = "test-support"))]
mod batch;
pub use batch::PlaybackBatch;

#[cfg(test)]
#[path = "../../tests/voice/delivery.rs"]
mod tests;
