//! `SpriteAnimator` component and its tick system.
//!
//! The player owns animation playback state (`time`, `playing`, `speed`,
//! `finished_pulse`). The tick system advances `time` each `Phase::Update`
//! tick; the 2D collect step reads the resolved sprite via
//! [`SpriteAnimator::current_sprite`] — reached through the effective-sprite
//! override this crate's plugin registers with `acacia-render2d` — and draws
//! it in place of the entity's `SpriteRenderer.sprite`. The renderer's
//! authored `sprite` field is never mutated — editor preview and gameplay
//! scripts can both read the authored frame.
//!
//! A direct play is one call and nothing to track. A caller that has to know
//! how a clip ended plays it owned, and the handle reads the shared
//! [`acacia_core::playback`] results until it is released. A sprite animator
//! holds one clip and has nothing to fade, so a playback keeps contributing its
//! frame, whatever its result, until another request replaces it or its clip
//! is lost.
//!
//! The Rust script calls bind a clip through the host's asset table, never a
//! loader handle of the calling image: a plugin image's `acacia-loader` may
//! lay out `Handle` differently from the host's.

use acacia_app::Time;
use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus, PlaybackTable,
};
use acacia_core::{AssetState, ClockId};
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, Component};
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::SpriteAnimationClip;
use acacia_animation_core::{ClipPlaybackCursor, PlaybackStep};

/// What an owned play does while the animator is already playing.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SpriteReplacement {
    /// The new request takes over; what was running reads `Interrupted`.
    #[default]
    Interrupt = 0,
    /// The new request reads `Rejected`; what was running carries on.
    Reject = 1,
}

impl SpriteReplacement {
    pub(crate) const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Interrupt),
            1 => Some(Self::Reject),
            _ => None,
        }
    }
}

/// How one owned play runs.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct SpritePlayOptions {
    pub speed: f32,
    pub owner: PlaybackOwner,
    pub replacement: SpriteReplacement,
}

impl SpritePlayOptions {
    /// Replaces [`Self::speed`].
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// Replaces [`Self::owner`].
    pub fn with_owner(mut self, owner: PlaybackOwner) -> Self {
        self.owner = owner;
        self
    }

    /// Replaces [`Self::replacement`].
    pub fn with_replacement(mut self, replacement: SpriteReplacement) -> Self {
        self.replacement = replacement;
        self
    }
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

/// Event emitted once on the frame a finite `Once` clip completes playback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SpriteAnimatorFinishedEvent {
    pub entity: acacia_core::Entity,
    pub clip: acacia_core::AssetRef<SpriteAnimationClip>,
}

impl acacia_ecs::Event for SpriteAnimatorFinishedEvent {}

