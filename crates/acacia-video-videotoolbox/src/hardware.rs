//! The backend object VideoToolbox decoding is reached through.
//!
//! Built where VideoToolbox can decode, and in test builds everywhere so the
//! request shapes it refuses stay covered on hosts without Apple hardware.

use std::sync::Arc;

use acacia_video::{
    BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported, VideoCodec,
    VideoContainer, VideoDecoder, VideoError, VideoSource,
};

pub(crate) struct VideoToolboxBackend;

impl DecodeBackend for VideoToolboxBackend {
    fn id(&self) -> BackendId {
        BackendId::VideoToolbox
    }

    fn probe(&self, request: &DecodeRequest) -> Result<(), Unsupported> {
        if request.codec != VideoCodec::Av1 {
            return Err(Unsupported::Codec(request.codec.clone()));
        }
        if !demuxable(&request.container) {
            return Err(Unsupported::Container(request.container.clone()));
        }
        if let Some(audio) = &request.audio {
            if request.decode_audio && !audio.is_playable() {
                return Err(Unsupported::AudioCodec(audio.clone()));
            }
        }

        #[cfg(all(
            target_vendor = "apple",
            target_arch = "aarch64",
            not(any(target_os = "watchos", target_os = "tvos"))
        ))]
        if crate::ffi::is_av1_hardware_decode_supported() {
            return Ok(());
        }

        Err(Unsupported::NoDeviceSupport(
            "AV1 hardware decoding through VideoToolbox was requested".into(),
        ))
    }

    fn open(
        &self,
        source: Arc<dyn VideoSource>,
        options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError> {
        #[cfg(all(
            target_vendor = "apple",
            target_arch = "aarch64",
            not(any(target_os = "watchos", target_os = "tvos"))
        ))]
        {
            if !crate::ffi::is_av1_hardware_decode_supported() {
                return Err(VideoError::Unsupported(
                    "AV1 hardware decoding through VideoToolbox is not supported on this device"
                        .into(),
                ));
            }
            crate::decoder::VideoToolboxDecoder::open(source, options.decode_audio)
                .map(|decoder| Box::new(decoder) as Box<dyn VideoDecoder>)
        }
        #[cfg(not(all(
            target_vendor = "apple",
            target_arch = "aarch64",
            not(any(target_os = "watchos", target_os = "tvos"))
        )))]
        {
            let _ = (source, options);
            Err(VideoError::Unsupported(
                "VideoToolbox is available only on Apple platforms".into(),
            ))
        }
    }

    fn is_terminal(&self) -> bool {
        false
    }
}

fn demuxable(container: &VideoContainer) -> bool {
    matches!(
        container,
        VideoContainer::WebM | VideoContainer::Matroska | VideoContainer::Mp4
    )
}
