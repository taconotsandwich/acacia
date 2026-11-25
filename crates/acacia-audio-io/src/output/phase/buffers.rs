use std::ptr::NonNull;

use objc2_core_audio_types::{AudioBuffer, AudioBufferList};

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

pub(crate) struct PlanarBuffer {
    channels: usize,
    interleaved: Box<[f32]>,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}

impl PlanarBuffer {
    test_access! {
        pub(crate) fn new(
            channels: u16,
            chunk_frames: usize,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            let invalid = || AudioError::InvalidParameter {
                name: "PHASE conversion capacity",
                reason: "requires 1..=64 channels and a nonzero representable buffer size",
            };
            if !(1..=64).contains(&channels) {
                return Err(invalid());
            }
            let channels = usize::from(channels);
            let samples = chunk_frames.checked_mul(channels).ok_or_else(invalid)?;
            let bytes = samples
                .checked_mul(size_of::<f32>())
                .filter(|bytes| *bytes != 0 && *bytes <= isize::MAX as usize)
                .ok_or_else(invalid)?;
            let reservation = memory.reserve(AudioMemoryCategory::Streams, bytes as u64)?;
            let mut interleaved = Vec::new();
            interleaved
                .try_reserve_exact(samples)
                .map_err(|error| AudioError::Device(format!("PHASE conversion storage: {error}")))?;
            interleaved.resize(samples, 0.0);
            Ok(Self {
                channels,
                interleaved: interleaved.into_boxed_slice(),
                _reservation: reservation,
            })
        }
    }

    /// Renders `frames` into PHASE's planar output buffers.
    ///
    /// # Safety
    ///
    /// PHASE must supply the complete flexible AudioBufferList and each
    /// buffer's valid writable allocation. This checks the declared frame/channel
    /// bounds before rendering can advance the clock or write any samples.
    pub(crate) unsafe fn output(
        &mut self,
        mut output: NonNull<AudioBufferList>,
        frames: u32,
        mut render: impl FnMut(&mut [f32]) -> usize,
    ) -> Result<usize, ()> {
        // SAFETY: the caller guarantees `output` points to a live, exclusive list.
        let list = unsafe { output.as_mut() };
        if list.mNumberBuffers as usize != self.channels {
            return Err(());
        }
        let bytes = frames.checked_mul(size_of::<f32>() as u32).ok_or(())?;
        // SAFETY: the caller supplies the complete flexible array, and its
        // declared length was checked against `self.channels` above.
        let buffers = unsafe {
            std::slice::from_raw_parts_mut(
                std::ptr::addr_of_mut!(list.mBuffers).cast::<AudioBuffer>(),
                self.channels,
            )
        };
        if buffers.iter().any(|buffer| {
            buffer.mNumberChannels != 1
                || buffer.mDataByteSize < bytes
                || (frames != 0 && buffer.mData.is_null())
        }) {
            return Err(());
        }
        let mut offset = 0;
        let frames = frames as usize;
        let mut missing = 0;
        while offset < frames {
            let count = (frames - offset).min(self.interleaved.len() / self.channels);
            let interleaved = &mut self.interleaved[..count * self.channels];
            missing += render(interleaved);
            for (channel, buffer) in buffers.iter_mut().enumerate() {
                // SAFETY: each buffer holds at least `frames` writable samples
                // (checked above) and `offset + count <= frames`.
                let destination = unsafe {
                    std::slice::from_raw_parts_mut(buffer.mData.cast::<f32>().add(offset), count)
                };
                for (sample, frame) in destination
                    .iter_mut()
                    .zip(interleaved.chunks_exact(self.channels))
                {
                    *sample = frame[channel];
                }
            }
            offset += count;
        }
        Ok(missing)
    }
}

#[cfg(test)]
#[path = "../../tests/output/phase/buffers.rs"]
pub(crate) mod tests;
