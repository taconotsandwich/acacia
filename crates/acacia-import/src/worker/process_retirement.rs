use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(super) struct ProcessRetirement {
    state: Arc<Mutex<ProcessRetirementState>>,
}

impl ProcessRetirement {
    pub(super) fn new(callback: impl FnOnce() + Send + 'static) -> Self {
        Self {
            state: Arc::new(Mutex::new(ProcessRetirementState {
                callback: Some(Box::new(callback)),
                deferred: false,
            })),
        }
    }

    pub(super) fn defer(&self) {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .deferred = true;
    }

    pub(super) fn complete_if_owned(&self) {
        let callback = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (!state.deferred).then(|| state.callback.take()).flatten()
        };
        if let Some(callback) = callback {
            callback();
        }
    }

    pub(super) fn complete(&self) {
        let callback = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .callback
            .take();
        if let Some(callback) = callback {
            callback();
        }
    }
}

struct ProcessRetirementState {
    callback: Option<Box<dyn FnOnce() + Send>>,
    deferred: bool,
}
