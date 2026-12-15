//! The sprite clip preview as the Animation Inspector meets it: a reading like a graph
//! preview's, of a playback it can interrupt, that ends with its source. How the player
//! plays is tested with the player.

use acacia_animation3d::inspection::AnimationEntryTarget;
use acacia_core::AssetId;
use acacia_core::playback::{PlaybackHistoryEvent, PlaybackPhase, PlaybackResult, PlaybackRow};

use super::*;
use acacia_editor::session::AssetCreation;
use acacia_editor::session::fixture::{FixtureBackend, play_session};

/// Every step is a binary fraction of a half-second clip, so times add up exactly.
const DT: f32 = 0.125;

/// A new clip of two quarter-second frames, selected.
fn new_clip(session: &mut EditorSession) -> AssetId {
    let created = session.create_and_select_asset(AssetCreation::SpriteClip);
    assert!(created.is_success(), "{created:?}");
    let clip = session.snapshot().selected_asset_id;
    let add_frame = |session: &mut EditorSession| {
        let stamp = session.snapshot().animation_selection.clip_stamp;
        let added = session.add_animation_frame(&stamp);
        assert!(added.is_success(), "{added:?}");
    };
    add_frame(session);
    let stamp = session.snapshot().animation_selection.duration_stamp;
    let timed = session.edit_animation_key_duration(&stamp, "0.25");
    assert!(timed.is_success(), "{timed:?}");
    // A new frame lasts as long as the one before it.
    add_frame(session);
    let duration = session.snapshot().animation_panel.unwrap().duration;
    assert!((duration - 0.5).abs() < 1e-4, "{duration}");
    session.select_animation_key(0);
    clip.parse().unwrap()
}

/// A project that can enter Play, holding a clip, selected.
fn project() -> (tempfile::TempDir, EditorSession, AssetId) {
    crate::initialize_editor_registry();
    let (temp, mut session) = play_session(FixtureBackend::default());
    enable_test_engine_package(&temp.path().join("play-project"), "acacia-animation2d");
    session.reload_packages().unwrap();
    let clip = new_clip(&mut session);
    (temp, session, clip)
}

/// Open the preview the panel asks for, and say where to read it.
fn previewing(session: &mut EditorSession) -> AnimationInspectionSource {
    session.sync_animation_preview(true);
    session.animation_inspection_source().unwrap()
}

/// The one playback a reading of `source` holds.
fn only_row(session: &mut EditorSession, source: AnimationInspectionSource) -> PlaybackRow {
    let reading = session.inspect_animation(source).unwrap();
    assert!(reading.animators.is_empty());
    assert_eq!(reading.sprites.len(), 1);
    let [row] = reading.sprites[0].playbacks.as_slice() else {
        panic!("one playback in {:?}", reading.sprites[0].playbacks);
    };
    row.clone()
}

#[test]
fn a_reading_names_the_playback_its_owner_its_clip_and_how_far_it_got() {
    let (_temp, mut session, clip) = project();
    let source = previewing(&mut session);
    let AnimationInspectionSource::Preview(owner) = source else {
        panic!("a preview is read as one: {source:?}");
    };

    let held = only_row(&mut session, source);
    assert!(held.handle.is_valid());
    assert_eq!(held.owner.value(), owner.value());
    assert_eq!(held.asset, Some(clip));
    assert_eq!(held.source_node, None);
    assert_eq!(held.time, Some(0.0));
    assert_eq!(held.phase, PlaybackPhase::Paused);
    assert_eq!(held.result, PlaybackResult::Active);

    session.play_animation_preview();
    session.step_animator_preview(DT).unwrap();

    let playing = only_row(&mut session, source);
    assert_eq!(playing.handle, held.handle);
    assert_eq!(playing.time, Some(DT));
    assert_eq!(playing.progress, Some(0.25));
    assert_eq!(playing.phase, PlaybackPhase::Playing);
    let reading = session.inspect_animation(source).unwrap();
    assert!(reading.history.iter().any(|entry| entry.event
        == PlaybackHistoryEvent::Started {
            handle: held.handle,
            owner: held.owner,
            asset: Some(clip),
        }));
}

