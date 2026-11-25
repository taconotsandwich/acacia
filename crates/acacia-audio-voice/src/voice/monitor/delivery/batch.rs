use super::*;
use crate::voice::monitor::VoiceMonitorInternal;

pub struct PlaybackBatch {
    publications: DspVec<Publication>,
    streams: DspVec<crate::voice::stream::playback::StreamPlayback>,
}

impl Default for PlaybackBatch {
    fn default() -> Self {
        Self {
            publications: DspVec::retaining_capacity(),
            streams: DspVec::retaining_capacity(),
        }
    }
}

impl DeliveryQueue {
    pub fn recycle(&self, batch: &mut PlaybackBatch) {
        batch.finish();
        reuse(
            &mut self
                .0
                .publications
                .lock()
                .expect("audio publication recycling"),
            &mut batch.publications,
        );
        reuse(
            &mut self.0.streams.lock().expect("stream playback recycling"),
            &mut batch.streams,
        );
    }

    pub fn take(&self, batch: &mut PlaybackBatch) {
        batch.finish();
        std::mem::swap(
            &mut batch.publications,
            &mut self
                .0
                .publications
                .lock()
                .expect("audio publication staging"),
        );
        std::mem::swap(
            &mut batch.streams,
            &mut self.0.streams.lock().expect("stream playback staging"),
        );
    }
}

fn reuse<T>(pending: &mut DspVec<T>, recycled: &mut DspVec<T>) {
    assert!(recycled.is_empty());
    if recycled.capacity() > pending.capacity() {
        recycled.extend_reserved(pending.drain());
        std::mem::swap(pending, recycled);
    }
}

impl PlaybackBatch {
    /// Runs on the device consumer: no locks, allocation or payload destruction.
    pub fn consume(&mut self, start: u64, end: u64) {
        if start >= end {
            return;
        }
        for publication in &mut self.publications {
            match publication {
                Publication::State {
                    monitor,
                    state,
                    sample,
                    delivered,
                } => {
                    if !*delivered && *sample <= end {
                        monitor.update(*state, (*sample).max(start));
                        *delivered = true;
                    }
                }
                Publication::Progress {
                    monitor,
                    progress,
                    consumed,
                    ..
                } => {
                    if let Some(part) = progress.slice(start, end) {
                        let range = part.dsp_sample..part.dsp_sample + part.frames as u64;
                        monitor.record_progress(part, None);
                        if let Some(previous) = consumed {
                            previous.end = range.end;
                        } else {
                            *consumed = Some(range);
                        }
                    }
                }
            }
        }
        for stream in &self.streams {
            stream.consume(start, end);
        }
    }

    /// Runs when the producer recycles a block, or when the output owner drops
    /// it. Only markers for copied PCM are delivered; stale PCM has no progress.
    pub fn finish(&mut self) {
        for publication in self.publications.drain() {
            match publication {
                Publication::Progress {
                    monitor,
                    progress,
                    writer,
                    consumed: Some(range),
                } => {
                    if let Some(part) = progress.slice(range.start, range.end) {
                        monitor.0.timeline.record_markers(
                            part,
                            writer.lock().expect("audio marker delivery").as_mut(),
                        );
                    }
                }
                Publication::State {
                    monitor,
                    state,
                    sample,
                    delivered: false,
                } if state.is_terminal() => monitor.update(PlaybackState::Stopped, sample),
                _ => {}
            }
        }
        self.streams.clear();
    }
}

impl Drop for PlaybackBatch {
    fn drop(&mut self) {
        self.finish();
    }
}
