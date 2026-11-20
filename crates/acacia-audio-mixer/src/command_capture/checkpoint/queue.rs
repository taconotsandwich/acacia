use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::OnceLock;
test_access! {

#[derive(Debug)]
pub(super) struct CapturedQueue<T> {
    sender: crossbeam_channel::Sender<T>,
    receiver: crossbeam_channel::Receiver<T>,
    saved: OnceLock<Vec<T>>,
    capacity: usize,
    _storage: MemoryReservation,
}
}

impl<T> CapturedQueue<T> {
    pub(super) fn new(capacity: usize, memory: &AudioMemory) -> Result<Self, AudioError> {
        let storage = reserve::<T>(capacity, capacity, memory)?;
        let (sender, receiver) = crossbeam_channel::bounded(capacity);
        Ok(Self {
            sender,
            receiver,
            saved: OnceLock::new(),
            capacity,
            _storage: storage,
        })
    }
    test_access! {

        pub(super) fn push(&self, value: T) -> bool {
            self.sender.try_send(value).is_ok()
        }
    }
    test_access! {


        // Called off-thread only after the checkpoint's completion is acquired.
        // Keep both queue slots and the saved array admitted until this owner dies.
        pub(super) fn snapshot(&self) -> &[T] {
            self.saved.get_or_init(|| {
                let mut saved = Vec::with_capacity(self.capacity);
                saved.extend(self.receiver.try_iter());
                saved
            })
        }
    }
}

pub(super) fn reserve<T>(
    capacity: usize,
    saved_capacity: usize,
    memory: &AudioMemory,
) -> Result<MemoryReservation, AudioError> {
    // crossbeam-channel 0.5.17 keeps a stamp alongside each bounded slot.
    // Its private bookkeeping is outside engine-owned payload storage.
    #[cfg(target_has_atomic = "64")]
    type Stamp = std::sync::atomic::AtomicU64;
    #[cfg(not(target_has_atomic = "64"))]
    type Stamp = std::sync::atomic::AtomicUsize;
    let bytes = capacity
        .checked_mul(size_of::<(Stamp, T)>())
        .and_then(|bytes| bytes.checked_add(saved_capacity.checked_mul(size_of::<T>())?))
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or(AudioError::InvalidParameter {
            name: "command checkpoint queue",
            reason: "capacity exceeds the addressable range",
        })?;
    memory.reserve(AudioMemoryCategory::Recording, bytes as u64)
}
