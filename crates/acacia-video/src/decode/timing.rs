//! When a decoded frame is shown, and for how long.
//!
//! A container states presentation times in its own origin and its own units,
//! and it is allowed to state them badly: a track may begin at a nonzero or
//! negative time, individual frames may carry no timestamp at all, durations
//! may be absent or nonsense, and a stream spliced from two sources may step
//! backwards in the middle. None of that is a decode error, and a player that
//! forwards it unchanged misbehaves in ways that look like decoder bugs --
//! a clip that ends early, a surface stuck on one frame, a seek that fires
//! every tick because the picture keeps arriving from the past.
//!
//! So every backend runs its raw timestamps through [`FrameTimeline`] and the
//! engine has one answer rather than one per backend. What comes out is the
//! contract the rest of the crate may rely on:
//!
//! - **Presentation time is measured from the start of the video track**, not
//!   from the container's origin. A track whose first frame sits at ten
//!   seconds of container time presents that frame at zero. Seeking is stated
//!   in the same space, so a backend adds the origin back when it repositions
//!   the container and nowhere else.
//! - **A frame with no stated time is placed at the nominal rate** from
//!   wherever the sequence stands, so a container that times nothing still
//!   produces a strictly advancing sequence rather than a pile of frames at
//!   zero.
//! - **Presentation time never goes backwards or stands still.** A frame that
//!   does not advance on its predecessor is placed one duration after it.
//! - **A duration that is absent, not finite, or not positive becomes the
//!   nominal one**, so a frame is never shown for no time and never forever.
//! - **A seek restarts the sequence at the requested time**, which is what
//!   keeps the two fallbacks above correct after a reposition rather than
//!   counting from wherever the clip happened to start.
//!
//! What this deliberately does *not* do is reorder. Both shipped backends
//! output in presentation order -- that is rav1d's and libavcodec's contract,
//! not something re-derived here -- so a timestamp arriving out of order means
//! the container said so, and the repair above is what keeps a spliced stream
//! playing forward instead of seeking at every discontinuity.

/// Places decoded frames on a monotonic presentation timeline.
///
/// Constructed once per decoder open with the track's nominal frame rate and
/// its origin in container time, then asked to place each frame as it decodes.
#[derive(Clone, Debug)]
pub struct FrameTimeline {
    /// Seconds per frame when nothing else states one.
    nominal: f64,
    /// The container time of the track's first frame, subtracted from every
    /// timestamp. Learned from the container at open rather than from the
    /// first frame decoded: a decoder that seeks before it decodes anything
    /// would otherwise take its landing point for the start of the clip.
    origin: f64,
    /// Frames placed since the last reposition, for the missing-timestamp
    /// fallback.
    produced: usize,
    /// The last frame placed, so a timestamp that fails to advance can be
    /// repaired against it.
    last: Option<Placed>,
}

/// Where a frame landed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// Seconds from the start of the video track.
    pub pts: f64,
    /// How long the frame is shown, always finite and positive.
    pub duration: f64,
}

impl FrameTimeline {
    /// `frame_rate` is the track's nominal rate and `origin` the container
    /// time of its first frame. A rate that is not positive falls back to
    /// [`Self::FALLBACK_FRAME_RATE`], since every fallback here divides by it.
    pub fn new(frame_rate: f32, origin: f64) -> Self {
        let rate = if frame_rate.is_finite() && frame_rate > 0.0 {
            f64::from(frame_rate)
        } else {
            f64::from(Self::FALLBACK_FRAME_RATE)
        };
        Self {
            nominal: rate.recip(),
            origin: if origin.is_finite() { origin } else { 0.0 },
            produced: 0,
            last: None,
        }
    }

    /// Used when a track states no usable frame rate. Thirty is what the
    /// canonical profile's import path produces.
    pub const FALLBACK_FRAME_RATE: f32 = 30.0;

    /// Seconds per frame at the nominal rate.
    pub fn nominal_duration(&self) -> f64 {
        self.nominal
    }

    /// Place the next frame, given whatever the container said about it.
    ///
    /// `pts` and `duration` are in seconds and in container time; the result
    /// is in track time and always advances.
    pub fn place(&mut self, pts: Option<f64>, duration: Option<f64>) -> Placed {
        let duration = match duration {
            Some(duration) if duration.is_finite() && duration > 0.0 => duration,
            _ => self.nominal,
        };
        let stated = pts
            .filter(|pts| pts.is_finite())
            .map(|pts| pts - self.origin);
        let placed = match (stated, self.last) {
            // A timestamp that advances on its predecessor is taken as stated.
            (Some(pts), Some(last)) if pts > last.pts => pts,
            // One that does not is a discontinuity in the container rather
            // than a frame from the past, so the sequence keeps walking
            // forward by the frame it is replacing.
            (Some(_) | None, Some(last)) => last.pts + last.duration,
            // The first frame of a run. A negative one means the track begins
            // before the origin the container advertised, which is the origin
            // being wrong rather than a frame that precedes the clip.
            (Some(pts), None) => pts.max(0.0),
            // Nothing stated and nothing to walk from: the nominal rate is all
            // there is, counted from where a seek left the sequence.
            (None, None) => self.produced as f64 * self.nominal,
        };
        let placed = Placed {
            pts: placed,
            duration,
        };
        self.produced += 1;
        self.last = Some(placed);
        placed
    }

    /// Restart the sequence at `time` seconds of track time.
    ///
    /// Called by a backend after it repositions the container, so the two
    /// fallbacks count from the new position rather than from the clip's
    /// start.
    pub fn reset_to(&mut self, time: f64) {
        let time = if time.is_finite() { time.max(0.0) } else { 0.0 };
        self.produced = (time / self.nominal).floor() as usize;
        self.last = None;
    }

    /// The container time a seek to `time` of track time should ask for.
    pub fn container_time(&self, time: f64) -> f64 {
        self.origin + time
    }

    /// The clip's length in track time, given what the container stated.
    ///
    /// Length has to be measured in the same space as the timestamps or a seek
    /// clamps against a number the frames never reach, so the origin comes off
    /// here exactly as it comes off each frame. Both shipped containers state a
    /// duration spanning their own timeline rather than the track's -- MP4's
    /// `mvhd` and Matroska's segment `Duration` are both measured from the
    /// container's zero -- so this is a subtraction rather than a choice.
    ///
    /// A container that instead stated a length already excluding its origin
    /// would read short by the offset. Nothing the engine plays does: the
    /// canonical profile's origin is zero, where the two readings agree. It
    /// takes a fixture with a nonzero start to tell them apart, which is Lane
    /// 8a's to produce rather than something to guess at here.
    pub fn track_duration(&self, stated: f64) -> f64 {
        if !stated.is_finite() {
            return 0.0;
        }
        (stated - self.origin).max(0.0)
    }
}

#[cfg(test)]
#[path = "../tests/decode/timing/mod.rs"]
mod tests;
