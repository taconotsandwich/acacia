//! A preview runs the real tick and reads through the recorder Play uses, on a clock
//! only its owner moves.

use acacia_core::AssetId;
use acacia_core::playback::{PlaybackHistoryEvent, PlaybackPhase, PlaybackResult};
use acacia_render2d::sprite_asset::Sprite;

use super::*;
use crate::animator::SpritePlayOptions;
use acacia_animation_core::PlaybackDirection;

/// Every step is a binary fraction, so times add up exactly.
const DT: f32 = 0.125;

/// A clip of two quarter-second frames, played `repeat_count` times.
fn clip(repeat_count: u32) -> Handle<SpriteAnimationClip> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        SpriteAnimationClip {
            frames: (0..2).map(|_| Handle::<Sprite>::new(AssetId::new())).collect(),
            frame_offsets: vec![0.0, 0.25, 0.5],
            repeat_count,
            direction: PlaybackDirection::Forward,
        }
    ));
    handle
}

fn playing(clip: &Handle<SpriteAnimationClip>) -> SpriteAnimationPreview {
    let mut preview = SpriteAnimationPreview::open(clip.clone());
    preview.animator_mut().play_owned_handle(
        clip.clone(),
        SpritePlayOptions {
            owner: acacia_core::engine::playback_owner_from_raw(9),
            ..SpritePlayOptions::default()
        },
    );
    preview
}

fn events(preview: &SpriteAnimationPreview) -> Vec<PlaybackHistoryEvent> {
    let history = preview.history().into_iter();
    history.map(|entry| entry.event).collect()
}

#[test]
fn time_moves_only_when_stepped_and_the_reading_says_how_far() {
    let clip = clip(0);
    let mut preview = playing(&clip);
    assert!(preview.rows().is_empty(), "nothing read before the first frame");
    assert_eq!(preview.frame(), 0);
    let handle = preview.animator().current_playback();
    assert!(handle.is_valid());
    assert_eq!(preview.animator().time(), 0.0);

    preview.step(DT);
    preview.step(DT);
    preview.step(DT);
    assert_eq!(preview.frame(), 3);
    assert_eq!(preview.animator().time(), 3.0 * DT);
    assert_eq!(preview.animator().resolved_frame(), Some(1));

    let rows = preview.rows();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.handle, handle);
    assert_eq!(row.owner, acacia_core::engine::playback_owner_from_raw(9));
    assert_eq!(row.asset, Some(clip.id()));
    assert_eq!(row.time, Some(3.0 * DT));
    assert_eq!(row.progress, Some(0.75));
    assert_eq!(row.phase, PlaybackPhase::Playing);
    assert_eq!(row.result, PlaybackResult::Active);
    assert_eq!(
        events(&preview),
        [PlaybackHistoryEvent::Started {
            handle,
            owner: acacia_core::engine::playback_owner_from_raw(9),
            asset: Some(clip.id()),
        }]
    );
}

#[test]
fn a_step_of_no_time_moves_nothing_and_reads_what_was_asked() {
    let clip = clip(0);
    let mut preview = playing(&clip);
    let handle = preview.animator().current_playback();
    preview.step(DT);
    preview.animator_mut().stop_playback(handle);
    assert_eq!(preview.rows()[0].result, PlaybackResult::Active);

    preview.step(0.0);
    assert_eq!(preview.animator().time(), DT);
    let rows = preview.rows();
    assert_eq!(rows[0].result, PlaybackResult::Cancelled);
    assert_eq!(rows[0].phase, PlaybackPhase::Holding);
    assert_eq!(rows[0].time, Some(DT));
}

#[test]
fn a_stopped_playback_stays_cancelled_however_long_the_preview_runs() {
    let clip = clip(0);
    let mut preview = playing(&clip);
    let handle = preview.animator().current_playback();
    preview.step(DT);
    preview.animator_mut().stop_playback(handle);
    for _ in 0..4 {
        preview.step(DT);
    }
    assert_eq!(preview.animator().time(), DT);
    assert!(!preview.animator().is_playing());
    assert_eq!(preview.rows()[0].result, PlaybackResult::Cancelled);
    assert!(events(&preview).contains(&PlaybackHistoryEvent::Ended {
        handle,
        result: PlaybackResult::Cancelled,
    }));
}

#[test]
fn a_finite_clip_completes_through_the_tick_and_a_lost_one_reads_lost() {
    let finite = clip(1);
    let mut preview = playing(&finite);
    for _ in 0..4 {
        preview.step(DT);
    }
    assert_eq!(preview.rows()[0].result, PlaybackResult::Completed);

    let lost = clip(0);
    let mut preview = playing(&lost);
    preview.step(DT);
    acacia_loader::engine::handle_set_missing(&lost);
    preview.step(0.0);
    assert_eq!(preview.rows()[0].result, PlaybackResult::TargetLost);
    assert!(!preview.animator().is_playing());
}

#[test]
fn opening_a_preview_touches_no_other_world_and_costs_no_asset_server() {
    let preview = SpriteAnimationPreview::open(clip(0));
    assert!(preview.app.world.get_resource::<acacia_loader::AssetServer>().is_none());
}
