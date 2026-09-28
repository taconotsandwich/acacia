use super::AudioState;
use crate::{AudioError, ConcurrencySettings};

impl AudioState {
    pub fn configure_concurrency(
        &mut self,
        name: &str,
        settings: ConcurrencySettings,
    ) -> Result<(), AudioError> {
        self.concurrency.lock().configure(name, settings)
    }

    pub fn concurrency_settings(&self, name: &str) -> Option<ConcurrencySettings> {
        self.concurrency.lock().settings(name)
    }

    pub fn remove_concurrency(&mut self, name: &str) -> Result<(), AudioError> {
        self.concurrency.lock().remove(name)
    }
}
