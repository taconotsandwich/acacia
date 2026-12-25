//! The sprite side of the scene: clips that need no sprite assets, and the
//! `SpriteAnimator` the tasks drive.

use acacia_animation2d::{AnimationPlugin2D, SpriteAnimationClip, SpriteAnimator};
use acacia_app::App;
use acacia_core::playback::{PlaybackHandle, PlaybackResult};
use acacia_core::{AssetId, Entity};
use acacia_loader::AssetServer;

use super::fixture::{FRAME, Scene};
use super::sprite_clip;

/// Adds the sprite runtime and the loader of the clips the tests make.
pub(super) fn install(app: &mut App) {
    app.add_plugin(AnimationPlugin2D);
    sprite_clip::register_loader(&mut app.world.resource_mut::<AssetServer>());
}

impl Scene {
    /// A sprite clip that shows `frames` frames once, `seconds` each.
    pub(super) fn sprite_clip(&mut self, frames: u32, seconds: f32) -> AssetId {
        let id = AssetId::new();
        sprite_clip::load(&mut self.server(), id, frames, seconds);
        id
    }

    /// Gives `entity` a sprite animator playing `clip` directly.
    pub(super) fn sprite_animator(&mut self, entity: Entity, clip: AssetId) {
        let handle = self
            .app
            .world
            .resource::<AssetServer>()
            .load::<SpriteAnimationClip>(clip);
        let mut animator = acacia_animation2d::engine::animator_new(handle.clone());
        acacia_animation2d::engine::animator_play(&mut animator, handle);
        self.app.world.add_component(entity, animator);
    }

    /// Plays `clip` on `entity`'s sprite animator as a script's owned play
    /// with no owner does, interrupting what runs.
    pub(super) fn sprite_play(&mut self, entity: Entity, clip: AssetId) -> PlaybackHandle {
        let handle = self
            .app
            .world
            .resource::<AssetServer>()
            .load::<SpriteAnimationClip>(clip);
        let mut played = PlaybackHandle::INVALID;
        self.write(entity, |animator: &mut SpriteAnimator| {
            played = acacia_animation2d::engine::animator_play_owned(
                animator,
                handle,
                acacia_animation2d::SpritePlayOptions::default(),
            );
        });
        played
    }

    /// The frame `entity`'s sprite animator shows.
    pub(super) fn sprite_frame(&self, entity: Entity) -> Option<usize> {
        self.read(entity, acacia_animation2d::engine::animator_current_frame)
    }

    /// The owned playback `entity`'s sprite animator shows.
    pub(super) fn sprite_current(&self, entity: Entity) -> PlaybackHandle {
        self.read(entity, SpriteAnimator::current_playback)
    }

    /// What `entity`'s sprite animator reads of `handle`.
    pub(super) fn sprite_result(&self, entity: Entity, handle: PlaybackHandle) -> PlaybackResult {
        self.read(entity, |animator: &SpriteAnimator| {
            animator.query_playback(handle).result
        })
    }
}

/// A scene with a sprite animator on a new entity, playing a clip of
/// `frames` frames that each show for one frame.
pub(super) fn animated(frames: u32) -> (Scene, Entity, AssetId) {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    let clip = scene.sprite_clip(frames, FRAME);
    scene.sprite_animator(entity, clip);
    (scene, entity, clip)
}
