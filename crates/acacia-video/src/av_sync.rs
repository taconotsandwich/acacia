//! Audio/video synchronization decision logic.
//!
//! When a video carries an audio track, the audio sample clock is the master:
//! the video frame is chosen from the master time so it can never drift from the
//! sound. This module is pure (no audio or GPU dependency) so the decision is
//! exhaustively testable headlessly. [`crate::instance::VideoPlayback::advance_synced`]
//! consumes it.

use crate::decode::{frame_index_at, VideoFrame};

/// What to do with the currently-presented frame given the master clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncAction {
    /// Present this frame (it matches the master clock).
    Present(usize),
    /// Keep showing the current frame (master hasn't advanced past it).
    Hold(usize),
    /// We are behind the audio; skip ahead to catch up.
    Drop { from: usize, to: usize },
}

/// Decide which frame to present at `master_seconds`, given the frame currently
/// shown (`current`). `drop_threshold` is the lag (seconds) beyond which we
/// declare a drop rather than a normal present.
pub fn decide(
    frames: &[VideoFrame],
    master_seconds: f64,
    current: usize,
    drop_threshold: f64,
) -> SyncAction {
    if frames.is_empty() {
        return SyncAction::Hold(0);
    }
    let want = target_index(frames, master_seconds);
    if want == current {
        SyncAction::Hold(current)
    } else if want > current {
        let lag = master_seconds - frames[want].pts;
        if lag > drop_threshold {
            SyncAction::Drop {
                from: current,
                to: want,
            }
        } else {
            SyncAction::Present(want)
        }
    } else {
        // Master rewound (e.g. a loop wrap): jump back.
        SyncAction::Present(want)
    }
}

/// The frame index that should be displayed at `master_seconds`.
pub fn target_index(frames: &[VideoFrame], master_seconds: f64) -> usize {
    frame_index_at(frames, master_seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn frames(n: usize, secs: f64) -> Arc<[VideoFrame]> {
        (0..n)
            .map(|i| VideoFrame {
                rgba: vec![0; 4],
                width: 1,
                height: 1,
                pts: i as f64 * secs,
                duration: secs,
            })
            .collect()
    }

    #[test]
    fn holds_when_master_within_current_frame() {
        let f = frames(3, 0.1);
        assert_eq!(decide(&f, 0.05, 0, 0.2), SyncAction::Hold(0));
    }

    #[test]
    fn presents_next_frame_when_master_advances() {
        let f = frames(3, 0.1);
        assert_eq!(decide(&f, 0.15, 0, 0.2), SyncAction::Present(1));
    }

    #[test]
    fn drops_when_far_behind_audio() {
        let f = frames(5, 0.1);
        // Master at 0.35s while still showing frame 0 (lag 0.05s) with a 0.02s
        // threshold -> drop ahead to catch up.
        assert_eq!(
            decide(&f, 0.35, 0, 0.02),
            SyncAction::Drop { from: 0, to: 3 }
        );
    }

    #[test]
    fn presents_on_loop_rewind() {
        let f = frames(3, 0.1);
        // After a loop the master wrapped to ~0 while we were on the last frame.
        assert_eq!(decide(&f, 0.0, 2, 0.2), SyncAction::Present(0));
    }

    #[test]
    fn target_index_is_monotonic_until_wrap() {
        let f = frames(4, 0.1);
        let mut last = 0;
        for step in 0..40 {
            let t = step as f64 * 0.01;
            let idx = target_index(&f, t);
            assert!(idx >= last, "index must not move backward without a wrap");
            last = idx;
        }
        assert_eq!(target_index(&f, 99.0), 3); // clamps to last
    }
}
