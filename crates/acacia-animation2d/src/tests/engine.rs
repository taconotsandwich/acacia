use acacia_core::{AssetId, AssetState};
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::StoredSpriteAnimationClip;
use crate::engine::{clip_frames, clip_handle, clip_new};
use crate::{SpriteAnimationClip, SpriteAnimationClipLoader};
use acacia_animation_core::PlaybackDirection;

#[test]
fn clip_handle_shares_the_handle_the_server_holds_for_the_clip() {
    let id = AssetId::new();
    let empty = StoredSpriteAnimationClip {
        frames: Vec::new(),
        frame_durations: Vec::new(),
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    };
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&empty).unwrap()).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(SpriteAnimationClipLoader);
    let served = server.load_from_bytes::<SpriteAnimationClip>(id, &bytes);
    let frames = (0..3).map(|_| Handle::<Sprite>::new(AssetId::new())).collect();
    let clip = clip_new(frames, vec![0.0, 0.1, 0.2, 0.3], 0, PlaybackDirection::Forward);
    assert!(acacia_loader::engine::handle_reload_with(&served, clip));

    let handle = clip_handle(Some(&server), id);

    assert_eq!(handle.id(), id);
    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().map(|clip| clip_frames(&clip).len()), Some(3));
}

#[test]
fn clip_handle_without_a_server_is_a_bare_handle_for_the_id() {
    let id = AssetId::new();

    let handle = clip_handle(None, id);

    assert_eq!(handle.id(), id);
    assert_eq!(handle.state(), AssetState::NotLoaded);
    assert!(handle.get().is_none());
}
