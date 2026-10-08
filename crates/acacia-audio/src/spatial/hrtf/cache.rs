use std::sync::Arc;

use super::HrtfDataset;
use crate::{
    AudioError, AudioMemoryCategory,
    memory::{MemoryBudget, MemoryReservation},
};

#[derive(Default)]
pub(crate) struct Cache {
    datasets: Vec<Arc<HrtfDataset>>,
    storage: Option<MemoryReservation>,
}

impl Cache {
    pub(crate) fn collect(&mut self) {
        self.datasets
            .retain(|dataset| Arc::strong_count(dataset) > 1);
        if self.datasets.is_empty() {
            self.datasets = Vec::new();
            self.storage = None;
        }
    }

    pub(crate) fn get(&self, rate: u32) -> Option<Arc<HrtfDataset>> {
        self.datasets
            .iter()
            .find(|dataset| dataset.sample_rate() == rate)
            .map(Arc::clone)
    }

    pub(crate) fn insert(
        &mut self,
        dataset: Arc<HrtfDataset>,
        budget: &MemoryBudget,
    ) -> Result<Arc<HrtfDataset>, AudioError> {
        if let Some(existing) = self.get(dataset.sample_rate()) {
            return Ok(existing);
        }
        if self.datasets.len() == self.datasets.capacity() {
            let count = self.datasets.len() + 1;
            let storage = budget.reserve(
                AudioMemoryCategory::Dsp,
                (count * size_of::<Arc<HrtfDataset>>()) as u64,
            )?;
            let mut datasets = Vec::with_capacity(count);
            datasets.append(&mut self.datasets);
            self.datasets = datasets;
            self.storage = Some(storage);
        }
        self.datasets.push(Arc::clone(&dataset));
        Ok(dataset)
    }
}
