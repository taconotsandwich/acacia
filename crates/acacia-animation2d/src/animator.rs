//! `Animator2D` component and its tick system.
//!
//! The player owns animation playback state (`time`, `playing`, `speed`,
//! `finished_pulse`). The tick system advances `time` each `Phase::Update`
//! tick; the 2D collect step reads the resolved sprite via
//! [`Animator2D::current_sprite`] — reached through the effective-sprite
//! override this crate's plugin registers with `acacia-render2d` — and draws
//! it in place of the entity's `SpriteRenderer2D.sprite`. The renderer's
//! authored `sprite` field is never mutated — editor preview and gameplay
//! scripts can both read the authored frame.

use acacia_app::Time;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, Component};
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::AnimationClip2D;

/// Frame-based sprite-animation playback component.
///
/// The two keys it authors are what `#[derive(NodeComponent)]` describes, so
/// the descriptor, the encoder and the decoder all come from the field list
/// below. This module only compiles on the `render` feature, and `acacia-node`
/// is an unconditional dependency, so the derive needs no condition of its own.
#[derive(Debug, Clone, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.Animator2D",
    category = Rendering,
    dimension = Requires2D
)]
pub struct Animator2D {
    #[node_component(rename = "Clip")]
    animation: Handle<AnimationClip2D>,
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
}

impl Component for Animator2D {
    fn name() -> &'static str {
        "Animator2D"
    }
}

impl Animator2D {
    /// New player bound to `animation`, paused at time 0, speed 1.0.
    pub fn new(animation: Handle<AnimationClip2D>) -> Self {
        Self {
            animation,
            time: 0.0,
            speed: 1.0,
            playing: false,
            finished_pulse: false,
        }
    }

