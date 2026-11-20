use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use cpal::{Data, FromSample, SampleFormat, SizedSample};

const CHUNK_FRAMES: usize = 1024;

/// Device sample conversion uses fixed storage and whole-frame chunks. CPAL
/// has already normalized byte order and packed 24-bit storage at this boundary.
pub(crate) struct DevicePcm {
    scratch: Vec<f32>,
    channels: usize,
    _reservation: Option<MemoryReservation>,
}

macro_rules! pcm_dispatch {
    ($data:expr, $buffer:ident, $method:ident, $callback:ident) => {
        match $data.sample_format() {
            SampleFormat::I8 => $buffer.$method::<i8>($data, $callback),
            SampleFormat::I16 => $buffer.$method::<i16>($data, $callback),
            SampleFormat::I24 => $buffer.$method::<cpal::I24>($data, $callback),
            SampleFormat::I32 => $buffer.$method::<i32>($data, $callback),
            SampleFormat::I64 => $buffer.$method::<i64>($data, $callback),
            SampleFormat::U8 => $buffer.$method::<u8>($data, $callback),
            SampleFormat::U16 => $buffer.$method::<u16>($data, $callback),
            SampleFormat::U24 => $buffer.$method::<cpal::U24>($data, $callback),
            SampleFormat::U32 => $buffer.$method::<u32>($data, $callback),
            SampleFormat::U64 => $buffer.$method::<u64>($data, $callback),
            SampleFormat::F64 => $buffer.$method::<f64>($data, $callback),
            _ => unreachable!("device sample format was validated before opening"),
        }
    };
}

impl DevicePcm {
    test_access! {
        pub(crate) fn new(
            channels: u16,
            format: SampleFormat,
            memory: Option<&AudioMemory>,
        ) -> Result<Self, AudioError> {
            if !(1..=64).contains(&channels)
                || crate::device_config::sample_format_rank(format).is_none()
            {
                return Err(AudioError::InvalidParameter {
                    name: "device sample format",
                    reason: "conversion requires PCM with 1..=64 channels",
                });
            }
            let samples = if format == SampleFormat::F32 {
                0
            } else {
                CHUNK_FRAMES * usize::from(channels)
            };
            let reservation = memory
                .filter(|_| samples != 0)
                .map(|memory| {
                    memory.reserve(
                        AudioMemoryCategory::Streams,
                        (samples * size_of::<f32>()) as u64,
                    )
                })
                .transpose()?;
            Ok(Self {
                scratch: vec![0.0; samples],
                channels: usize::from(channels),
                _reservation: reservation,
            })
        }
    }

    pub(crate) fn output(
        &mut self,
        data: &mut Data,
        mut render: impl FnMut(&mut [f32]) -> usize,
    ) -> usize {
        if data.sample_format() == SampleFormat::F32 {
            return render(data.as_slice_mut::<f32>().unwrap());
        }
        pcm_dispatch!(data, self, output_typed, render)
    }

    fn output_typed<T: SizedSample + FromSample<f32> + FromSample<i64>>(
        &mut self,
        data: &mut Data,
        mut render: impl FnMut(&mut [f32]) -> usize,
    ) -> usize {
        let mut missing = 0;
        let output = data.as_slice_mut::<T>().unwrap();
        let complete = output.len() / self.channels * self.channels;
        output[complete..].fill(T::EQUILIBRIUM);
        for chunk in output[..complete].chunks_mut(self.scratch.len()) {
            let pcm = &mut self.scratch[..chunk.len()];
            pcm.fill(0.0);
            missing += render(pcm);
            for (out, &value) in chunk.iter_mut().zip(pcm.iter()) {
                // Rust's float-to-integer cast saturates and maps NaN to zero.
                // The signed full-scale intermediate also handles unsigned
                // silence and the 24-bit types without overflowing at +1.0.
                *out = if T::FORMAT.is_float() {
                    T::from_sample(value)
                } else {
                    T::from_sample((f64::from(value) * 9_223_372_036_854_775_808.0) as i64)
                };
            }
        }
        missing
    }
    test_access! {

        #[cfg(any(not(target_os = "android"), any(test, feature = "test-support")))]
        pub(crate) fn input(&mut self, data: &Data, mut receive: impl FnMut(&[f32], usize)) {
            if data.sample_format() == SampleFormat::F32 {
                receive(data.as_slice::<f32>().unwrap(), 0);
                return;
            }
            pcm_dispatch!(data, self, input_typed, receive)
        }
    }

    #[cfg(any(not(target_os = "android"), any(test, feature = "test-support")))]
    fn input_typed<T: SizedSample>(&mut self, data: &Data, mut receive: impl FnMut(&[f32], usize))
    where
        f32: FromSample<T>,
    {
        let input = data.as_slice::<T>().unwrap();
        let complete = input.len() / self.channels * self.channels;
        for (index, chunk) in input[..complete].chunks(self.scratch.len()).enumerate() {
            let pcm = &mut self.scratch[..chunk.len()];
            for (out, &value) in pcm.iter_mut().zip(chunk) {
                *out = value.to_sample::<f32>();
            }
            receive(pcm, index * CHUNK_FRAMES);
        }
    }
}

#[cfg(test)]
#[path = "tests/device_pcm.rs"]
pub(crate) mod tests;