/// Frame-based sprite-animation playback component.
///
/// The two keys it authors are what `#[derive(NodeComponent)]` describes, so
/// the descriptor, the encoder and the decoder all come from the field list
/// below. This module only compiles on the `render` feature, and `acacia-node`
/// is an unconditional dependency, so the derive needs no condition of its own.
#[derive(Debug, Clone, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.animation.SpriteAnimator",
    icon = acacia_node::EditorIcons::FILM,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct SpriteAnimator {
    #[node_component(rename = "Clip")]
    animation: Handle<SpriteAnimationClip>,
    /// Part of the runtime cursor, not of the authored intent: an editor saves
    /// which clip to play, not where the playhead had got to. Loading a node
    /// file starts the cursor where [`SpriteAnimator::new`] starts it.
    #[node_component(skip)]
    time: f32,
    /// A node file carrying no `Speed` key describes an animation that runs at
    /// its authored rate, not one frozen on a single frame, so the missing-key
    /// default is spelled rather than left to the leaf type's own zero.
    #[node_component(rename = "Speed", default = 1.0)]
    speed: f32,
    /// Clock domain driving this animator (`"game"` by default).
    #[node_component(rename = "Clock", default = ClockId::GAME)]
    clock: ClockId,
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

impl SpriteAnimator {
    /// New player bound to `animation`, paused at time 0, speed 1.0.
    pub(crate) fn new(animation: Handle<SpriteAnimationClip>) -> Self {
        Self {
            animation,
            time: 0.0,
            speed: 1.0,
            clock: ClockId::GAME,
            playing: false,
            finished_pulse: false,
            playbacks: PlaybackTable::new(),
            current: PlaybackHandle::INVALID,
        }
    }

    /// Bind a new animation handle, reset `time` to 0, and start playback.
    /// Equivalent to construction + `resume()`. An owned playback it replaces
    /// reads `Interrupted`.
    pub(crate) fn play_handle(&mut self, animation: Handle<SpriteAnimationClip>) {
        self.animation = animation;
        self.restart_direct();
    }

    /// A direct play of the clip already bound: an owned playback it replaces
    /// reads `Interrupted`, and nothing is left to track.
    fn restart_direct(&mut self) {
        self.replace_current();
        self.current = PlaybackHandle::INVALID;
        self.restart();
    }

    /// Reserve a playback's identity for a request that is applied later.
    pub(crate) fn issue_playback(&self) -> PlaybackHandle {
        self.playbacks.issue()
    }

    /// Play `animation` from time 0 and return the handle its result is read by.
    pub(crate) fn play_owned_handle(
        &mut self,
        animation: Handle<SpriteAnimationClip>,
        options: SpritePlayOptions,
    ) -> PlaybackHandle {
        let handle = self.issue_playback();
        self.play_owned_as(handle, animation, options);
        handle
    }

    /// [`SpriteAnimator::play_owned_handle`] under a handle from
    /// [`SpriteAnimator::issue_playback`]. A handle this animator did not issue, or
    /// has already seen, changes nothing.
    pub(crate) fn play_owned_as(
        &mut self,
        handle: PlaybackHandle,
        animation: Handle<SpriteAnimationClip>,
        options: SpritePlayOptions,
    ) {
        if self.begin_owned(handle, options) {
            self.animation = animation;
            self.restart();
        }
    }

    /// Make `handle` the playback the animator shows, answering whether the
    /// request goes on to bind its clip. One this animator did not issue, or
    /// has already seen, changes nothing; one that `Reject` refuses reads
    /// `Rejected`.
    fn begin_owned(&mut self, handle: PlaybackHandle, options: SpritePlayOptions) -> bool {
        if !self.playbacks.begin(handle, options.owner) {
            return false;
        }
        let running = self.playing || self.playbacks.is_running(self.current);
        if options.replacement == SpriteReplacement::Reject && running {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return false;
        }
        self.replace_current();
        self.current = handle;
        self.playbacks.set_contribution(handle, PlaybackContribution::Active);
        self.speed = options.speed;
        true
    }

    /// Every playback this animator remembers.
    pub(crate) fn playbacks(&self) -> &PlaybackTable {
        &self.playbacks
    }

    /// The owned playback the animator shows, invalid after a direct play.
    pub fn current_playback(&self) -> PlaybackHandle {
        self.current
    }

    /// Read a playback's result and what it still contributes. A handle with
    /// nothing behind it reads [`PlaybackStatus::UNKNOWN`].
    pub fn query_playback(&self, handle: PlaybackHandle) -> PlaybackStatus {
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

    /// Set the playhead absolute time (in seconds). A time that is not finite
    /// is refused.
    pub fn seek(&mut self, time: f32) -> Result<(), SpritePlayError> {
        self.time = crate::engine::check_seek(time)?;
        self.finished_pulse = false;
        Ok(())
    }

    /// Set playback speed. `1.0` = forward normal, `< 0` = reverse,
    /// `0.0` = freeze on current frame. A speed that is not finite is refused.
    pub fn set_speed(&mut self, speed: f32) -> Result<(), SpritePlayError> {
        self.speed = crate::engine::check_speed(speed)?;
        Ok(())
    }

    pub(crate) fn animation(&self) -> &Handle<SpriteAnimationClip> {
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

    /// The clock that drives this animator, [`ClockId::GAME`] by default.
    pub fn clock(&self) -> ClockId {
        self.clock
    }

    pub fn set_clock(&mut self, clock: ClockId) {
        self.clock = clock;
    }

    pub(crate) fn clock_id(&self) -> ClockId {
        self.clock
    }

    pub(crate) fn set_clock_id(&mut self, clock: ClockId) {
        self.clock = clock;
    }

    /// Index of the currently-resolved frame. Returns `None` when the bound
    /// animation has not finished loading.
    pub(crate) fn resolved_frame(&self) -> Option<usize> {
        let anim = self.animation.get()?;
        Some(self.resolve_frame(&anim))
    }

    /// Handle of the currently-resolved sprite. `None` when the animation
    /// has not loaded or the clip has no frames.
    pub(crate) fn current_sprite(&self) -> Option<Handle<Sprite>> {
        let anim = self.animation.get()?;
        if anim.frames.is_empty() {
            return None;
        }
        let frame = self.resolve_frame(&anim);
        anim.frames.get(frame).cloned()
    }

    /// Playback progress in `[0, 1]`. `None` when the animation hasn't
    /// loaded or has zero duration.
    pub(crate) fn resolved_progress(&self) -> Option<f32> {
        self.animation.get()?.timing().progress(self.time)
    }

    /// `true` only for the tick on which a finite clip completed all of its
    /// traversals. Cleared next tick.
    pub fn just_finished(&self) -> bool {
        self.finished_pulse
    }

    /// Advance by `dt` seconds of playback, as the tick system does each frame.
    /// A clip still loading holds; a failed or missing one loses the playback.
    pub(crate) fn tick(&mut self, dt: f32) {
        let _ = self.tick_step(dt);
    }

    pub(crate) fn tick_step(&mut self, dt: f32) -> bool {
        let animation = self.animation.clone();
        if let Some(anim) = animation.get() {
            return self.advance(&anim, dt);
        }
        self.finished_pulse = false;
        if matches!(animation.state(), AssetState::Failed | AssetState::Missing) {
            self.lose_current();
        }
        false
    }

    fn restart(&mut self) {
        self.time = 0.0;
        self.playing = true;
        self.finished_pulse = false;
    }

    fn replace_current(&mut self) {
        self.playbacks.finish(self.current, PlaybackResult::Interrupted);
        self.playbacks
            .set_contribution(self.current, PlaybackContribution::None);
    }

    /// Only an owned playback ends here: a direct play on a clip that cannot
    /// play keeps the state it always had, and nobody is waiting on it.
    fn lose_current(&mut self) {
        if self.playbacks.finish(self.current, PlaybackResult::TargetLost) {
            self.playing = false;
            self.playbacks
                .set_contribution(self.current, PlaybackContribution::None);
        }
    }

    fn resolve_frame(&self, anim: &SpriteAnimationClip) -> usize {
        anim.frame_at(self.time)
    }

    fn advance(&mut self, anim: &SpriteAnimationClip, dt: f32) -> bool {
        match anim.timing().advance(
            ClipPlaybackCursor {
                time: &mut self.time,
                speed: self.speed,
                playing: &mut self.playing,
                finished_pulse: &mut self.finished_pulse,
            },
            dt,
        ) {
            PlaybackStep::Finished => {
                self.playbacks.finish(self.current, PlaybackResult::Completed);
                true
            }
            PlaybackStep::InvalidClip => {
                self.lose_current();
                false
            }
            PlaybackStep::Unchanged | PlaybackStep::Updated => false,
        }
    }
}

/// Advances `SpriteAnimator::time` each frame for playing animations.
/// Indefinite playback wraps to its shortest complete period so float
/// precision stays bounded across long play sessions. Finite playback stops
/// after exactly `repeat_count` authored traversals and pulses `just_finished`.
pub fn sprite_animator_tick_system(
    mut players: Query<'_, (acacia_core::Entity, &'static mut SpriteAnimator), Active>,
    time: Option<Res<'_, Time>>,
    mut finished_events: acacia_ecs::EventWriter<'_, SpriteAnimatorFinishedEvent>,
    mut engine_events: Option<acacia_ecs::ResMut<'_, acacia_events::EngineEventQueue>>,
) {
    for (entity, mut player) in players.iter_mut() {
        let dt = time
            .as_ref()
            .and_then(|t| t.clock(player.clock_id()))
            .map_or(0.0, |c| c.delta_time);
        if player.tick_step(dt) {
            let clip = player.animation().id();
            finished_events.send(SpriteAnimatorFinishedEvent {
                entity,
                clip: acacia_core::AssetRef::new(clip),
            });
            if let Some(queue) = engine_events.as_deref_mut() {
                let mut draft = acacia_events::EventDraft::new(
                    acacia_events::EventId::SPRITE_ANIMATOR_FINISHED,
                    acacia_events::EventPhase::End,
                );
                draft.source_entity = entity;
                draft.value_shape = Some(acacia_events::ValueShape::Asset);
                queue.push_with_arena(draft, |writer| writer.write_bytes(clip.value().as_bytes()));
            }
        }
    }
}

/// Why a script could not play a sprite clip on a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpritePlayError {
    /// The node is dead or carries no [`SpriteAnimator`].
    MissingAnimator,
    /// The clip reference is empty.
    EmptyClip,
    /// The asset table could not resolve the clip as a sprite animation clip:
    /// there is no asset server, the catalog has no such id, or it files the
    /// id under another asset type.
    UnresolvedClip,
    /// The playback speed is not finite.
    InvalidSpeed,
    /// The playhead time is not finite.
    InvalidTime,
}

impl core::fmt::Display for SpritePlayError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::MissingAnimator => "the node has no SpriteAnimator",
            Self::EmptyClip => "the sprite animation clip reference is empty",
            Self::UnresolvedClip => "the sprite animation clip could not be resolved",
            Self::InvalidSpeed => "sprite animation speed must be finite",
            Self::InvalidTime => "sprite animation seek time must be finite",
        })
    }
}

