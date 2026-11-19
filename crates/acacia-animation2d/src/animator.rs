//! `Animator2D` component and its tick system.
//!
//! The player owns animation playback state (`time`, `playing`, `speed`,
//! `finished_pulse`). The tick system advances `time` each `Phase::Update`
//! tick; the 2D collect step reads the resolved sprite via
//! [`Animator2D::current_sprite`] — reached through the effective-sprite
//! override this crate's plugin registers with `acacia-render2d` — and draws
//! it in place of the entity's `SpriteRenderer.sprite`. The renderer's
//! authored `sprite` field is never mutated — editor preview and gameplay
//! scripts can both read the authored frame.
//!
//! [`Animator2D::play`] is the direct form: one call and nothing to track. A
//! caller that has to know how a clip ended uses [`Animator2D::play_owned`],
//! whose handle reads the shared [`acacia_core::playback`] results until it is
//! released. A sprite animator holds one clip and has nothing to fade, so a
//! playback keeps contributing its frame, whatever its result, until another
//! request replaces it or its clip is lost.

use acacia_app::Time;
use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus,
    PlaybackTable,
};
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, Component};
use acacia_loader::{Handle, HandleState};
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::SpriteAnimationClip;

/// What an owned play does while the animator is already playing.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpriteReplacement {
    /// The new request takes over; what was running reads `Interrupted`.
    #[default]
    Interrupt = 0,
    /// The new request reads `Rejected`; what was running carries on.
    Reject = 1,
}

impl SpriteReplacement {
    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Interrupt),
            1 => Some(Self::Reject),
            _ => None,
        }
    }
}

/// How one owned play runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpritePlayOptions {
    pub speed: f32,
    pub owner: PlaybackOwner,
    pub replacement: SpriteReplacement,
}

impl Default for SpritePlayOptions {
    fn default() -> Self {
        Self {
            speed: 1.0,
            owner: PlaybackOwner::NONE,
            replacement: SpriteReplacement::default(),
        }
    }
}

/// Frame-based sprite-animation playback component.
///
/// The two keys it authors are what `#[derive(NodeComponent)]` describes, so
/// the descriptor, the encoder and the decoder all come from the field list
/// below. This module only compiles on the `render` feature, and `acacia-node`
/// is an unconditional dependency, so the derive needs no condition of its own.
#[derive(Debug, Clone, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.animation.Animator2D",
    icon = acacia_node::EditorIcons::FILM,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct Animator2D {
    #[node_component(rename = "Clip")]
    animation: Handle<SpriteAnimationClip>,
    /// Part of the runtime cursor, not of the authored intent: an editor saves
    /// which clip to play, not where the playhead had got to. Loading a node
    /// file starts the cursor where [`Animator2D::new`] starts it.
    #[node_component(skip)]
    time: f32,
    /// A node file carrying no `Speed` key describes an animation that runs at
    /// its authored rate, not one frozen on a single frame, so the missing-key
    /// default is spelled rather than left to the leaf type's own zero.
    #[node_component(rename = "Speed", default = 1.0)]
    speed: f32,
    #[node_component(skip)]
    playing: bool,
    #[node_component(skip)]
    finished_pulse: bool,
    #[node_component(skip)]
    playbacks: PlaybackTable,
    /// The owned playback the animator shows, invalid after a direct play.
    #[node_component(skip)]
    current: PlaybackHandle,
}

impl Animator2D {
    /// New player bound to `animation`, paused at time 0, speed 1.0.
    pub fn new(animation: Handle<SpriteAnimationClip>) -> Self {
        Self {
            animation,
            time: 0.0,
            speed: 1.0,
            playing: false,
            finished_pulse: false,
            playbacks: PlaybackTable::new(),
            current: PlaybackHandle::INVALID,
        }
    }

    /// Bind a new animation handle, reset `time` to 0, and start playback.
    /// Equivalent to construction + `resume()`. An owned playback it replaces
    /// reads `Interrupted`.
    pub fn play(&mut self, animation: Handle<SpriteAnimationClip>) {
        self.replace_current();
        self.current = PlaybackHandle::INVALID;
        self.start(animation);
    }

