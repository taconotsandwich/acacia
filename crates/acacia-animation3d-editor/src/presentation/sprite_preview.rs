//! The sprite clip preview's player: a real `SpriteAnimator` playing what the Animation
//! panel shows, under an owned playback in a world of its own, so its timing, its
//! handles and its results are the runtime's and not a copy of them.
//!
//! The clip is built from the panel's view rather than loaded from the import, so
//! a clip whose frames are missing still plays and the panel can say which they
//! are. The player follows edits, undo, redo, reimports and outside changes the
//! same way: when it is projected into a snapshot, it compares the clip it plays
//! with the one the snapshot shows and swaps it under the running playback, as a
//! hot reload does, keeping its place. Readings settle on a frame of no time after
//! every change, so what was asked shows without moving the clock.

use std::cell::{Ref, RefCell};

use acacia_animation_core::PlaybackDirection;
use acacia_animation2d::clip::SpriteAnimationClip;
use acacia_animation2d::inspection::SpriteAnimationPreview;
use acacia_animation2d::{SpritePlayOptions, SpriteReplacement};
use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_core::playback::{PlaybackHistoryEntry, PlaybackOwner, PlaybackRow};
use acacia_loader::Handle;
use uuid::Uuid;

use acacia_editor::presentation::animation::animation_keys;
use acacia_editor::state::{AnimationPanelView, AnimationPreviewView};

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
        Ok(acacia_animation2d::engine::clip_new(
            // The animator picks a frame from the offsets and never loads these;
            // the panel maps the frame it picks to the sprite the frame references.
            self.durations.iter().map(|_| Handle::new(AssetId::new())).collect(),
            frame_offsets,
            self.repeat_count
                .parse()
                .map_err(|_| format!("Repeat count {:?} is not a count.", self.repeat_count))?,
            match self.direction.as_str() {
                "forward" => PlaybackDirection::Forward,
                "ping_pong" => PlaybackDirection::PingPong,
                "reverse" => PlaybackDirection::Reverse,
                "ping_pong_reverse" => PlaybackDirection::PingPongReverse,
                direction => return Err(format!("Direction {direction:?} is not a direction.")),
            },
        ))
    }

    /// Where the frame starts on the panel's timeline.
    fn frame_start(&self, frame: usize) -> f32 {
        self.durations.iter().take(frame).sum()
    }
}

/// The playback time that shows `position` on the panel's timeline, which draws one
/// traversal in authored frame order whatever the direction plays it in.
fn traversal_time(clip: &SpriteAnimationClip, position: f32) -> f32 {
    let end = acacia_animation2d::engine::clip_traversal_duration(clip);
    // The end itself belongs to the next traversal. Reverse sampling also reads
    // just before the time it is given, so it needs a margin a rounding cannot eat.
    let margin = end * 1e-6;
    let position = position.clamp(0.0, end - margin);
    match acacia_animation2d::engine::clip_direction(clip) {
        PlaybackDirection::Forward | PlaybackDirection::PingPong => position,
        PlaybackDirection::Reverse | PlaybackDirection::PingPongReverse => (end - position - margin).max(0.0),
    }
}

fn seconds(value: f32) -> String {
    format!("{}s", (f64::from(value) * 1000.0).round() / 1000.0)
}

fn loaded(asset: AssetId, clip: SpriteAnimationClip) -> Handle<SpriteAnimationClip> {
    let handle = Handle::new(asset);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, clip);
    handle
}

#[derive(Debug)]
pub(crate) struct Player {
    timing: ClipTiming,
    /// Why the clip cannot play. The animator reads it as a clip that is gone.
    problem: Option<String>,
    run: SpriteAnimationPreview,
    asset: AssetId,
    owner: PlaybackOwner,
    speed: f32,
}

impl Player {
    /// Hold the clip `view` shows as `asset`. Nothing plays until [`Player::begin`].
    fn new(asset: AssetId, view: &AnimationPanelView) -> Self {
        let timing = ClipTiming::of(view);
        let (clip, problem) = match timing.clip() {
            Ok(clip) => (loaded(asset, clip), None),
            Err(problem) => {
                let gone = Handle::new(asset);
                acacia_loader::engine::handle_set_missing(&gone);
                (gone, Some(problem))
            }
        };
        Self {
            timing,
            problem,
            run: SpriteAnimationPreview::open(clip),
            asset,
            owner: PlaybackOwner::NONE,
            speed: 1.0,
        }
    }

    /// Start the playback `owner` holds, paused at the start.
    pub(crate) fn begin(&mut self, owner: PlaybackOwner) {
        self.owner = owner;
        let clip = acacia_animation2d::engine::animator_animation(&self.run.animator()).clone();
        self.start(clip);
        self.run.animator_mut().pause();
        self.run.step(0.0);
    }

    /// A new playback of `clip` in place of whatever runs, which reads `Interrupted`.
    fn start(&mut self, clip: Handle<SpriteAnimationClip>) {
        let options = SpritePlayOptions::default()
            .with_speed(self.speed)
            .with_owner(self.owner)
            .with_replacement(SpriteReplacement::Interrupt);
        acacia_animation2d::engine::animator_play_owned(&mut self.run.animator_mut(), clip, options);
    }

