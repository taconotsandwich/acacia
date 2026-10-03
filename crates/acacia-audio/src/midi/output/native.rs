use super::*;
use std::thread::JoinHandle;
use std::time::Duration;

pub(super) struct Worker(JoinHandle<()>);

impl Worker {
    pub fn new(
        shared: Arc<Shared>,
        mut sink: crate::midi::backend::OutputSink,
    ) -> Result<Self, AudioError> {
        Ok(Self(
            std::thread::Builder::new()
                .name("acacia-midi-output".into())
                .spawn(move || {
                    loop {
                        match pump::step(&shared, sink.as_mut()) {
                            pump::Step::Sent => {}
                            pump::Step::Stopped => break,
                            pump::Step::Waiting => {
                                let state = shared.lock();
                                if state.stopping {
                                    break;
                                }
                                let delay = if state.scheduler.status().pending == 0 {
                                    Duration::from_millis(100)
                                } else {
                                    Duration::from_millis(1)
                                };
                                drop(
                                    shared
                                        .wake
                                        .wait_timeout(state, delay)
                                        .unwrap_or_else(std::sync::PoisonError::into_inner),
                                );
                            }
                        }
                    }
                    drop(sink);
                    pump::finish(&shared);
                })?,
        ))
    }

    pub fn close(self) -> Result<(), AudioError> {
        self.0
            .join()
            .map_err(|_| AudioError::Device("MIDI output worker panicked".into()))
    }
}
