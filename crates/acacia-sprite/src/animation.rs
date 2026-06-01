//! `AnimatedSpritePlayer2D` component and its tick system.
//!
//! The player owns animation playback state (`time`, `playing`, `speed`,
//! `finished_pulse`). The tick system advances `time` each `Phase::Update`
//! tick; the render-feature collect step reads the resolved sprite via
//! [`AnimatedSpritePlayer::current_sprite`] and overrides the entity's
//! `SpriteRenderer2D.sprite` at instance-emit time. The renderer's authored
//! `sprite` field is never mutated — editor preview and gameplay scripts
//! can both read the authored frame.

use acacia_app::Time;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::Component;
use acacia_loader::Handle;

use crate::sprite_asset::{Sprite, SpriteAnimation};
use crate::LoopMode;

/// Frame-based sprite-animation playback component.
#[derive(Debug, Clone)]
pub struct AnimatedSpritePlayer {
    animation: Handle<SpriteAnimation>,
    time: f32,
    speed: f32,
    playing: bool,
    finished_pulse: bool,
}

impl Component for AnimatedSpritePlayer {
    fn name() -> &'static str {
        "AnimatedSpritePlayer2D"
    }
}

impl AnimatedSpritePlayer {
    /// New player bound to `animation`, paused at time 0, speed 1.0.
    pub fn new(animation: Handle<SpriteAnimation>) -> Self {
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
    pub fn play(&mut self, animation: Handle<SpriteAnimation>) {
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

    pub fn animation(&self) -> &Handle<SpriteAnimation> {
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
        let total = anim.total_duration();
        if total <= 0.0 {
            return None;
        }
        Some((self.time / total).clamp(0.0, 1.0))
    }

    /// `true` only for the tick on which a `LoopMode::Once` clip completed.
    /// Cleared next tick. Useful for "play once + spawn hitbox on the last
    /// frame" gameplay logic.
    pub fn just_finished(&self) -> bool {
        self.finished_pulse
    }

    /// Resolve the frame index for `time` under the bound `LoopMode`.
    /// Encapsulates Loop/PingPong/Once wrapping so callers don't redo it.
    fn resolve_frame(&self, anim: &SpriteAnimation) -> usize {
        let total = anim.total_duration();
        if total <= 0.0 || anim.frames.is_empty() {
            return 0;
        }
        let t = match anim.loop_mode {
            LoopMode::Loop => self.time.rem_euclid(total),
            LoopMode::PingPong => {
                let period = total * 2.0;
                let m = self.time.rem_euclid(period);
                if m <= total {
                    m
                } else {
                    period - m
                }
            }
            LoopMode::Once => self.time.clamp(0.0, total - f32::EPSILON.max(total * 1e-6)),
        };
        let last = anim.frames.len() - 1;
        anim.frame_at(t).min(last)
    }
}

/// Advances `AnimatedSpritePlayer::time` each frame for playing animations.
/// Wraps `time` modulo total-duration under `Loop` / `PingPong` so float
/// precision stays bounded across long play sessions. Under `Once`, clamps
/// to total duration and sets `finished_pulse` on the tick that finishes.
pub fn animated_sprite_tick_system(
    mut players: Query<'_, &'static mut AnimatedSpritePlayer>,
    time: Option<Res<'_, Time>>,
) {
    let dt = time.map_or(0.0, |t| t.delta_secs());
    for player in players.iter_mut() {
        // Default to false at start of tick; only set true on the tick we
        // actually completed an `Once` clip.
        player.finished_pulse = false;

        if !player.playing || dt == 0.0 {
            continue;
        }
        let Some(anim) = player.animation.get() else {
            continue;
        };
        let total = anim.total_duration();
        if total <= 0.0 {
            continue;
        }

        let advance = dt * player.speed;
        let new_time = player.time + advance;

        match anim.loop_mode {
            LoopMode::Loop | LoopMode::PingPong => {
                // Keep `time` bounded to a finite window so float precision
                // doesn't degrade over hours of play.
                let bound = match anim.loop_mode {
                    LoopMode::Loop => total,
                    LoopMode::PingPong => total * 2.0,
                    LoopMode::Once => unreachable!(),
                };
                player.time = new_time.rem_euclid(bound.max(f32::EPSILON));
            }
            LoopMode::Once => {
                if new_time >= total {
                    player.time = total;
                    player.playing = false;
                    player.finished_pulse = true;
                } else if new_time < 0.0 {
                    // Negative speed driving past the start of a `Once` clip
                    // also counts as "finished" (it ran to one end).
                    player.time = 0.0;
                    player.playing = false;
                    player.finished_pulse = true;
                } else {
                    player.time = new_time;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn make_animation(frames: usize, frame_duration: f32, loop_mode: LoopMode) -> SpriteAnimation {
        SpriteAnimation {
            frames: (0..frames)
                .map(|_| Handle::<Sprite>::new(AssetId::new()))
                .collect(),
            frame_duration,
            frame_offsets: Vec::new(),
            loop_mode,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
        }
    }

    fn loaded_handle(anim: SpriteAnimation) -> Handle<SpriteAnimation> {
        let h = Handle::<SpriteAnimation>::new(AssetId::new());
        assert!(h.set_loading());
        assert!(h.set_loaded(anim));
        h
    }

    #[test]
    fn component_name_matches_2d_public_api() {
        assert_eq!(AnimatedSpritePlayer::name(), "AnimatedSpritePlayer2D");
    }

    #[test]
    fn new_player_is_paused_and_at_time_zero() {
        let h = loaded_handle(make_animation(2, 0.1, LoopMode::Loop));
        let p = AnimatedSpritePlayer::new(h);
        assert!(!p.is_playing());
        assert_eq!(p.time(), 0.0);
        assert_eq!(p.speed(), 1.0);
        assert_eq!(p.current_frame(), Some(0));
    }

    #[test]
    fn play_resets_time_and_starts() {
        let h = loaded_handle(make_animation(2, 0.1, LoopMode::Loop));
        let mut p = AnimatedSpritePlayer::new(h.clone());
        p.seek(0.5);
        p.pause();
        assert!(!p.is_playing());
        p.play(h);
        assert_eq!(p.time(), 0.0);
        assert!(p.is_playing());
    }

    #[test]
    fn current_frame_advances_with_time() {
        let h = loaded_handle(make_animation(4, 0.25, LoopMode::Loop));
        let mut p = AnimatedSpritePlayer::new(h);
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
    fn loop_mode_wraps_around_under_resolve() {
        let h = loaded_handle(make_animation(4, 0.25, LoopMode::Loop));
        let mut p = AnimatedSpritePlayer::new(h);
        p.seek(1.05); // 1.0s = full cycle, +0.05 into frame 0
        assert_eq!(p.current_frame(), Some(0));
    }

    #[test]
    fn ping_pong_reverses_at_the_end() {
        let h = loaded_handle(make_animation(4, 0.25, LoopMode::PingPong));
        let mut p = AnimatedSpritePlayer::new(h);
        p.seek(1.10); // past forward end (1.0s), reflecting back to ~0.9 → frame 3
        assert_eq!(p.current_frame(), Some(3));
        p.seek(1.85); // close to start side of the pong → ~0.15 → frame 0
        assert_eq!(p.current_frame(), Some(0));
    }

    #[test]
    fn once_mode_clamps_at_last_frame() {
        let h = loaded_handle(make_animation(4, 0.25, LoopMode::Once));
        let mut p = AnimatedSpritePlayer::new(h);
        p.seek(2.0);
        assert_eq!(p.current_frame(), Some(3));
    }

    #[test]
    fn current_sprite_none_when_clip_empty() {
        let h = loaded_handle(make_animation(0, 0.1, LoopMode::Loop));
        let p = AnimatedSpritePlayer::new(h);
        assert!(p.current_sprite().is_none());
    }

    #[test]
    fn progress_returns_zero_when_at_start() {
        let h = loaded_handle(make_animation(4, 0.25, LoopMode::Loop));
        let p = AnimatedSpritePlayer::new(h);
        assert_eq!(p.progress(), Some(0.0));
    }
}
