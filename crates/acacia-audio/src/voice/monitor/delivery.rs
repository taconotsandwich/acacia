use super::{MarkerWriter, PlaybackState, RenderProgress, VoiceMonitor};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
};

/// Producer-side staging transferred with its PCM. Device consumption publishes
/// atomics; marker delivery and payload destruction remain on the producer.
#[derive(Clone, Default)]
pub(crate) struct DeliveryQueue(Arc<DeliveryData>);

#[derive(Default)]
struct DeliveryData {
    publications: Mutex<Vec<Publication>>,
    streams: Mutex<Vec<crate::voice::stream::playback::StreamPlayback>>,
    consumed: AtomicU64,
}

pub(super) struct DeliveryRoute {
    queue: DeliveryQueue,
    writer: Arc<Mutex<Option<MarkerWriter>>>,
    state: AtomicU8,
    rendered: AtomicBool,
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
        writer: Arc<Mutex<Option<MarkerWriter>>>,
        consumed: Option<std::ops::Range<u64>>,
    },
}

impl DeliveryQueue {
    pub(crate) fn stage_stream(&self, progress: crate::voice::stream::playback::StreamPlayback) {
        self.0
            .streams
            .lock()
            .expect("stream playback staging")
            .push(progress);
    }

    pub(crate) fn set_consumed(&self, sample: u64) {
        self.0.consumed.store(sample, Ordering::Relaxed);
    }

    pub(crate) fn retire(&self, sample: u64) {
        for publication in self
            .0
            .publications
            .lock()
            .expect("audio publication retirement")
            .drain(..)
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
        if self.1.is_none() {
            self.1 = Some(Arc::new(DeliveryRoute {
                queue,
                writer: Arc::new(Mutex::new(self.0.timeline.take_marker_writer())),
                state: AtomicU8::new(self.read().state as u8),
                rendered: AtomicBool::new(false),
            }));
        }
    }

    pub(super) fn defer_status(&self, state: PlaybackState, sample: u64) -> bool {
        let Some(route) = &self.1 else {
            return false;
        };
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
                publications.push(Publication::State {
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
            .push(Publication::Progress {
                monitor: Self(Arc::clone(&self.0), None),
                progress,
                writer: Arc::clone(&route.writer),
                consumed: None,
            });
    }
}

mod batch;
pub(crate) use batch::PlaybackBatch;

#[cfg(test)]
#[path = "../../tests/voice/delivery.rs"]
mod tests;
