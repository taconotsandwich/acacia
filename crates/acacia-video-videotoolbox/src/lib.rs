//! AV1 hardware decoding through VideoToolbox on Apple platforms.

use std::sync::Arc;

use acacia_video::{
    BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported, VideoCodec,
    VideoContainer, VideoDecoder, VideoError, VideoSource,
};

#[cfg(all(
    target_vendor = "apple",
    target_arch = "aarch64",
    not(any(target_os = "watchos", target_os = "tvos"))
))]
mod decoder;
#[cfg(all(
    target_vendor = "apple",
    target_arch = "aarch64",
    not(any(target_os = "watchos", target_os = "tvos"))
))]
mod ffi;

// Off the supported Apple targets nothing in the library constructs this type,
// because `backend` returns `None` there. It still exists so the trait
// implementation stays a single definition and so the tests that assert the
// codec, container, and audio refusals -- answers that need no hardware -- run
// on every platform the workspace builds on.
#[cfg_attr(
    not(all(
        target_vendor = "apple",
        target_arch = "aarch64",
        not(any(target_os = "watchos", target_os = "tvos"))
    )),
    allow(dead_code)
)]
struct VideoToolboxBackend;

/// Build the VideoToolbox backend when the target's deployment floor includes
/// every imported framework entry point.
///
/// Acacia's arm64 macOS, iOS, and visionOS targets meet that floor. Intel
/// macOS, tvOS, watchOS, and non-Apple targets return `None` rather than leave
/// a strong framework import that can fail while the process is loading.
///
/// [`DecodeOptions::threads`](acacia_video::DecodeOptions::threads) does not
/// apply to this backend. VideoToolbox schedules one hardware decode engine;
/// it does not expose a software thread pool for a caller to size.
pub fn backend() -> Option<Arc<dyn DecodeBackend>> {
    #[cfg(all(
        target_vendor = "apple",
        target_arch = "aarch64",
        not(any(target_os = "watchos", target_os = "tvos"))
    ))]
    {
        Some(Arc::new(VideoToolboxBackend))
    }
    #[cfg(not(all(
        target_vendor = "apple",
        target_arch = "aarch64",
        not(any(target_os = "watchos", target_os = "tvos"))
    )))]
    {
        None
    }
}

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
        if ffi::is_av1_hardware_decode_supported() {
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
            if !ffi::is_av1_hardware_decode_supported() {
                return Err(VideoError::Unsupported(
                    "AV1 hardware decoding through VideoToolbox is not supported on this device"
                        .into(),
                ));
            }
            decoder::VideoToolboxDecoder::open(source, options.decode_audio)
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

#[cfg_attr(
    not(all(
        target_vendor = "apple",
        target_arch = "aarch64",
        not(any(target_os = "watchos", target_os = "tvos"))
    )),
    allow(dead_code)
)]
fn demuxable(container: &VideoContainer) -> bool {
    matches!(
        container,
        VideoContainer::WebM | VideoContainer::Matroska | VideoContainer::Mp4
    )
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
