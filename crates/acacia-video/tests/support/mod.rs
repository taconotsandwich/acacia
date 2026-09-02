//! A backend that accepts everything, so a test can tell installation apart
//! from the software path by which backend answered.

use std::sync::Arc;

use acacia_video::{
    BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported, VideoAudioMetadata,
    VideoCodec, VideoContainer, VideoDecoder, VideoError, VideoFrame, VideoSource,
};

pub struct AcceptingBackend {
    id: BackendId,
}

impl AcceptingBackend {
    pub fn new(id: BackendId) -> Self {
        Self { id }
    }
}

impl DecodeBackend for AcceptingBackend {
    fn id(&self) -> BackendId {
        self.id
    }

    fn probe(&self, _request: &DecodeRequest) -> Result<(), Unsupported> {
        Ok(())
    }

    fn open(
        &self,
        _source: Arc<dyn VideoSource>,
        _options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError> {
        Ok(Box::new(EmptyDecoder))
    }

    fn is_terminal(&self) -> bool {
        false
    }
}

/// A decoder that is open and has nothing in it.
///
/// The test is about which backend answered, not about what it decoded, so
/// this reports the smallest coherent clip and ends immediately.
struct EmptyDecoder;

impl VideoDecoder for EmptyDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        Ok(None)
    }

    fn seek(&mut self, _time: f64) -> Result<(), VideoError> {
        Ok(())
    }

    fn dimensions(&self) -> (u32, u32) {
        (256, 256)
    }

    fn frame_rate(&self) -> f32 {
        30.0
    }

    fn duration(&self) -> f64 {
        0.0
    }

    fn frame_count(&self) -> Option<usize> {
        Some(0)
    }

    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        None
    }

    fn codec(&self) -> VideoCodec {
        VideoCodec::Av1
    }

    fn container(&self) -> VideoContainer {
        VideoContainer::WebM
    }
}
