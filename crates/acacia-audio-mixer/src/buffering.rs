/// Requested and effective buffering at the device's sample rate.
/// `None` means unknown or inapplicable; a reported zero is a known value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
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

impl AudioStreamBuffering {
    /// Replaces [`Self::requested_frames`].
    pub fn with_requested_frames(mut self, requested_frames: u32) -> Self {
        self.requested_frames = Some(requested_frames);
        self
    }

    /// Replaces [`Self::requested_latency_nanos`].
    pub fn with_requested_latency_nanos(mut self, requested_latency_nanos: u64) -> Self {
        self.requested_latency_nanos = Some(requested_latency_nanos);
        self
    }

    /// Replaces [`Self::callback_frames`].
    pub fn with_callback_frames(mut self, callback_frames: u32) -> Self {
        self.callback_frames = Some(callback_frames);
        self
    }

    /// Replaces [`Self::maximum_frames`].
    pub fn with_maximum_frames(mut self, maximum_frames: u32) -> Self {
        self.maximum_frames = Some(maximum_frames);
        self
    }

    /// Replaces [`Self::target_frames`].
    pub fn with_target_frames(mut self, target_frames: u32) -> Self {
        self.target_frames = Some(target_frames);
        self
    }

    /// Replaces [`Self::prebuffer_frames`].
    pub fn with_prebuffer_frames(mut self, prebuffer_frames: u32) -> Self {
        self.prebuffer_frames = Some(prebuffer_frames);
        self
    }

    /// Replaces [`Self::minimum_request_frames`].
    pub fn with_minimum_request_frames(mut self, minimum_request_frames: u32) -> Self {
        self.minimum_request_frames = Some(minimum_request_frames);
        self
    }

    /// Replaces [`Self::fragment_frames`].
    pub fn with_fragment_frames(mut self, fragment_frames: u32) -> Self {
        self.fragment_frames = Some(fragment_frames);
        self
    }

    /// Replaces [`Self::device_latency_nanos`].
    pub fn with_device_latency_nanos(mut self, device_latency_nanos: u64) -> Self {
        self.device_latency_nanos = Some(device_latency_nanos);
        self
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub fn stream_buffering(stream: &cpal::Stream, requested_frames: Option<u32>) -> AudioStreamBuffering {
    use cpal::traits::StreamTrait;
    // cpal 0.18.2 keeps PulseAudio's negotiated buffer attributes private, so
    // PulseAudio reports what every host does: the frames per callback.
    AudioStreamBuffering {
        requested_frames,
        callback_frames: stream.buffer_size().ok(),
        ..Default::default()
    }
}
