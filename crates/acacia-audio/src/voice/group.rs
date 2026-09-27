use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

const WAITING: u64 = u64::MAX;
const CANCELLED: u64 = u64::MAX - 1;

/// A group keeps every source at its initial frame until all producers are
/// primed. Only the render thread opens it, before rendering any group member.
#[derive(Debug)]
pub(crate) struct GroupStart {
    producers: Box<[Arc<AtomicBool>]>,
    sample: AtomicU64,
}

impl GroupStart {
    pub(crate) fn new(producers: Vec<Arc<AtomicBool>>) -> Self {
        Self {
            producers: producers.into_boxed_slice(),
            sample: AtomicU64::new(WAITING),
        }
    }

    pub(crate) fn prepare(&self, sample: u64) {
        if self.sample.load(Ordering::Acquire) == WAITING && self.primed() {
            let _ = self.sample.compare_exchange(
                WAITING,
                sample.min(CANCELLED - 1),
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    pub(crate) fn primed(&self) -> bool {
        self.producers
            .iter()
            .all(|primed| primed.load(Ordering::Acquire))
    }

    pub(crate) fn cancel(&self) {
        let _ =
            self.sample
                .compare_exchange(WAITING, CANCELLED, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(crate) fn sample(&self) -> Option<u64> {
        let sample = self.sample.load(Ordering::Acquire);
        (sample < CANCELLED).then_some(sample)
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.sample.load(Ordering::Acquire) == CANCELLED
    }
}