impl core::error::Error for SpritePlayError {}

/// What the script calls of [`SpriteAnimator`] reach: the node's animator, read
/// by the calls taking `&ScriptCtx` and written by those taking
/// `&mut ScriptCtx`. A declared script names `SpriteAnimator` in `call_read` or
/// `call_write`; clips are reached through asset handles, which take no
/// declaration.
#[cfg(feature = "native-scripts")]
impl acacia_script_host::access::CallAccess for SpriteAnimator {
    const READ: &'static [acacia_script_host::registry::records::LayoutClaim] =
        &[acacia_script_host::access::layout_claim::<SpriteAnimator>(
            "SpriteAnimator",
            acacia_script_host::registry::records::CLAIM_AXIS_COMPONENT_READ,
        )];
    const WRITE: &'static [acacia_script_host::registry::records::LayoutClaim] =
        &[acacia_script_host::access::layout_claim::<SpriteAnimator>(
            "SpriteAnimator",
            acacia_script_host::registry::records::CLAIM_AXIS_COMPONENT_WRITE,
        )];
}

#[cfg(feature = "native-scripts")]
impl SpriteAnimator {
    /// The animator on `entity`, or `None` when the node is dead or has none.
    pub fn of<'a>(
        ctx: &'a mut acacia_script_host::ctx::ScriptCtx<'_>,
        entity: acacia_ecs::Entity,
    ) -> Option<&'a mut Self> {
        ctx.get_on_mut::<Self>(entity)
    }

    /// Play `clip` on the animator of `entity` from its first frame. An owned
    /// playback it replaces reads `Interrupted`.
    pub fn play(
        ctx: &mut acacia_script_host::ctx::ScriptCtx<'_>,
        entity: acacia_ecs::Entity,
        clip: acacia_core::AssetRef<SpriteAnimationClip>,
    ) -> Result<(), SpritePlayError> {
        let clip = resolve_clip(ctx, clip)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(SpritePlayError::MissingAnimator)?;
        acacia_script_host::engine::store_loader_handle(&clip, &mut animator.animation)
            .map_err(|_| SpritePlayError::UnresolvedClip)?;
        animator.restart_direct();
        Ok(())
    }

    /// Play `clip` on the animator of `entity` from its first frame and return
    /// the handle that reads how it ended. `speed` stays on the animator
    /// afterwards. A clip the host cannot bind reads `TargetLost`.
    pub fn play_owned(
        ctx: &mut acacia_script_host::ctx::ScriptCtx<'_>,
        entity: acacia_ecs::Entity,
        clip: acacia_core::AssetRef<SpriteAnimationClip>,
        replacement: SpriteReplacement,
        speed: f32,
        owner: PlaybackOwner,
    ) -> Result<PlaybackHandle, SpritePlayError> {
        let speed = crate::engine::check_speed(speed)?;
        let clip = resolve_clip(ctx, clip)?;
        let animator = ctx.get_on_mut::<Self>(entity).ok_or(SpritePlayError::MissingAnimator)?;
        let handle = animator.issue_playback();
        let options = SpritePlayOptions {
            speed,
            owner,
            replacement,
        };
        if animator.begin_owned(handle, options) {
            match acacia_script_host::engine::store_loader_handle(&clip, &mut animator.animation) {
                Ok(()) => animator.restart(),
                Err(_) => animator.lose_current(),
            }
        }
        Ok(handle)
    }

    /// Index of the frame the animator of `entity` shows, or `None` when the
    /// node has no animator or its clip has not loaded. The clip is read
    /// through the host's asset table.
    pub fn current_frame(ctx: &acacia_script_host::ctx::ScriptCtx<'_>, entity: acacia_ecs::Entity) -> Option<usize> {
        let (clip, time) = bound_clip(ctx, entity)?;
        clip.asset(|clip| clip.frame_at(time)).ok()
    }

    /// Playback progress in `[0, 1]` of the animator of `entity`, or `None`
    /// when the node has no animator, its clip has not loaded or the clip has
    /// no duration. The clip is read through the host's asset table.
    pub fn progress(ctx: &acacia_script_host::ctx::ScriptCtx<'_>, entity: acacia_ecs::Entity) -> Option<f32> {
        let (clip, time) = bound_clip(ctx, entity)?;
        clip.asset(|clip| clip.timing().progress(time)).ok().flatten()
    }
}