    /// Bind a new animation handle, reset `time` to 0, and start playback.
    /// Equivalent to construction + `resume()`.
    pub fn play(&mut self, animation: Handle<AnimationClip2D>) {
        self.animation = animation;
        self.time = 0.0;
        self.playing = true;
        self.finished_pulse = false;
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

    pub fn animation(&self) -> &Handle<AnimationClip2D> {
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

    fn resolve_frame(&self, anim: &AnimationClip2D) -> usize {
        anim.frame_at(self.time)
    }

    fn advance(&mut self, anim: &AnimationClip2D, dt: f32) {
        self.finished_pulse = false;
        if !self.playing || dt == 0.0 {
            return;
        }
        let traversal_duration = anim.traversal_duration();
        if !traversal_duration.is_finite() || traversal_duration <= 0.0 {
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
                    self.playing = false;
                    self.finished_pulse = true;
                } else if advance < 0.0 && new_time <= 0.0 {
                    self.time = 0.0;
                    self.playing = false;
                    self.finished_pulse = true;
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
        let animation = player.animation.clone();
        let Some(anim) = animation.get() else {
            player.finished_pulse = false;
            continue;
        };
        player.advance(&anim, dt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::PlaybackDirection;
    use acacia_core::AssetId;

    fn make_animation(
        frames: usize,
        frame_duration: f32,
        repeat_count: u32,
        direction: PlaybackDirection,
    ) -> AnimationClip2D {
        let mut frame_offsets = Vec::with_capacity(frames + 1);
        frame_offsets.push(0.0);
        for frame in 1..=frames {
            frame_offsets.push(frame_duration * frame as f32);
        }
        AnimationClip2D {
            frames: (0..frames)
                .map(|_| Handle::<Sprite>::new(AssetId::new()))
                .collect(),
            frame_offsets,
            repeat_count,
            direction,
        }
    }

    fn forward_animation(frames: usize, frame_duration: f32, repeat_count: u32) -> AnimationClip2D {
        make_animation(
            frames,
            frame_duration,
            repeat_count,
            PlaybackDirection::Forward,
        )
    }

    fn loaded_handle(anim: AnimationClip2D) -> Handle<AnimationClip2D> {
        let h = Handle::<AnimationClip2D>::new(AssetId::new());
        assert!(h.set_loading());
        assert!(h.set_loaded(anim));
        h
    }

    #[test]
    fn component_name_matches_2d_public_api() {
        assert_eq!(Animator2D::name(), "Animator2D");
    }

    #[test]
    fn new_player_is_paused_and_at_time_zero() {
        let h = loaded_handle(forward_animation(2, 0.1, 0));
        let p = Animator2D::new(h);
        assert!(!p.is_playing());
        assert_eq!(p.time(), 0.0);
        assert_eq!(p.speed(), 1.0);
        assert_eq!(p.current_frame(), Some(0));
    }

    #[test]
    fn play_resets_time_and_starts() {
        let h = loaded_handle(forward_animation(2, 0.1, 0));
        let mut p = Animator2D::new(h.clone());
        p.seek(0.5);
        p.pause();
        assert!(!p.is_playing());
        p.play(h);
        assert_eq!(p.time(), 0.0);
        assert!(p.is_playing());
    }

    #[test]
    fn current_frame_advances_with_time() {
        let h = loaded_handle(forward_animation(4, 0.25, 0));
        let mut p = Animator2D::new(h);
        p.seek(0.0);
        assert_eq!(p.current_frame(), Some(0));
        p.seek(0.30);
        assert_eq!(p.current_frame(), Some(1));
        p.seek(0.55);
        assert_eq!(p.current_frame(), Some(2));
        p.seek(0.80);
        assert_eq!(p.current_frame(), Some(3));
    }

    #[test]
    fn indefinite_forward_wraps_after_one_traversal() {
        let h = loaded_handle(forward_animation(4, 0.25, 0));
        let mut p = Animator2D::new(h);
        p.seek(1.05);
        assert_eq!(p.current_frame(), Some(0));
    }

    #[test]
    fn reverse_direction_starts_at_the_last_frame() {
        let h = loaded_handle(make_animation(4, 0.25, 0, PlaybackDirection::Reverse));
        let mut p = Animator2D::new(h);
        assert_eq!(p.current_frame(), Some(3));
        p.seek(0.30);
        assert_eq!(p.current_frame(), Some(2));
    }

    #[test]
    fn ping_pong_skips_the_turning_endpoint() {
        let h = loaded_handle(make_animation(4, 0.25, 0, PlaybackDirection::PingPong));
        let mut p = Animator2D::new(h);
        p.seek(1.0);
        assert_eq!(p.current_frame(), Some(2));
        p.seek(1.30);
        assert_eq!(p.current_frame(), Some(1));
        p.seek(1.50);
        assert_eq!(p.current_frame(), Some(0));
        p.seek(1.80);
        assert_eq!(p.current_frame(), Some(1));
        p.seek(2.0);
        assert_eq!(p.current_frame(), Some(2));
    }

    #[test]
    fn ping_pong_reverse_starts_reverse_then_alternates_forward() {
        let h = loaded_handle(make_animation(
            4,
            0.25,
            0,
            PlaybackDirection::PingPongReverse,
        ));
        let mut p = Animator2D::new(h);
        assert_eq!(p.current_frame(), Some(3));
        p.seek(0.80);
        assert_eq!(p.current_frame(), Some(0));
        p.seek(1.0);
        assert_eq!(p.current_frame(), Some(1));
        p.seek(1.50);
        assert_eq!(p.current_frame(), Some(3));
        p.seek(1.80);
        assert_eq!(p.current_frame(), Some(2));
    }

    #[test]
    fn finite_repeat_count_clamps_to_authored_terminal_endpoint() {
        let mut one = Animator2D::new(loaded_handle(make_animation(
            4,
            0.25,
            1,
            PlaybackDirection::PingPong,
        )));
        one.seek(8.0);
        assert_eq!(one.current_frame(), Some(3));

        let mut two = Animator2D::new(loaded_handle(make_animation(
            4,
            0.25,
            2,
            PlaybackDirection::PingPong,
        )));
        two.seek(8.0);
        assert_eq!(two.current_frame(), Some(0));
    }

    #[test]
    fn finite_player_stops_after_exact_repeat_count() {
        let clip = make_animation(4, 0.25, 2, PlaybackDirection::PingPong);
        let mut p = Animator2D::new(loaded_handle(clip.clone()));
        p.resume();

        p.advance(&clip, 1.5);
        assert!(p.is_playing());
        assert!(!p.just_finished());
        assert_eq!(p.current_frame(), Some(0));

        p.advance(&clip, 0.25);
        assert!(!p.is_playing());
        assert!(p.just_finished());
        assert_eq!(p.time(), 1.75);
        assert_eq!(p.current_frame(), Some(0));

        p.advance(&clip, 0.1);
        assert!(!p.just_finished());
    }

    #[test]
    fn finite_player_with_negative_speed_finishes_at_start() {
        let clip = forward_animation(4, 0.25, 2);
        let mut p = Animator2D::new(loaded_handle(clip.clone()));
        p.seek(1.0);
        p.set_speed(-1.0);
        p.resume();

        p.advance(&clip, 1.0);

        assert!(!p.is_playing());
        assert!(p.just_finished());
        assert_eq!(p.time(), 0.0);
    }

    #[test]
    fn current_sprite_none_when_clip_empty() {
        let h = loaded_handle(forward_animation(0, 0.1, 0));
        let p = Animator2D::new(h);
        assert!(p.current_sprite().is_none());
    }

    #[test]
    fn finite_progress_covers_all_traversals() {
        let h = loaded_handle(forward_animation(4, 0.25, 2));
        let mut p = Animator2D::new(h);
        p.seek(1.0);
        assert_eq!(p.progress(), Some(0.5));
    }
}
