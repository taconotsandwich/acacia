//! `AssetLoader` implementations for baked `Skeleton2D` and `Skin2D` artifacts.

use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use super::asset::Skeleton2D;
use super::codec::{decode_skeleton_2d, decode_skin_2d};
use super::skin::Skin2D;

pub struct Skeleton2DLoader;

impl AssetLoader for Skeleton2DLoader {
    type Asset = Skeleton2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Skeleton2D, AssetError> {
        let skeleton = decode_skeleton_2d(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        for &sprite_id in skeleton.sprite_dependencies() {
            ctx.add_dependency(sprite_id);
        }
        Ok(skeleton)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

pub struct Skin2DLoader;

impl AssetLoader for Skin2DLoader {
    type Asset = Skin2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Skin2D, AssetError> {
        let skin = decode_skin_2d(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))?;
        for &sprite_id in skin.sprite_dependencies() {
            ctx.add_dependency(sprite_id);
        }
        Ok(skin)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
