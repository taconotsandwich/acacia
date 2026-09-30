use super::*;

impl AnalyzerRecording {
    pub(crate) fn clip_write(
        &mut self,
        write: impl FnOnce(Option<RecordedClipWrite>) -> RecordedClipWrite,
    ) {
        self.processed = true;
        let Some(trace) = &self.trace else {
            write(None);
            return;
        };
        if let Some(replay) = &trace.replay {
            let cursor = replay.cursor.fetch_add(1, Ordering::Relaxed);
            if let Some(RecordedAnalyzerObservation {
                event: RecordedAnalyzerEvent::ClipWrite(expected),
                ..
            }) = replay.observations.get(cursor)
                && write(Some(*expected)) == *expected
            {
                return;
            }
            replay.failed.store(true, Ordering::Relaxed);
            return;
        }
        let observed = write(None);
        if let Some(capture) = &trace.capture {
            capture.record_analyzer(RecordedAnalyzerObservation {
                analyzer: trace.id,
                event: RecordedAnalyzerEvent::ClipWrite(observed),
            });
        }
    }

    pub(crate) fn replaying(&self) -> bool {
        self.trace
            .as_ref()
            .is_some_and(|trace| trace.replay.is_some())
    }

    pub(crate) fn pcm_state(&mut self, native: (bool, bool)) -> (bool, bool) {
        self.processed = true;
        let Some(trace) = &self.trace else {
            return native;
        };
        if let Some(replay) = &trace.replay {
            let cursor = replay.cursor.fetch_add(1, Ordering::Relaxed);
            if let Some(RecordedAnalyzerObservation {
                event: RecordedAnalyzerEvent::PcmState { closed, finished },
                ..
            }) = replay.observations.get(cursor)
                && (!native.0 || *closed)
                && (!native.1 || *finished)
            {
                return (*closed, *finished);
            }
            replay.failed.store(true, Ordering::Relaxed);
            return (true, true);
        }
        if let Some(capture) = &trace.capture {
            capture.record_analyzer(RecordedAnalyzerObservation {
                analyzer: trace.id,
                event: RecordedAnalyzerEvent::PcmState {
                    closed: native.0,
                    finished: native.1,
                },
            });
        }
        native
    }

    pub(crate) fn pcm_write(&mut self, frames: usize, native: usize) -> usize {
        self.processed = true;
        let Some(trace) = &self.trace else {
            return native;
        };
        if let Some(replay) = &trace.replay {
            let cursor = replay.cursor.fetch_add(1, Ordering::Relaxed);
            if let Some(RecordedAnalyzerObservation {
                event:
                    RecordedAnalyzerEvent::PcmWrite {
                        frames: expected,
                        accepted,
                    },
                ..
            }) = replay.observations.get(cursor)
                && *expected == frames
                && *accepted <= native
            {
                return *accepted;
            }
            replay.failed.store(true, Ordering::Relaxed);
            return 0;
        }
        if let Some(capture) = &trace.capture {
            capture.record_analyzer(RecordedAnalyzerObservation {
                analyzer: trace.id,
                event: RecordedAnalyzerEvent::PcmWrite {
                    frames,
                    accepted: native,
                },
            });
        }
        native
    }
}