    /// Reserve a playback's identity for a request that is applied later.
    pub fn issue_playback(&self) -> PlaybackHandle {
        self.playbacks.issue()
    }

    /// Play `animation` from time 0 and return the handle its result is read by.
    pub fn play_owned(
        &mut self,
        animation: Handle<SpriteAnimationClip>,
        options: SpritePlayOptions,
    ) -> PlaybackHandle {
        let handle = self.issue_playback();
        self.play_owned_as(handle, animation, options);
        handle
    }

    /// [`Animator2D::play_owned`] under a handle from
    /// [`Animator2D::issue_playback`]. A handle this animator did not issue, or
    /// has already seen, changes nothing.
    pub fn play_owned_as(
        &mut self,
        handle: PlaybackHandle,
        animation: Handle<SpriteAnimationClip>,
        options: SpritePlayOptions,
    ) {
        if !self.playbacks.begin(handle, options.owner) {
            return;
        }
        let running = self.playing || self.playbacks.is_running(self.current);
        if options.replacement == SpriteReplacement::Reject && running {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        }
        self.replace_current();
        self.current = handle;
        self.playbacks
            .set_contribution(handle, PlaybackContribution::Active);
        self.speed = options.speed;
        self.start(animation);
    }

    /// Every playback this animator remembers.
    pub fn playbacks(&self) -> &PlaybackTable {
        &self.playbacks
    }

    /// The owned playback the animator shows, invalid after a direct play.
    pub fn current_playback(&self) -> PlaybackHandle {
        self.current
    }

    pub fn playback_status(&self, handle: PlaybackHandle) -> PlaybackStatus {
        self.playbacks.state(handle)
    }

    /// End a playback: its result reads `Cancelled` and the animator holds the
    /// frame it reached. One that has already ended keeps its result.
    pub fn stop_playback(&mut self, handle: PlaybackHandle) {
        if handle == self.current && self.playbacks.finish(handle, PlaybackResult::Cancelled) {
            self.playing = false;
        }
    }

    /// Give up a handle and reclaim its result. A running playback keeps playing.
    pub fn release_playback(&mut self, handle: PlaybackHandle) {
        self.playbacks.release(handle);
    }

    /// The owner's execution ended: stop what it still plays and reclaim its
    /// results.
    pub fn release_owner(&mut self, owner: PlaybackOwner) {
        if owner == PlaybackOwner::NONE {
            return;
        }
        if self.playbacks.owner(self.current) == owner {
            self.stop_playback(self.current);
        }
        self.playbacks.release_owner(owner);
    }

    /// Pause playback. `time` is preserved.
    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Resume playback from the current `time`.
    pub fn resume(&mut self) {
        self.playing = true;
    }

    /// Set the playhead absolute time (in seconds).
    pub fn seek(&mut self, time: f32) {
        self.time = time;
        self.finished_pulse = false;
    }

    /// Set playback speed. `1.0` = forward normal, `< 0` = reverse,
    /// `0.0` = freeze on current frame.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    pub fn animation(&self) -> &Handle<SpriteAnimationClip> {
        &self.animation
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Index of the currently-resolved frame. Returns `None` when the bound
    /// animation has not finished loading.
    pub fn current_frame(&self) -> Option<usize> {
        let anim = self.animation.get()?;
        Some(self.resolve_frame(&anim))
    }

    /// Handle of the currently-resolved sprite. `None` when the animation
    /// has not loaded or the clip has no frames.
    pub fn current_sprite(&self) -> Option<Handle<Sprite>> {
        let anim = self.animation.get()?;
        if anim.frames.is_empty() {
            return None;
        }
        let frame = self.resolve_frame(&anim);
        anim.frames.get(frame).cloned()
    }

