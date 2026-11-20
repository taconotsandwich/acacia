use std::any::Any;
use std::sync::Arc;

use crate::{
    AudioError, AudioMemoryCategory,
    memory::{MemoryBudget, MemoryReservation},
};

/// The KEMAR HRTF datasets built for this runtime, one per sample rate. The
/// dataset type belongs to the spatial crate, so entries are stored without
/// it and read back by downcasting.
#[derive(Default)]
pub(crate) struct Cache {
    datasets: Vec<(u32, Arc<dyn Any + Send + Sync>)>,
    storage: Option<MemoryReservation>,
}

impl Cache {
    pub(crate) fn collect(&mut self) {
        self.datasets
            .retain(|(_, dataset)| Arc::strong_count(dataset) > 1);
        if self.datasets.is_empty() {
            self.datasets = Vec::new();
            self.storage = None;
        }
    }

    pub(crate) fn get<T: Send + Sync + 'static>(&self, rate: u32) -> Option<Arc<T>> {
        self.datasets
            .iter()
            .find(|(dataset_rate, dataset)| *dataset_rate == rate && dataset.is::<T>())
            .and_then(|(_, dataset)| Arc::clone(dataset).downcast().ok())
    }

    pub(crate) fn insert<T: Send + Sync + 'static>(
        &mut self,
        rate: u32,
        dataset: Arc<T>,
        budget: &MemoryBudget,
    ) -> Result<Arc<T>, AudioError> {
        if let Some(existing) = self.get(rate) {
            return Ok(existing);
        }
        if self.datasets.len() == self.datasets.capacity() {
            let count = self.datasets.len() + 1;
            let storage = budget.reserve(
                AudioMemoryCategory::Dsp,
                (count * size_of::<(u32, Arc<dyn Any + Send + Sync>)>()) as u64,
            )?;
            let mut datasets = Vec::with_capacity(count);
            datasets.append(&mut self.datasets);
            self.datasets = datasets;
            self.storage = Some(storage);
        }
        self.datasets.push((rate, Arc::clone(&dataset) as _));
        Ok(dataset)
    }
}

#[cfg(all(test, feature = "hrtf"))]
#[path = "../../tests/hrtf_cache.rs"]
mod tests;
