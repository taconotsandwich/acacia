use super::*;

#[derive(Default)]
pub(crate) struct PlaybackBatch {
    publications: Vec<Publication>,
    streams: Vec<crate::voice::stream::playback::StreamPlayback>,
}

impl DeliveryQueue {
    pub(crate) fn take(&self, batch: &mut PlaybackBatch) {
        batch.finish();
        batch.publications.append(
            &mut self
                .0
                .publications
                .lock()
                .expect("audio publication staging"),
        );
        batch
            .streams
            .append(&mut self.0.streams.lock().expect("stream playback staging"));
    }
}

impl PlaybackBatch {
    /// Runs on the device consumer: no locks, allocation or payload destruction.
    pub(crate) fn consume(&mut self, start: u64, end: u64) {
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
    pub(crate) fn finish(&mut self) {
        for publication in self.publications.drain(..) {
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
