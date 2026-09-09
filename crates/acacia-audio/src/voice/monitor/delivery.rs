use super::{MarkerWriter, PlaybackState, RenderProgress, VoiceMonitor};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc, Mutex,
};

/// Producer-side publication staging. The device consumer only advances its
/// clock; this queue is drained by the renderer after that clock reaches each
/// publication. Neither its locks nor its payload destruction run on the device.
#[derive(Clone, Default)]
pub(crate) struct DeliveryQueue(Arc<Mutex<Vec<Publication>>>);

pub(super) struct DeliveryRoute {
    queue: DeliveryQueue,
    writer: Arc<Mutex<Option<MarkerWriter>>>,
    state: AtomicU8,
}

enum Publication {
    State {
        monitor: VoiceMonitor,
        state: PlaybackState,
        sample: u64,
    },
    Progress {
        monitor: VoiceMonitor,
        progress: RenderProgress,
        writer: Arc<Mutex<Option<MarkerWriter>>>,
    },
}

impl DeliveryQueue {
    pub(crate) fn deliver_through(&self, sample: u64) {
        self.0
            .lock()
            .expect("audio publication delivery")
            .retain_mut(|publication| {
                let at = match publication {
                    Publication::State { sample, .. } => *sample,
                    Publication::Progress { progress, .. } => {
                        progress.dsp_sample.saturating_add(progress.frames as u64)
                    }
                };
                if at > sample {
                    return true;
                }
                match publication {
                    Publication::State {
                        monitor,
                        state,
                        sample,
                    } => monitor.update(*state, *sample),
                    Publication::Progress {
                        monitor,
                        progress,
                        writer,
                    } => {
                        monitor.record_progress(
                            progress.clone(),
                            writer.lock().expect("audio marker delivery").as_mut(),
                        );
                    }
                }
                false
            });
    }

    pub(crate) fn retire(&self, sample: u64) {
        for publication in self
            .0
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
            }));
        }
    }

    pub(super) fn defer_status(&self, state: PlaybackState, sample: u64) -> bool {
        let Some(route) = &self.1 else {
            return false;
        };
        let previous = route.state.load(Ordering::Relaxed);
        if previous < PlaybackState::Finished as u8 && previous != state as u8 {
            route.state.store(state as u8, Ordering::Relaxed);
            route
                .queue
                .0
                .lock()
                .expect("audio status staging")
                .push(Publication::State {
                    monitor: Self(Arc::clone(&self.0), None),
                    state,
                    sample,
                });
        }
        true
    }

    pub(super) fn defer_progress(&self, progress: RenderProgress) {
        let route = self.1.as_ref().expect("deferred monitor");
        route
            .queue
            .0
            .lock()
            .expect("audio timeline staging")
            .push(Publication::Progress {
                monitor: Self(Arc::clone(&self.0), None),
                progress,
                writer: Arc::clone(&route.writer),
            });
    }
}

#[cfg(test)]
#[path = "../../tests/voice/delivery.rs"]
mod tests;