    /// Playback progress in `[0, 1]`. `None` when the animation hasn't
    /// loaded or has zero duration.
    pub fn progress(&self) -> Option<f32> {
        let anim = self.animation.get()?;
        let traversal_duration = anim.traversal_duration();
        if !traversal_duration.is_finite() || traversal_duration <= 0.0 {
            return None;
        }
        match anim.playback_duration() {
            Some(playback_duration) => Some((self.time / playback_duration).clamp(0.0, 1.0)),
            None => {
                let period = anim.cycle_duration();
                Some(self.time.rem_euclid(period) / period)
            }
        }
    }

    /// `true` only for the tick on which a finite clip completed all of its
    /// traversals. Cleared next tick.
    pub fn just_finished(&self) -> bool {
        self.finished_pulse
    }

    /// Advance by `dt` seconds of playback, as the tick system does each frame.
    /// A clip still loading holds; a failed or missing one loses the playback.
    pub fn tick(&mut self, dt: f32) {
        let animation = self.animation.clone();
        if let Some(anim) = animation.get() {
            self.advance(&anim, dt);
            return;
        }
        self.finished_pulse = false;
        if matches!(
            animation.state(),
            HandleState::Failed | HandleState::Missing
        ) {
            self.lose_current();
        }
    }

    fn start(&mut self, animation: Handle<SpriteAnimationClip>) {
        self.animation = animation;
        self.time = 0.0;
        self.playing = true;
        self.finished_pulse = false;
    }

    fn replace_current(&mut self) {
        self.playbacks
            .finish(self.current, PlaybackResult::Interrupted);
        self.playbacks
            .set_contribution(self.current, PlaybackContribution::None);
    }

    /// Only an owned playback ends here: a direct play on a clip that cannot
    /// play keeps the state it always had, and nobody is waiting on it.
    fn lose_current(&mut self) {
        if self
            .playbacks
            .finish(self.current, PlaybackResult::TargetLost)
        {
            self.playing = false;
            self.playbacks
                .set_contribution(self.current, PlaybackContribution::None);
        }
    }

    fn complete(&mut self) {
        self.playing = false;
        self.finished_pulse = true;
        self.playbacks
            .finish(self.current, PlaybackResult::Completed);
    }

    fn resolve_frame(&self, anim: &SpriteAnimationClip) -> usize {
        anim.frame_at(self.time)
    }

    fn advance(&mut self, anim: &SpriteAnimationClip, dt: f32) {
        self.finished_pulse = false;
        if !self.playing || dt == 0.0 {
            return;
        }
        let traversal_duration = anim.traversal_duration();
        if !traversal_duration.is_finite() || traversal_duration <= 0.0 {
            self.lose_current();
            return;
        }

        let advance = dt * self.speed;
        if advance == 0.0 {
            return;
        }

        match anim.playback_duration() {
            None => {
                let period = anim.cycle_duration().max(f32::EPSILON);
                self.time = (self.time + advance).rem_euclid(period);
            }
            Some(playback_duration) => {
                let current = self.time.clamp(0.0, playback_duration);
                let new_time = current + advance;
                if advance > 0.0 && new_time >= playback_duration {
                    self.time = playback_duration;
                    self.complete();
                } else if advance < 0.0 && new_time <= 0.0 {
                    self.time = 0.0;
                    self.complete();
                } else {
                    self.time = new_time;
                }
            }
        }
    }
}

/// Advances `Animator2D::time` each frame for playing animations.
/// Indefinite playback wraps to its shortest complete period so float
/// precision stays bounded across long play sessions. Finite playback stops
/// after exactly `repeat_count` authored traversals and pulses `just_finished`.
pub fn animator2d_tick_system(
    mut players: Query<'_, &'static mut Animator2D, Active>,
    time: Option<Res<'_, Time>>,
) {
    let dt = time.map_or(0.0, |t| t.delta_secs());
    for player in players.iter_mut() {
        player.tick(dt);
    }
}

#[cfg(test)]
#[path = "tests/animator/mod.rs"]
mod tests;
