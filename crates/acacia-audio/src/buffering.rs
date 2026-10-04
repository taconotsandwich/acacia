/// Requested and effective buffering at the device's sample rate.
/// `None` means unknown or inapplicable; a reported zero is a known value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioStreamBuffering {
    /// Frame request passed to the host, after configuration selection or fallback.
    pub requested_frames: Option<u32>,
    pub requested_latency_nanos: Option<u64>,
    /// Host-reported nominal callback size; individual callbacks can differ.
    pub callback_frames: Option<u32>,
    pub maximum_frames: Option<u32>,
    pub target_frames: Option<u32>,
    pub prebuffer_frames: Option<u32>,
    /// Minimum playback request, distinct from the callback size.
    pub minimum_request_frames: Option<u32>,
    pub fragment_frames: Option<u32>,
    /// Configured device latency, distinct from the current playback queue delay.
    pub device_latency_nanos: Option<u64>,
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) fn stream_buffering(
    stream: &cpal::Stream,
    requested_frames: Option<u32>,
) -> AudioStreamBuffering {
    use cpal::traits::StreamTrait;
    #[cfg(all(
        feature = "pulseaudio",
        any(
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd"
        )
    ))]
    if let cpal::platform::StreamInner::PulseAudio(stream) = stream.as_inner() {
        return stream.buffering().map_or_else(
            |_| AudioStreamBuffering::default(),
            |value| AudioStreamBuffering {
                requested_frames: value.requested_frames,
                requested_latency_nanos: value
                    .requested_latency
                    .map(|duration| duration.as_nanos().min(u128::from(u64::MAX)) as u64),
                callback_frames: None,
                maximum_frames: value.maximum_frames,
                target_frames: value.target_frames,
                prebuffer_frames: value.prebuffer_frames,
                minimum_request_frames: value.minimum_request_frames,
                fragment_frames: value.fragment_frames,
                device_latency_nanos: value
                    .device_latency
                    .map(|duration| duration.as_nanos().min(u128::from(u64::MAX)) as u64),
            },
        );
    }
    AudioStreamBuffering {
        requested_frames,
        callback_frames: stream.buffer_size().ok(),
        ..Default::default()
    }
}
