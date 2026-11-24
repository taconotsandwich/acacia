use acacia_audio_codec::stream::decoder::storage::PreparedDecoder;

use super::set::StreamRequest;

use crate::voice::stream::StreamingVoiceProducer;
use acacia_audio_codec::StreamBufferOptionsInternal;
use acacia_audio_codec::stream::buffers::StreamBufferOptions;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

pub(crate) struct DecodeInput {
    pub(crate) samples: Vec<f32>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}
}

impl DecodeInput {
    pub(crate) fn new(samples: usize, memory: Option<&AudioMemory>) -> Result<Self, AudioError> {
        let bytes = samples
            .checked_mul(size_of::<f32>())
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or(AudioError::InvalidClipMetadata)?;
        let reservation = memory
            .map(|memory| memory.reserve(AudioMemoryCategory::Streams, bytes as u64))
            .transpose()?;
        let mut storage = Vec::new();
        storage.try_reserve_exact(samples).map_err(|_| {
            acacia_audio_core::error::decode_error("decode input allocation failed")
        })?;
        Ok(Self {
            samples: storage,
            _reservation: reservation,
        })
    }

    fn for_stream(
        buffers: StreamBufferOptions,
        producer: &StreamingVoiceProducer,
    ) -> Result<Self, AudioError> {
        let samples = (buffers.decode_frames as usize)
            .checked_mul(usize::from(producer.channels()))
            .ok_or(AudioError::InvalidClipMetadata)?;
        Self::new(samples, producer.memory())
    }
}
test_access! {

pub(crate) struct PreparedStreamRequest {
    pub(crate) request: StreamRequest,
    pub(crate) input: DecodeInput,
    pub(crate) release_input: Option<DecodeInput>,
    pub(crate) decoder: PreparedDecoder,
    pub(crate) release_decoder: Option<PreparedDecoder>,
}
}

impl StreamRequest {
    test_access! {
        pub(crate) fn prepare(self) -> Result<PreparedStreamRequest, AudioError> {
            self.buffers.validate()?;
            let prepare_decoder = |producer: &StreamingVoiceProducer| {
                PreparedDecoder::new(
                    self.codec,
                    self.source.clone(),
                    Some((self.source_rate, producer.channels())),
                    producer.memory(),
                )
            };
            let decoder = prepare_decoder(&self.producer)?;
            let release_decoder = self.release.as_ref().map(prepare_decoder).transpose()?;
            let input = DecodeInput::for_stream(self.buffers, &self.producer)?;
            let release_input = self
                .release
                .as_ref()
                .map(|producer| DecodeInput::for_stream(self.buffers, producer))
                .transpose()?;
            Ok(PreparedStreamRequest {
                request: self,
                input,
                release_input,
                decoder,
                release_decoder,
            })
        }
    }
}

impl PreparedStreamRequest {
    pub(crate) fn configure(&mut self, buffers: StreamBufferOptions) -> Result<(), AudioError> {
        if buffers == self.request.buffers {
            return Ok(());
        }
        let input = DecodeInput::for_stream(buffers, &self.request.producer)?;
        let release_input = self
            .request
            .release
            .as_ref()
            .map(|producer| DecodeInput::for_stream(buffers, producer))
            .transpose()?;
        let frames = buffers.capacity_frames(self.request.source_rate)?;
        self.request.producer.try_resize_buffer(frames)?;
        if let Some(release) = &mut self.request.release {
            release.try_resize_buffer(frames)?;
        }
        self.request.buffers = buffers;
        self.input = input;
        self.release_input = release_input;
        Ok(())
    }
}