/// Resolve `clip` through the host's asset table, checked against the catalog.
#[cfg(feature = "native-scripts")]
fn resolve_clip(
    ctx: &acacia_script_host::ctx::ScriptCtx<'_>,
    clip: acacia_core::AssetRef<SpriteAnimationClip>,
) -> Result<acacia_script_host::ctx::AssetHandle<SpriteAnimationClip>, SpritePlayError> {
    if clip.is_nil() {
        return Err(SpritePlayError::EmptyClip);
    }
    acacia_script_host::ctx::Assets::load(ctx, clip).map_err(|_| SpritePlayError::UnresolvedClip)
}

/// The clip the animator of `entity` is bound to, as a host table handle, and
/// its playhead. Only the loader handle's id is read in the calling image.
#[cfg(feature = "native-scripts")]
fn bound_clip(
    ctx: &acacia_script_host::ctx::ScriptCtx<'_>,
    entity: acacia_ecs::Entity,
) -> Option<(acacia_script_host::ctx::AssetHandle<SpriteAnimationClip>, f32)> {
    let (id, time) = {
        let animator = ctx.get_on::<SpriteAnimator>(entity)?;
        (animator.animation.id(), animator.time)
    };
    Some((
        acacia_script_host::ctx::Assets::load(ctx, acacia_core::AssetRef::new(id)).ok()?,
        time,
    ))
}

#[cfg(test)]
#[path = "tests/animator/mod.rs"]
mod tests;