#[test]
fn an_interrupted_preview_stays_open_and_reads_cancelled() {
    let (_temp, mut session, _) = project();
    let source = previewing(&mut session);
    session.play_animation_preview();
    session.step_animator_preview(DT).unwrap();
    let handle = only_row(&mut session, source).handle;

    session.interrupt_animator_preview().unwrap();

    let frame = session.inspect_animation(source).unwrap().frame;
    let ended = only_row(&mut session, source);
    assert_eq!(ended.handle, handle);
    assert_eq!(ended.result, PlaybackResult::Cancelled);
    assert_eq!(ended.phase, PlaybackPhase::Holding);
    assert_eq!(ended.time, Some(DT));

    session.step_animator_preview(DT).unwrap();
    session.interrupt_animator_preview().unwrap();

    let reading = session.inspect_animation(source).unwrap();
    assert!(reading.frame > frame);
    assert!(reading.history.iter().any(|entry| entry.event
        == PlaybackHistoryEvent::Ended {
            handle,
            result: PlaybackResult::Cancelled,
        }));
    let later = only_row(&mut session, source);
    assert_eq!(later.result, PlaybackResult::Cancelled);
    assert_eq!(later.time, Some(DT), "nothing runs to move it");
}

#[test]
fn nothing_is_interrupted_without_a_preview() {
    let (_temp, mut session, _) = project();
    assert_eq!(
        session.interrupt_animator_preview(),
        Err(AnimationInspectionError::NoPreview)
    );
}

#[test]
fn a_row_leads_to_its_clip() {
    let (_temp, mut session, clip) = project();
    let source = previewing(&mut session);
    let other = new_clip(&mut session);
    assert_eq!(session.snapshot().selected_asset_id, other.to_string());

    session
        .navigate_animation_entry(source, AnimationEntryTarget::Asset(clip))
        .unwrap();

    assert_eq!(session.snapshot().selected_asset_id, clip.to_string());
    assert_eq!(only_row(&mut session, source).asset, Some(clip));
}

#[test]
fn closing_ends_the_preview_and_another_of_the_same_clip_is_not_the_one_read() {
    let (_temp, mut session, clip) = project();
    let source = previewing(&mut session);

    session.close_animator_preview();

    assert!(session.preview_owners().is_empty());
    assert_eq!(session.animation_inspection_source(), None);
    assert_eq!(
        session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(
        session.navigate_animation_entry(source, AnimationEntryTarget::Asset(clip)),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(
        session.step_animator_preview(DT),
        Err(AnimationInspectionError::NoPreview)
    );

    let again = previewing(&mut session);
    assert_ne!(again, source);
    assert_eq!(
        session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(only_row(&mut session, again).asset, Some(clip));
}

#[test]
fn another_clip_replaces_the_preview() {
    let (_temp, mut session, _) = project();
    let source = previewing(&mut session);
    let other = new_clip(&mut session);

    let replaced = previewing(&mut session);

    assert_ne!(replaced, source);
    assert_eq!(session.preview_owners().len(), 1);
    assert_eq!(
        session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(only_row(&mut session, replaced).asset, Some(other));
}

#[test]
fn an_edit_of_the_clip_is_followed_under_the_same_playback() {
    let (_temp, mut session, _) = project();
    let source = previewing(&mut session);
    let handle = only_row(&mut session, source).handle;

    let stamp = session.snapshot().animation_selection.duration_stamp;
    let timed = session.edit_animation_key_duration(&stamp, "0.5");
    assert!(timed.is_success(), "{timed:?}");
    session.sync_animation_preview(true);

    assert_eq!(session.animation_inspection_source(), Some(source));
    session.play_animation_preview();
    session.step_animator_preview(DT).unwrap();
    let followed = only_row(&mut session, source);
    assert_eq!(followed.handle, handle);
    assert_eq!(followed.result, PlaybackResult::Active);
    assert_eq!(followed.progress, Some(DT / 0.75));
}

#[test]
fn entering_play_ends_the_preview_and_none_opens_until_play_stops() {
    let (_temp, mut session, clip) = project();
    let source = previewing(&mut session);

    session.enter_play_mode().unwrap();

    assert!(session.preview_owners().is_empty());
    assert_eq!(
        session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
    assert_eq!(
        session.interrupt_animator_preview(),
        Err(AnimationInspectionError::NoPreview)
    );
    session.sync_animation_preview(true);
    assert!(session.preview_owners().is_empty());
    assert!(session.snapshot().animation_preview.is_none());

    session.exit_play_mode().unwrap();
    assert!(session.preview_owners().is_empty());

    let again = previewing(&mut session);
    assert_ne!(again, source);
    assert_eq!(only_row(&mut session, again).asset, Some(clip));
}

#[test]
fn a_project_switch_ends_the_preview() {
    crate::initialize_editor_registry();
    let (temp, mut session, _) = project();
    let source = previewing(&mut session);
    let other = temp.path().join("other");
    EditorSession::create_project(&other, None).unwrap();

    session.replace_project(&other).unwrap();

    assert!(session.preview_owners().is_empty());
    assert_eq!(
        session.inspect_animation(source),
        Err(AnimationInspectionError::StaleSession)
    );
}