    /// Play the clip `view` shows if it changed, from where this one had got to. A
    /// clip that is gone cannot come back under its handle, so a fixed one starts a
    /// new playback.
    fn follow(&mut self, view: &AnimationPanelView) {
        let timing = ClipTiming::of(view);
        if timing == self.timing {
            return;
        }
        let held = acacia_animation2d::engine::animator_animation(&self.run.animator()).clone();
        match timing.clip() {
            Ok(clip) if held.state() == AssetState::Loaded => {
                acacia_loader::engine::handle_reload_with(&held, clip);
                self.problem = None;
            }
            Ok(clip) => {
                self.start(loaded(self.asset, clip));
                self.run.animator_mut().pause();
                self.problem = None;
            }
            Err(problem) => {
                acacia_loader::engine::handle_set_missing(&held);
                self.problem = Some(problem);
            }
        }
        self.timing = timing;
        self.run.step(0.0);
    }

    pub(crate) fn pause(&mut self) {
        self.run.animator_mut().pause();
        self.run.step(0.0);
    }

    /// Resume, starting over if a finite clip had played out. A playback that ended
    /// stays as it ended, so going on from one is another.
    pub(crate) fn play(&mut self) {
        if self.problem.is_some() {
            return;
        }
        let (clip, time, running) = {
            let animator = self.run.animator();
            let clip = acacia_animation2d::engine::animator_animation(&animator).clone();
            let played_out = clip
                .get()
                .is_some_and(|clip| clip.playback_duration().is_some_and(|end| animator.time() >= end));
            let time = if played_out { 0.0 } else { animator.time() };
            let running =
                acacia_animation2d::engine::animator_playbacks(&animator).is_running(animator.current_playback());
            (clip, time, running)
        };
        if !running {
            self.start(clip);
        }
        let mut animator = self.run.animator_mut();
        if animator.seek(time).is_ok() {
            animator.resume();
        }
        self.run.step(0.0);
    }

    pub(crate) fn restart(&mut self) {
        if self.problem.is_some() {
            return;
        }
        let clip = acacia_animation2d::engine::animator_animation(&self.run.animator()).clone();
        self.start(clip);
        self.run.step(0.0);
    }

    /// End what plays, holding the frame it reached. Its result reads `Cancelled`.
    pub(crate) fn interrupt(&mut self) {
        let mut animator = self.run.animator_mut();
        let playing = animator.current_playback();
        animator.stop_playback(playing);
        self.run.step(0.0);
    }

    pub(crate) fn set_speed(&mut self, speed: f32) {
        if self.run.animator_mut().set_speed(speed).is_ok() {
            self.speed = speed;
        }
    }

    /// Stop on what `position` on the panel's timeline shows.
    pub(crate) fn hold_at(&mut self, position: f32) {
        if self.problem.is_some() {
            return;
        }
        let mut animator = self.run.animator_mut();
        animator.pause();
        let time = acacia_animation2d::engine::animator_animation(&animator)
            .get()
            .map(|clip| traversal_time(&clip, position));
        if time.is_some_and(|time| animator.seek(time).is_err()) {
            return;
        }
        self.run.step(0.0);
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.run.animator().is_playing()
    }

    /// Run the preview `seconds` on. Returns whether what the panel shows changed.
    pub(crate) fn advance(&mut self, seconds: f32) -> bool {
        let before = self.shown();
        self.run.step(seconds);
        before != self.shown()
    }

    fn shown(&self) -> (Option<usize>, bool) {
        let animator = self.run.animator();
        (
            acacia_animation2d::engine::animator_current_frame(&animator),
            animator.is_playing(),
        )
    }

    /// Where the current frame starts on the panel's timeline.
    pub(crate) fn playhead(&self) -> Option<f32> {
        let frame = acacia_animation2d::engine::animator_current_frame(&self.run.animator())?;
        Some(self.timing.frame_start(frame))
    }

    pub(crate) fn frame(&self) -> u64 {
        self.run.frame()
    }

    pub(crate) fn entity(&self) -> Uuid {
        self.run.entity()
    }

    pub(crate) fn rows(&self) -> Vec<PlaybackRow> {
        self.run.rows()
    }

    pub(crate) fn history(&self) -> Vec<PlaybackHistoryEntry> {
        self.run.history()
    }

    fn view(&self, asset_id: &str, panel: &AnimationPanelView) -> AnimationPreviewView {
        if let Some(problem) = &self.problem {
            return AnimationPreviewView {
                asset_id: asset_id.to_string(),
                speed: self.speed,
                problem: problem.clone(),
                ..AnimationPreviewView::default()
            };
        }
        let animator = self.run.animator();
        let frame = acacia_animation2d::engine::animator_current_frame(&animator);
        let key = frame.and_then(|frame| animation_keys(panel).nth(frame));
        let clip = acacia_animation2d::engine::animator_animation(&animator).get();
        let total_label = clip.map_or_else(String::new, |clip| match clip.playback_duration() {
            Some(total) => format!("Total {}", seconds(total)),
            None => format!(
                "{} per cycle",
                seconds(acacia_animation2d::engine::clip_cycle_duration(&clip))
            ),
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
    pub(crate) fn new(asset: AssetId, view: &AnimationPanelView) -> Self {
        Self {
            player: RefCell::new(Player::new(asset, view)),
        }
    }

    pub(crate) fn project(&self, asset_id: &str, panel: &AnimationPanelView) -> AnimationPreviewView {
        let mut player = self.player.borrow_mut();
        player.follow(panel);
        player.view(asset_id, panel)
    }

    pub(crate) fn get_mut(&mut self) -> &mut Player {
        self.player.get_mut()
    }

    pub(crate) fn get(&self) -> Ref<'_, Player> {
        self.player.borrow()
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.player.borrow().is_playing()
    }
}

#[cfg(test)]
#[path = "../tests/presentation/sprite_preview.rs"]
pub(crate) mod tests;
