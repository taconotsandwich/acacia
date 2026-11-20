use super::{Allocation, Payload};
use crate::memory::{MemoryBudget, MemoryReservation};
use crate::{AudioError, AudioMemoryCategory};

pub(crate) struct Record {
    pub(super) value: Option<Allocation>,
    next: Option<Box<Record>>,
    _storage: MemoryReservation,
}

impl Record {
    pub(super) fn new(
        value: Option<Allocation>,
        budget: &MemoryBudget,
    ) -> Result<Box<Self>, AudioError> {
        let storage = budget.reserve(AudioMemoryCategory::Dsp, size_of::<Self>() as u64)?;
        Ok(Self::from_reservation(value, storage))
    }

    pub(super) fn from_reservation(
        value: Option<Allocation>,
        storage: MemoryReservation,
    ) -> Box<Self> {
        Box::new(Self {
            value,
            next: None,
            _storage: storage,
        })
    }
}

#[derive(Default)]
pub(super) struct Records {
    head: Option<Box<Record>>,
}

impl Records {
    pub(super) fn contains(&self, payload: &Payload) -> bool {
        self.iter()
            .any(|allocation| allocation.payload.key() == payload.key())
    }

    pub(super) fn push(&mut self, mut record: Box<Record>) {
        debug_assert!(record.value.is_some() && record.next.is_none());
        record.next = self.head.take();
        self.head = Some(record);
    }

    pub(super) fn append(&mut self, mut other: Self) {
        while let Some(mut record) = other.head.take() {
            other.head = record.next.take();
            self.push(record);
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Allocation> {
        let mut next = self.head.as_deref();
        std::iter::from_fn(move || {
            let record = next?;
            next = record.next.as_deref();
            record.value.as_ref()
        })
    }

    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Allocation> {
        let mut next = self.head.as_deref_mut();
        std::iter::from_fn(move || {
            let record = next.take()?;
            next = record.next.as_deref_mut();
            record.value.as_mut()
        })
    }

    pub(super) fn collect(&mut self) {
        let mut next = &mut self.head;
        while let Some(record) = next.as_ref() {
            if record
                .value
                .as_ref()
                .expect("sample record")
                .payload
                .alive()
            {
                next = &mut next.as_mut().expect("sample record").next;
            } else {
                let mut record = next.take().expect("sample record");
                *next = record.next.take();
            }
        }
    }
}

impl Drop for Records {
    fn drop(&mut self) {
        while let Some(mut record) = self.head.take() {
            self.head = record.next.take();
        }
    }
}
