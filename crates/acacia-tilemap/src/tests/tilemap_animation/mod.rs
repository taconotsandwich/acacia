use super::*;
use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::{AssetId, RectInt, Vector2Int};

use crate::TileCell2D;

fn frame(id: AssetId) -> TilemapAnimationFrame {
    TilemapAnimationFrame::new(acacia_core::AssetRef::new(id))
}

fn clip(repeat_count: u32, direction: PlaybackDirection) -> (TilemapAnimationClip, [AssetId; 3]) {
    let ids = [AssetId::new(), AssetId::new(), AssetId::new()];
    let clip = TilemapAnimationClip::build(
        vec![frame(ids[0]), frame(ids[1]), frame(ids[2])],
        vec![0.1, 0.2, 0.3],
        repeat_count,
        direction,
    )
    .unwrap();
    (clip, ids)
}

#[test]
fn rejects_empty_and_invalid_frames() {
    assert_eq!(
        TilemapAnimationClip::build(Vec::new(), Vec::new(), 0, PlaybackDirection::Forward,).unwrap_err(),
        TilemapAnimationClipError::Empty
    );
    let error =
        TilemapAnimationClip::build(vec![frame(AssetId::new())], vec![0.0], 0, PlaybackDirection::Forward).unwrap_err();
    assert!(matches!(
        error,
        TilemapAnimationClipError::InvalidDuration { frame: 0, .. }
    ));
    assert_eq!(
        TilemapAnimationClip::build(vec![frame(AssetId::new())], Vec::new(), 0, PlaybackDirection::Forward,)
            .unwrap_err(),
        TilemapAnimationClipError::DurationCountMismatch {
            frames: 1,
            durations: 0,
        }
    );
}

#[test]
fn frame_selection_uses_canonical_variable_duration_semantics() {
    let (clip, _) = clip(0, PlaybackDirection::Forward);
    assert_eq!(clip.frame_index_at(0.05), 0);
    assert_eq!(clip.frame_index_at(0.15), 1);
    assert_eq!(clip.frame_index_at(0.35), 2);
    assert_eq!(clip.frame_index_at(0.65), 0);
}

#[test]
fn reverse_and_ping_pong_reverse_start_at_last_frame() {
    let (reverse, _) = clip(0, PlaybackDirection::Reverse);
    let (ping_pong_reverse, _) = clip(0, PlaybackDirection::PingPongReverse);
    assert_eq!(reverse.frame_index_at(0.0), 2);
    assert_eq!(ping_pong_reverse.frame_index_at(0.0), 2);
}

#[test]
fn ping_pong_repeat_counts_are_directional_traversals() {
    let frames = (0..4).map(|_| frame(AssetId::new())).collect();
    let ping_pong = TilemapAnimationClip::build(frames, vec![1.0; 4], 1, PlaybackDirection::PingPong).unwrap();
    let sequence = (0..4)
        .map(|time| ping_pong.frame_index_at(time as f32))
        .collect::<Vec<_>>();
    assert_eq!(sequence, [0, 1, 2, 3]);
    assert_eq!(ping_pong.playback_secs(), Some(4.0));
    assert_eq!(ping_pong.frame_index_at(4.0), 3);

    let frames = (0..4).map(|_| frame(AssetId::new())).collect();
    let ping_pong = TilemapAnimationClip::build(frames, vec![1.0; 4], 2, PlaybackDirection::PingPong).unwrap();
    let sequence = (0..7)
        .map(|time| ping_pong.frame_index_at(time as f32))
        .collect::<Vec<_>>();
    assert_eq!(sequence, [0, 1, 2, 3, 2, 1, 0]);
    assert_eq!(ping_pong.playback_secs(), Some(7.0));

    let frames = (0..4).map(|_| frame(AssetId::new())).collect();
    let reverse = TilemapAnimationClip::build(frames, vec![1.0; 4], 3, PlaybackDirection::PingPongReverse).unwrap();
    let sequence = (0..10)
        .map(|time| reverse.frame_index_at(time as f32))
        .collect::<Vec<_>>();
    assert_eq!(sequence, [3, 2, 1, 0, 1, 2, 3, 2, 1, 0]);
    assert_eq!(reverse.playback_secs(), Some(10.0));
    assert_eq!(reverse.frame_index_at(10.0), 0);
}

#[test]
fn finite_playback_stops_on_exact_final_frame() {
    let (clip, _) = clip(2, PlaybackDirection::PingPong);
    assert!((clip.playback_secs().unwrap() - 0.9).abs() < 1e-6);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, clip);
    let mut animator = TilemapAnimator::new(handle);
    animator.resume();
    let loaded = animator.clip.get().unwrap();
    animator.advance(&loaded, 1.0);
    assert!(!animator.is_playing());
    assert!(animator.just_finished());
    assert_eq!(animator.current_frame(), Some(0));
}

#[test]
fn selection_replaces_the_tile_data_and_clears_the_cells() {
    let (clip, ids) = clip(0, PlaybackDirection::Forward);
    let clip_handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip_handle);
    acacia_loader::engine::handle_set_loaded(&clip_handle, clip.clone());
    let mut animator = TilemapAnimator::new(clip_handle);
    animator.seek(0.15);
    let mut tilemap = Tilemap2D::default()
        .with_tileset_handle(Handle::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(ids[0]))
        .with_cell_bounds(RectInt::new(Vector2Int::new(-2, 3), Vector2Int::new(2, 1)))
        .unwrap();
    tilemap.set_tile(Vector2Int::new(-1, 3), TileCell2D::new(5)).unwrap();

    apply_selected_frame(&animator, &clip, &mut tilemap);

    assert_eq!(tilemap.tile_data().id(), ids[1]);
    // The selected frame's own bounds arrive with its tile data.
    assert_eq!(tilemap.cell_bounds(), RectInt::default());
    assert!(tilemap.tiles().is_empty());
    assert_eq!(tilemap.get_tile(Vector2Int::new(-1, 3)), TileCell2D::EMPTY);
}
