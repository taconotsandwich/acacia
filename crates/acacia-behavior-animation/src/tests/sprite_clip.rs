//! Sprite clips that need no sprite assets.

use acacia_animation_core::PlaybackDirection;
use acacia_animation2d::SpriteAnimationClip;
use acacia_core::AssetId;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::{AssetServer, Handle};

use super::assets;

const EXTENSION: &str = "fixtureclip";

/// Reads a clip of eight bytes, the frame count and the seconds each frame
/// shows. It plays once, forward.
struct FixtureClipLoader;

impl AssetLoader for FixtureClipLoader {
    type Asset = SpriteAnimationClip;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<SpriteAnimationClip, AssetError> {
        let field = |range: std::ops::Range<usize>| -> [u8; 4] { bytes[range].try_into().expect("four bytes") };
        let frames = u32::from_le_bytes(field(0..4));
        let seconds = f32::from_le_bytes(field(4..8));
        Ok(acacia_animation2d::engine::clip_new(
            (0..frames).map(|_| Handle::new(AssetId::new())).collect(),
            (0..=frames).map(|index| index as f32 * seconds).collect(),
            1,
            PlaybackDirection::Forward,
        ))
    }

    fn extensions(&self) -> &[&str] {
        &[EXTENSION]
    }
}

/// Adds the loader of the clips [`load`] makes.
pub(super) fn register_loader(server: &mut AssetServer) {
    server.register_loader(FixtureClipLoader);
}

/// Loads `id` as a clip that shows `frames` frames once, `seconds` each.
pub(super) fn load(server: &mut AssetServer, id: AssetId, frames: u32, seconds: f32) -> Handle<SpriteAnimationClip> {
    let mut bytes = frames.to_le_bytes().to_vec();
    bytes.extend_from_slice(&seconds.to_le_bytes());
    assets::load(server, id, EXTENSION, &bytes)
}
