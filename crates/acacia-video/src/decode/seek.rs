use super::{VideoError, VideoFrame};

/// Tracks which decoded frame completes one backend seek.
///
/// Backends differ in how they flush and reorder, but not in how a target maps
/// to output. This value keeps that mapping shared: ordinary targets discard
/// frames ending before them, while the clamped duration endpoint retains the
/// final decoded frame until the backend reaches end of stream.
pub struct SeekLanding {
    target: f64,
    endpoint: bool,
    last: Option<VideoFrame>,
}

impl SeekLanding {
    /// Validate and clamp a requested time against `duration`.
    pub fn new(requested: f64, duration: f64) -> Result<Self, VideoError> {
        if !requested.is_finite() {
            return Err(VideoError::Decode(format!(
                "seek to {requested}s: out of range"
            )));
        }
        let duration = if duration.is_finite() && duration > 0.0 {
            duration
        } else {
            0.0
        };
        let target = if duration > 0.0 {
            requested.clamp(0.0, duration)
        } else {
            requested.max(0.0)
        };
        Ok(Self {
            target,
            endpoint: duration > 0.0 && target == duration,
            last: None,
        })
    }

    /// The clamped track time the container must seek around.
    pub fn target(&self) -> f64 {
        self.target
    }

    /// Consider one frame decoded after the enclosing random-access point.
    ///
    /// `Some` is the landing frame and completes an ordinary seek. `None`
    /// means the backend must keep decoding. At the duration endpoint every
    /// frame is retained in turn so [`Self::finish`] can return the last one.
    pub fn accept(&mut self, frame: VideoFrame) -> Option<VideoFrame> {
        if self.endpoint {
            self.last = Some(frame);
            return None;
        }
        if frame.pts + frame.duration <= self.target {
            return None;
        }
        Some(frame)
    }

    /// Complete a seek whose decode-forward reached end of stream.
    pub fn finish(self) -> Option<VideoFrame> {
        self.last
    }
}
