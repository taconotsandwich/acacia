use super::*;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;
use std::sync::mpsc::Receiver;
use std::thread::Thread;

/// Only an application-driven render may wait on disk. Replay captures have
/// no disk worker and retain their recorded acceptance decisions instead.
pub(super) struct WriterWait {
    clock: Arc<acacia_audio_clock::DspClock>,
    writer: Thread,
    progress: Receiver<()>,
}

impl WriterWait {
    pub(super) fn new(
        clock: Arc<acacia_audio_clock::DspClock>,
        writer: Thread,
        progress: Receiver<()>,
    ) -> Self {
        Self {
            clock,
            writer,
            progress,
        }
    }

    pub(super) fn active(&self) -> bool {
        self.clock.manual_output()
    }
    test_access! {

        pub(super) fn push(
            &self,
            producer: &mut rtrb::Producer<f32>,
            shared: &CaptureShared,
            samples: &[f32],
            channels: usize,
        ) -> usize {
            let mut accepted = 0;
            while accepted < samples.len() {
                if shared.stop.load(Ordering::Acquire) || shared.finished.load(Ordering::Acquire) {
                    break;
                }
                let count = (producer.slots() / channels * channels).min(samples.len() - accepted);
                if count != 0 {
                    let (_, remainder) =
                        producer.push_partial_slice(&samples[accepted..accepted + count]);
                    debug_assert!(remainder.is_empty());
                    accepted += count;
                }
                self.writer.unpark();
                if accepted < samples.len() && self.progress.recv().is_err() {
                    // A worker panic must not leave a manual caller waiting forever.
                    if !shared.finished.load(Ordering::Acquire) {
                        shared
                            .error
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .get_or_insert_with(|| "capture writer stopped before finishing".into());
                        shared.finished.store(true, Ordering::Release);
                    }
                    break;
                }
            }
            accepted / channels
        }
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/capture/manual.rs"]
mod tests;
