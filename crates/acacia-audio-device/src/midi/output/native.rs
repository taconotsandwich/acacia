use super::*;
use std::thread::JoinHandle;
use std::time::Duration;
test_access! {

pub(super) struct Worker(JoinHandle<()>);
}

struct Task {
    shared: Arc<Shared>,
    sink: crate::midi::backend::OutputSink,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Worker {
    pub fn new(
        shared: Arc<Shared>,
        sink: crate::midi::backend::OutputSink,
    ) -> Result<Self, AudioError> {
        let storage = shared
            .storage
            .reserve_additional(size_of::<Task>() as u64)?;
        let task = Task {
            shared,
            sink,
            _storage: storage,
        };
        Ok(Self(
            std::thread::Builder::new()
                .name("acacia-midi-output".into())
                .spawn(move || task.run())?,
        ))
    }

    pub fn close(self) -> Result<(), AudioError> {
        self.0
            .join()
            .map_err(|_| AudioError::Device("MIDI output worker panicked".into()))
    }
}

impl Task {
    fn run(mut self) {
        loop {
            match pump::step(&self.shared, self.sink.as_mut()) {
                pump::Step::Sent => {}
                pump::Step::Stopped => break,
                pump::Step::Waiting => {
                    let state = self.shared.lock();
                    if state.stopping {
                        break;
                    }
                    let delay = if state.scheduler.status().pending == 0 {
                        Duration::from_millis(100)
                    } else {
                        Duration::from_millis(1)
                    };
                    drop(
                        self.shared
                            .wake
                            .wait_timeout(state, delay)
                            .unwrap_or_else(std::sync::PoisonError::into_inner),
                    );
                }
            }
        }
        drop(self.sink);
        pump::finish(&self.shared);
    }
}
