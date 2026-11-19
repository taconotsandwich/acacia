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
    // cpal 0.18.2 keeps PulseAudio's negotiated buffer attributes private, so
    // PulseAudio reports what every host does: the frames per callback.
    AudioStreamBuffering {
        requested_frames,
        callback_frames: stream.buffer_size().ok(),
        ..Default::default()
    }
}
