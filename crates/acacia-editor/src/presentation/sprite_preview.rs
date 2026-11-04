//! The sprite clip preview's player: a real `Animator2D` playing what the Animation
//! panel shows, so its timing is the runtime's and not a copy of it.
//!
//! The clip is built from the panel's view rather than loaded from the import, so
//! a clip whose frames are missing still plays and the panel can say which they
//! are. The player follows edits, undo, redo, reimports and outside changes the
//! same way: when it is projected into a snapshot, it compares the clip it plays
//! with the one the snapshot shows and rebuilds on a difference, keeping its place.

use std::cell::RefCell;

use acacia_animation2d::Animator2D;
use acacia_animation2d::clip::{PlaybackDirection, SpriteAnimationClip};
use acacia_core::AssetId;
use acacia_loader::Handle;

use crate::presentation::animation::animation_keys;
use crate::state::{AnimationPanelView, AnimationPreviewView};

/// What about a clip decides how it plays.
#[derive(Clone, Debug, PartialEq)]
struct ClipTiming {
    durations: Vec<f32>,
    repeat_count: String,
    direction: String,
}

impl ClipTiming {
    fn of(view: &AnimationPanelView) -> Self {
        Self {
            durations: animation_keys(view).map(|key| key.duration).collect(),
            repeat_count: view.repeat_count.clone(),
            direction: view.direction.clone(),
        }
    }

    fn clip(&self) -> Result<SpriteAnimationClip, String> {
        if self.durations.is_empty() {
            return Err("The clip has no frames to play.".to_string());
        }
        let mut frame_offsets = vec![0.0];
        let mut end = 0.0;
        for (index, duration) in self.durations.iter().enumerate() {
            if !duration.is_finite() || *duration <= 0.0 {
                return Err(format!("Frame {index} has no positive duration to play."));
            }
            end += duration;
            frame_offsets.push(end);
        }
        Ok(SpriteAnimationClip {
            // The animator picks a frame from the offsets and never loads these;
            // the panel maps the frame it picks to the sprite the frame references.
            frames: self
                .durations
                .iter()
                .map(|_| Handle::new(AssetId::new()))
                .collect(),
            frame_offsets,
            repeat_count: self
                .repeat_count
                .parse()
                .map_err(|_| format!("Repeat count {:?} is not a count.", self.repeat_count))?,
            direction: match self.direction.as_str() {
                "forward" => PlaybackDirection::Forward,
                "ping_pong" => PlaybackDirection::PingPong,
                "reverse" => PlaybackDirection::Reverse,
                "ping_pong_reverse" => PlaybackDirection::PingPongReverse,
                direction => return Err(format!("Direction {direction:?} is not a direction.")),
            },
        })
    }

    fn animator(&self) -> Result<Animator2D, String> {
        let clip = self.clip()?;
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(clip);
        Ok(Animator2D::new(handle))
    }

    /// Where the frame starts on the panel's timeline.
    fn frame_start(&self, frame: usize) -> f32 {
        self.durations.iter().take(frame).sum()
    }
}

/// The playback time that shows `position` on the panel's timeline, which draws one
/// traversal in authored frame order whatever the direction plays it in.
fn traversal_time(clip: &SpriteAnimationClip, position: f32) -> f32 {
    let end = clip.traversal_duration();
    // The end itself belongs to the next traversal. Reverse sampling also reads
    // just before the time it is given, so it needs a margin a rounding cannot eat.
    let margin = end * 1e-6;
    let position = position.clamp(0.0, end - margin);
    match clip.direction {
        PlaybackDirection::Forward | PlaybackDirection::PingPong => position,
        PlaybackDirection::Reverse | PlaybackDirection::PingPongReverse => {
            (end - position - margin).max(0.0)
        }
    }
}

fn seconds(value: f32) -> String {
    format!("{}s", (f64::from(value) * 1000.0).round() / 1000.0)
}

#[derive(Debug)]
pub(crate) struct Player {
    timing: ClipTiming,
    animator: Result<Animator2D, String>,
    speed: f32,
}

impl Player {
    fn new(view: &AnimationPanelView) -> Self {
        let timing = ClipTiming::of(view);
        Self {
            animator: timing.animator(),
            timing,
            speed: 1.0,
        }
    }

