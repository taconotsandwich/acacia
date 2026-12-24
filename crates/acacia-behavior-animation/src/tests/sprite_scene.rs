//! The sprite side of the scene: clips that need no sprite assets, and the
//! `Animator2D` the tasks drive.

use acacia_animation2d::{AnimationPlugin2D, Animator2D, PlaybackDirection, SpriteAnimationClip};
use acacia_app::App;
use acacia_core::playback::{PlaybackHandle, PlaybackResult};
use acacia_core::{AssetId, Entity};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::sprite_asset::Sprite;

use super::fixture::Scene;

const CLIP_EXTENSION: &str = "fixtureclip";
/// A sprite clip with no sprite assets to wait for: eight bytes, the frame
/// count and the seconds each frame shows. It plays once, forward.
struct FixtureClipLoader;

impl AssetLoader for FixtureClipLoader {
    type Asset = SpriteAnimationClip;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<SpriteAnimationClip, AssetError> {
        let field = |range: std::ops::Range<usize>| -> [u8; 4] { bytes[range].try_into().expect("four bytes") };
        let frames = u32::from_le_bytes(field(0..4));
        let seconds = f32::from_le_bytes(field(4..8));
        Ok(acacia_animation2d::engine::clip_new(
            (0..frames).map(|_| Handle::<Sprite>::new(AssetId::new())).collect(),
            (0..=frames).map(|index| index as f32 * seconds).collect(),
            1,
            PlaybackDirection::Forward,
        ))
    }

    fn extensions(&self) -> &[&str] {
        &[CLIP_EXTENSION]
    }
}

/// Adds the sprite runtime and the loader of the clips the tests make.
pub(super) fn install(app: &mut App) {
    app.add_plugin(AnimationPlugin2D);
    app.world
        .resource_mut::<AssetServer>()
        .register_loader(FixtureClipLoader);
}

impl Scene {
    /// A sprite clip that shows `frames` frames once, `seconds` each.
    pub(super) fn sprite_clip(&mut self, frames: u32, seconds: f32) -> AssetId {
        let mut bytes = frames.to_le_bytes().to_vec();
        bytes.extend_from_slice(&seconds.to_le_bytes());
        self.load::<SpriteAnimationClip>(CLIP_EXTENSION, &bytes)
    }

    /// Gives `entity` a sprite animator playing `clip` directly.
    pub(super) fn sprite_animator(&mut self, entity: Entity, clip: AssetId) {
        let handle = self.server().load::<SpriteAnimationClip>(clip);
        let mut animator = acacia_animation2d::engine::animator_new(handle.clone());
        acacia_animation2d::engine::animator_play(&mut animator, handle);
        self.app.world.add_component(entity, animator);
    }

    /// Plays `clip` on `entity`'s sprite animator as a script's owned play
    /// with no owner does, interrupting what runs.
    pub(super) fn sprite_play(&mut self, entity: Entity, clip: AssetId) -> PlaybackHandle {
        let handle = self.server().load::<SpriteAnimationClip>(clip);
        let mut played = PlaybackHandle::INVALID;
        self.write(entity, |animator: &mut Animator2D| {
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
        self.read(entity, Animator2D::current_playback)
    }

    /// What `entity`'s sprite animator reads of `handle`.
    pub(super) fn sprite_result(&self, entity: Entity, handle: PlaybackHandle) -> PlaybackResult {
        self.read(entity, |animator: &Animator2D| animator.query_playback(handle).result)
    }
}
