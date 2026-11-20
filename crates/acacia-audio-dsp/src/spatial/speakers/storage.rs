use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};

pub(super) struct Storage {
    bytes: u64,
    reservation: MemoryReservation,
}

impl Storage {
    pub(super) fn new(memory: &AudioMemory) -> Result<Self, AudioError> {
        Ok(Self {
            bytes: 0,
            reservation: memory.reserve(AudioMemoryCategory::Dsp, 0)?,
        })
    }

    pub(super) fn vector<T>(&mut self, capacity: usize) -> Result<Vec<T>, AudioError> {
        self.admit(bytes::<T>(capacity)?)?;
        Ok(Vec::with_capacity(capacity))
    }

    pub(super) fn push<T>(&mut self, vector: &mut Vec<T>, value: T) -> Result<(), AudioError> {
        if vector.len() == vector.capacity() {
            let old = bytes::<T>(vector.capacity())?;
            let capacity = vector
                .capacity()
                .checked_mul(2)
                .ok_or_else(overflow)?
                .max(4);
            // The old allocation remains charged throughout reserve_exact.
            self.admit(bytes::<T>(capacity)?)?;
            vector.reserve_exact(capacity - vector.len());
            self.release_bytes(old);
        }
        vector.push(value);
        Ok(())
    }

    pub(super) fn release<T>(&mut self, vector: Vec<T>) {
        let bytes = bytes::<T>(vector.capacity()).expect("admitted vector capacity");
        drop(vector);
        self.release_bytes(bytes);
    }

    pub(super) fn finish(self) -> MemoryReservation {
        self.reservation
    }

    fn admit(&mut self, bytes: u64) -> Result<(), AudioError> {
        let total = self.bytes.checked_add(bytes).ok_or_else(overflow)?;
        self.reservation.grow_to(total)?;
        self.bytes = total;
        Ok(())
    }

    fn release_bytes(&mut self, bytes: u64) {
        self.bytes -= bytes;
        drop(self.reservation.split(bytes));
    }
}

fn bytes<T>(capacity: usize) -> Result<u64, AudioError> {
    capacity
        .checked_mul(size_of::<T>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .map(|bytes| bytes as u64)
        .ok_or_else(overflow)
}

fn overflow() -> AudioError {
    AudioError::InvalidParameter {
        name: "speaker panner",
        reason: "storage exceeds the addressable range",
    }
}
