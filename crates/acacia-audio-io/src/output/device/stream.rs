#[cfg(target_arch = "wasm32")]
use super::super::web_stream::Stream as NativeStream;
#[cfg(target_os = "ios")]
use crate::apple_io::Stream as NativeStream;
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
use cpal::{Stream as NativeStream, traits::StreamTrait};
pub(super) enum PlatformStream {
    Native(NativeStream),
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    Phase(super::super::phase::Stream),
}

impl PlatformStream {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub(super) fn play(&self) -> Result<(), super::super::OutputError> {
        match self {
            #[cfg(not(target_os = "ios"))]
            Self::Native(stream) => stream.play().map_err(super::super::OutputError::StartStream),
            #[cfg(target_os = "ios")]
            Self::Native(stream) => stream.play().map_err(super::super::OutputError::Audio),
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            Self::Phase(stream) => stream.play().map_err(super::super::OutputError::Platform),
        }
    }

    pub(super) fn pause(&self) -> Result<(), super::super::OutputError> {
        match self {
            #[cfg(not(target_os = "ios"))]
            Self::Native(stream) => stream.pause().map_err(super::super::OutputError::Stream),
            #[cfg(target_os = "ios")]
            Self::Native(stream) => stream.pause().map_err(super::super::OutputError::Audio),
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            Self::Phase(stream) => {
                stream.pause();
                Ok(())
            }
        }
    }

    pub(super) fn buffering(&self, requested: Option<u32>) -> acacia_audio_mixer::buffering::AudioStreamBuffering {
        match self {
            #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
            Self::Native(stream) => acacia_audio_mixer::buffering::stream_buffering(stream, requested),
            #[cfg(any(target_os = "ios", target_arch = "wasm32"))]
            Self::Native(_) => {
                let _ = requested;
                Default::default()
            }
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            Self::Phase(_) => Default::default(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn route(&self) -> Option<acacia_audio_mixer::backend::DeviceRoute> {
        match self {
            #[cfg(not(target_os = "ios"))]
            Self::Native(stream) => acacia_audio_mixer::backend::stream_route(stream),
            #[cfg(target_os = "ios")]
            Self::Native(_) => None,
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            Self::Phase(_) => None,
        }
    }
}