    /// Play the clip `view` shows if it changed, from where this one had got to.
    fn follow(&mut self, view: &AnimationPanelView) {
        let timing = ClipTiming::of(view);
        if timing == self.timing {
            return;
        }
        let place = self
            .animator
            .as_ref()
            .ok()
            .map(|animator| (animator.time(), animator.is_playing()));
        self.animator = timing.animator();
        self.timing = timing;
        if let Ok(animator) = &mut self.animator {
            animator.set_speed(self.speed);
            if let Some((time, playing)) = place {
                animator.seek(time);
                if playing {
                    animator.resume();
                }
            }
        }
    }

    pub(crate) fn pause(&mut self) {
        if let Ok(animator) = &mut self.animator {
            animator.pause();
        }
    }

    /// Resume, starting over if a finite clip had played out.
    pub(crate) fn play(&mut self) {
        let Ok(animator) = &mut self.animator else {
            return;
        };
        let played_out = animator.animation().get().is_some_and(|clip| {
            clip.playback_duration()
                .is_some_and(|end| animator.time() >= end)
        });
        if played_out {
            animator.seek(0.0);
        }
        animator.resume();
    }

    pub(crate) fn restart(&mut self) {
        if let Ok(animator) = &mut self.animator {
            animator.seek(0.0);
            animator.resume();
        }
    }

    pub(crate) fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        if let Ok(animator) = &mut self.animator {
            animator.set_speed(speed);
        }
    }

    /// Stop on what `position` on the panel's timeline shows.
    pub(crate) fn hold_at(&mut self, position: f32) {
        let Ok(animator) = &mut self.animator else {
            return;
        };
        animator.pause();
        let time = animator
            .animation()
            .get()
            .map(|clip| traversal_time(&clip, position));
        if let Some(time) = time {
            animator.seek(time);
        }
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.animator
            .as_ref()
            .is_ok_and(|animator| animator.is_playing())
    }

    /// Tick the animator. Returns whether what the panel shows changed.
    pub(crate) fn advance(&mut self, seconds: f32) -> bool {
        let Ok(animator) = &mut self.animator else {
            return false;
        };
        let before = (animator.current_frame(), animator.is_playing());
        animator.tick(seconds);
        before != (animator.current_frame(), animator.is_playing())
    }

    /// Where the current frame starts on the panel's timeline.
    pub(crate) fn playhead(&self) -> Option<f32> {
        let frame = self.animator.as_ref().ok()?.current_frame()?;
        Some(self.timing.frame_start(frame))
    }

    fn view(&self, asset_id: &str, panel: &AnimationPanelView) -> AnimationPreviewView {
        let animator = match &self.animator {
            Ok(animator) => animator,
            Err(problem) => {
                return AnimationPreviewView {
                    asset_id: asset_id.to_string(),
                    speed: self.speed,
                    problem: problem.clone(),
                    ..AnimationPreviewView::default()
                };
            }
        };
        let frame = animator.current_frame();
        let key = frame.and_then(|frame| animation_keys(panel).nth(frame));
        let clip = animator.animation().get();
        let total_label = clip.map_or_else(String::new, |clip| match clip.playback_duration() {
            Some(total) => format!("Total {}", seconds(total)),
            None => format!("{} per cycle", seconds(clip.cycle_duration())),
        });
        AnimationPreviewView {
            asset_id: asset_id.to_string(),
            playable: true,
            playing: animator.is_playing(),
            speed: self.speed,
            time: animator.time(),
            frame,
            frame_label: key
                .as_ref()
                .map_or_else(String::new, |key| format!("{} · {}", key.label, key.value)),
            frame_asset: key.map_or_else(String::new, |key| key.sprite_asset),
            total_label,
            problem: String::new(),
        }
    }
}

/// A [`Player`] that follows the clip each time it is projected into a snapshot.
#[derive(Debug)]
pub(crate) struct FollowingPlayer {
    /// Projecting into a snapshot takes `&self` and has to follow the clip.
    player: RefCell<Player>,
}

impl FollowingPlayer {
    pub(crate) fn new(view: &AnimationPanelView) -> Self {
        Self {
            player: RefCell::new(Player::new(view)),
        }
    }

    pub(crate) fn project(
        &self,
        asset_id: &str,
        panel: &AnimationPanelView,
    ) -> AnimationPreviewView {
        let mut player = self.player.borrow_mut();
        player.follow(panel);
        player.view(asset_id, panel)
    }

    pub(crate) fn get_mut(&mut self) -> &mut Player {
        self.player.get_mut()
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.player.borrow().is_playing()
    }
}

#[cfg(test)]
#[path = "../tests/presentation/sprite_preview.rs"]
pub(crate) mod tests;
