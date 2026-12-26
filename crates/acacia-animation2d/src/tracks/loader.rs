//! `AssetLoader` implementation for baked `AnimationClip2D` `.acaciadata` artifacts.

use acacia_core::AssetId;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use super::clip::AnimationClip2D;
use super::codec::decode_animation_clip_2d;

pub struct AnimationClip2DLoader;

impl AssetLoader for AnimationClip2DLoader {
    type Asset = AnimationClip2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AnimationClip2D, AssetError> {
        let clip = decode_animation_clip_2d(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        if clip.skeleton_id() != AssetId::NIL {
            ctx.add_dependency(clip.skeleton_id());
        }
        Ok(clip)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
