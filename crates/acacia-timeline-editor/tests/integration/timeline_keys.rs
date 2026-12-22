//! Authoring a timeline through its panel: the toolbar, the ruler, the marks on
//! the lanes and the details column. Only the column's scroll offset is set
//! directly, and history is undone through the session as the Edit menu does.

use super::*;

const KEYS: &str = "timeline-keys";
const KEY_MARKS: &str = "timeline-key-marks";
const MARKER_MARKS: &str = "timeline-marker-marks";
const CONTINUOUS: &str = "Keys · continuous";
const DISCRETE: &str = "Keys · discrete: each holds until the next";
const NO_KEYS: &str = "Keys · none yet";

#[path = "timeline_keys/panel.rs"]
mod panel;
use panel::Panel;

fn near(left: f64, right: f64) -> bool {
    (left - right).abs() < 0.02
}

#[test]
fn the_toolbar_names_the_next_track_type_and_the_details_bind_the_track() {
    let mut panel = Panel::new();
    assert_eq!(panel.text("timeline-track-type"), "Transform3DPosition");
    panel.press("timeline-track-type-next");
    assert_eq!(panel.text("timeline-track-type"), "Transform3DRotation");
    panel.fill("timeline-track-type", "Transform2DPosition");
    panel.add_first_clip();

    let track = panel.view().tracks[0].clone();
    assert_eq!(track.type_name, "Transform2DPosition");
    assert_eq!(
        panel.document()["tracks"][0]["type"].as_str(),
        Some("Transform2DPosition")
    );
    assert_eq!(panel.selection().track, track.id);
    assert_eq!(panel.field("track.name"), track.name);

    // A binding typed in makes the slot the runtime requires, and takes the
    // old slot with it when nothing else names that.
    panel.fill_field("track.binding", "Door");
    assert_eq!(panel.document()["tracks"][0]["binding"].as_str(), Some("Door"));
    assert_eq!(panel.slots(), [("Door".to_owned(), "Entity".to_owned())]);
    assert_eq!(panel.view().tracks[0].binding, "Door");

    // A field with choices steps through them, one history entry at a time.
    let bound = panel.bytes();
    panel.next_choice("track.muted");
    assert_eq!(panel.document()["tracks"][0]["muted"].as_bool(), Some(true));
    assert_eq!(panel.field("track.muted"), "true");
    panel.undo();
    assert_eq!(panel.bytes(), bound);

    // A required field refuses to be blank, and the file does not change.
    panel.fill_field("track.name", "");
    assert_eq!(panel.bytes(), bound);
    panel.dismiss_toasts();

    // A press in the gutter of the clip's own track keeps the clip.
    let clip = panel.selection().clip;
    let row = panel.row("timeline-tracks", &track.id, "timeline-track-select");
    panel.press_element(row);
    assert_eq!(panel.selection().clip, clip);

    // Another track's gutter chooses that track, with no clip selected.
    panel.press("timeline-add-track");
    panel.select_last_clip();
    assert_eq!(panel.selection().clip, clip);
    let other = panel.view().tracks[1].id.clone();
    let row = panel.row("timeline-tracks", &other, "timeline-track-select");
    panel.press_element(row);
    assert_eq!(panel.selection().track, other);
    assert_eq!(panel.selection().clip, "");
    assert!(!panel.visible("timeline-key-kind"));
    panel.finish();
}

#[test]
fn keys_are_added_moved_edited_and_removed_on_source_history() {
    let mut panel = Panel::new();
    panel.add_first_clip();
    assert_eq!(panel.text("timeline-key-kind"), CONTINUOUS);
    assert_eq!(panel.key_times(), [0.0, 1.0]);
    panel.assert_on_ruler(panel.row(KEY_MARKS, "1", "timeline-key-mark"), 1.0);

    // A new key sits at the playhead, and is the one selected.
    panel.scrub(0.5);
    panel.press("timeline-add-key");
    let times = panel.key_times();
    assert_eq!(times.len(), 3, "{times:?}");
    assert!(near(times[1], 0.5), "{times:?}");
    assert_eq!(panel.selection().key, Some(1));
    let mark = panel.row(KEY_MARKS, "1", "timeline-key-mark");
    panel.assert_on_ruler(mark, times[1] as f32);

    // A drag writes nothing until it ends, shows where it is on the way, and
    // is one step of history.
    let before = panel.bytes();
    let at = panel.hold_drag(mark, 0.25);
    assert_eq!(panel.bytes(), before);
    assert!(panel.selection().point.is_some());
    let shown: f64 = panel
        .text_of(panel.row(KEYS, "1", "timeline-key-time"))
        .parse()
        .unwrap();
    assert!(near(shown, times[1] + 0.25), "{shown}");
    panel.assert_on_ruler(mark, shown as f32);
    let sibling_shown: f64 = panel
        .text_of(panel.row(KEYS, "0", "timeline-key-time"))
        .parse()
        .unwrap();
    assert!(near(sibling_shown, 0.0), "{sibling_shown}");
    panel.assert_on_ruler(panel.row(KEY_MARKS, "0", "timeline-key-mark"), 0.0);
    panel.release(at);
    assert_ne!(panel.bytes(), before);
    assert!(panel.selection().point.is_none());
    assert!(near(panel.key_times()[1], times[1] + 0.25));
    panel.undo();
    assert_eq!(panel.bytes(), before);

    // Escape takes a drag back.
    let at = panel.hold_drag(mark, 0.25);
    viewport::keys(&mut panel.app, &[("Escape", true), ("Escape", false)]);
    panel.release(at);
    assert_eq!(panel.bytes(), before);
    assert!(panel.selection().point.is_none());

    // Typed in the details column.
    panel.fill_row(KEYS, "1", "timeline-key-time", "0.25");
    assert_eq!(panel.key_times(), [0.0, 0.25, 1.0]);
    panel.fill_row(KEYS, "1", "timeline-key-value", "[1, 2, 3]");
    assert_eq!(panel.clip().keys[1].value, "[1, 2, 3]");

    // What the runtime could not load is refused, and leaves the file alone.
    let edited = panel.bytes();
    panel.fill_row(KEYS, "1", "timeline-key-value", "[1, 2]");
    assert_eq!(panel.bytes(), edited);
    panel.fill_row(KEYS, "1", "timeline-key-time", "1");
    assert_eq!(panel.bytes(), edited);
    panel.fill_row(KEYS, "1", "timeline-key-time", "9");
    assert_eq!(panel.bytes(), edited);
    assert_eq!(panel.key_times(), [0.0, 0.25, 1.0]);
    assert!(!notifications::toasts(&panel.app, panel.entity).is_empty());
    panel.dismiss_toasts();

    panel.press_row(KEYS, "1", "timeline-key-remove");
    assert_eq!(panel.key_times(), [0.0, 1.0]);
    panel.undo();
    assert_eq!(panel.bytes(), edited);

    // The rest of a curve's shape: interpolation, blends, extrapolation.
    assert_eq!(panel.field("clip.interpolation"), "Linear");
    panel.next_choice("clip.interpolation");
    assert_eq!(panel.field("clip.interpolation"), "CubicSpline");
    panel.fill_field("clip.blend_in", "0.25");
    panel.fill_field("clip.blend_in_curve", "InOutSine");
    panel.next_choice("clip.post_extrapolation");
    let document = panel.document();
    let clip = &document["tracks"][0]["clips"][0];
    assert_eq!(clip["interpolation"].as_str(), Some("CubicSpline"));
    assert_eq!(clip["blend_in"].as_float(), Some(0.25));
    assert_eq!(clip["blend_in_curve"].as_str(), Some("InOutSine"));
    assert_eq!(clip["post_extrapolation"].as_str(), Some("Clamp"));
    panel.finish();
}

#[test]
fn a_property_track_takes_continuous_or_discrete_from_its_first_key() {
    let mut panel = Panel::new();
    panel.fill("timeline-track-type", "Acacia.Engine.Tests.LampIntensityTrack");
    panel.add_first_clip();
    assert_eq!(panel.text("timeline-key-kind"), NO_KEYS);
    assert!(panel.visible("timeline-first-key"));

    // Nothing says what a blank key would hold, so nothing is written.
    let empty = panel.bytes();
    panel.press("timeline-add-key");
    assert_eq!(panel.bytes(), empty);
    assert!(panel.key_times().is_empty());

    panel.scrub(0.5);
    panel.fill_detail("timeline-first-key-value", "0.5");
    let times = panel.key_times();
    assert_eq!(times.len(), 1, "{times:?}");
    assert!(near(times[0], 0.5), "{times:?}");
    assert_eq!(panel.clip().keys[0].value, "0.5");
    assert_eq!(panel.text("timeline-key-kind"), CONTINUOUS);
    assert!(!panel.visible("timeline-first-key"));
    panel.undo();
    assert_eq!(panel.bytes(), empty);
    assert!(panel.visible("timeline-first-key"));

    // A second track, whose first key is a flag.
    panel.fill("timeline-track-type", "Acacia.Engine.Tests.LampLitTrack");
    panel.press("timeline-add-track");
    let view = panel.view();
    let track = view.tracks.last().unwrap();
    assert_eq!(track.type_name, "Acacia.Engine.Tests.LampLitTrack");
    let row = panel.row("timeline-tracks", &track.id, "timeline-track-select");
    panel.press_element(row);
    assert_eq!(panel.selection().track, track.id);
    panel.press("timeline-add-clip");
    panel.select_last_clip();
    panel.scrub(0.25);
    panel.fill_detail("timeline-first-key-value", "true");
    assert_eq!(panel.text("timeline-key-kind"), DISCRETE);
    assert_eq!(panel.clip().keys[0].value, "true");

    // A discrete value only steps.
    assert_eq!(panel.field("clip.interpolation"), "Step");
    let stepped = panel.bytes();
    panel.fill_field("clip.interpolation", "Linear");
    assert_eq!(panel.bytes(), stepped);

    // Its next key copies the one before it, and takes only its kind of value.
    panel.scrub(0.75);
    panel.press("timeline-add-key");
    assert_eq!(panel.clip().keys[1].value, "true");
    let keyed = panel.bytes();
    panel.fill_row(KEYS, "1", "timeline-key-value", "maybe");
    assert_eq!(panel.bytes(), keyed);
    panel.fill_row(KEYS, "1", "timeline-key-value", "false");
    assert_eq!(panel.clip().keys[1].value, "false");
    panel.finish();
}

#[test]
fn an_event_clip_holds_no_keys_and_moves_to_a_slot_its_mode_can_drive() {
    let mut panel = Panel::new();
    panel.fill("timeline-track-type", "Control");
    panel.add_first_clip();
    assert!(!panel.visible("timeline-key-kind"));
    let before = panel.bytes();
    panel.press("timeline-add-key");
    assert_eq!(panel.bytes(), before);

    assert_eq!(panel.field("clip.mode"), "EnableEntity");
    panel.next_choice("clip.mode");
    let document = panel.document();
    let clip = &document["tracks"][0]["clips"][0];
    assert_eq!(clip["mode"].as_str(), Some("SpawnPrefab"));
    let binding = clip["binding"].as_str().unwrap().to_owned();
    assert!(
        panel.slots().contains(&(binding.clone(), "Asset".to_owned())),
        "{binding}: {:?}",
        panel.slots()
    );
    panel.next_choice("clip.mode");
    let document = panel.document();
    let clip = &document["tracks"][0]["clips"][0];
    let binding = clip["binding"].as_str().unwrap().to_owned();
    assert!(
        panel.slots().contains(&(binding.clone(), "TimeControl".to_owned())),
        "{binding}: {:?}",
        panel.slots()
    );
    panel.finish();
}

#[test]
fn markers_are_added_moved_filled_in_and_removed_on_source_history() {
    let mut panel = Panel::new();
    panel.scrub(2.0);
    let empty = panel.bytes();
    panel.press("timeline-add-marker");
    let marker = panel.view().markers[0].clone();
    assert_eq!(marker.type_name, "Signal");
    assert!(near(marker.time, 2.0), "{}", marker.time);
    let mark = panel.row(MARKER_MARKS, &marker.id, "timeline-marker-mark");
    panel.assert_on_ruler(mark, marker.time as f32);

    // A press selects it, and leaves it where it is.
    let added = panel.bytes();
    panel.press_element(mark);
    assert_eq!(panel.selection().marker, marker.id);
    assert_eq!(panel.field("marker.type"), "Signal");
    assert_eq!(panel.bytes(), added);

    let at = panel.hold_drag(mark, 1.0);
    assert_eq!(panel.bytes(), added);
    panel.assert_on_ruler(mark, marker.time as f32 + 1.0);
    panel.release(at);
    let time = panel.document()["markers"][0]["time"].as_float().unwrap();
    assert!(near(time, marker.time + 1.0), "{time}");
    panel.undo();
    assert_eq!(panel.bytes(), added);

    panel.fill_field("marker.payload", "cue=door");
    panel.fill_field("marker.binding", "Marked");
    let document = panel.document();
    let saved = &document["markers"][0];
    assert_eq!(saved["payload"]["cue"].as_str(), Some("door"));
    assert_eq!(saved["binding"].as_str(), Some("Marked"));
    assert!(panel.slots().iter().any(|(id, _)| id == "Marked"));

    panel.press("timeline-remove-marker");
    assert!(panel.view().markers.is_empty());
    assert_ne!(panel.bytes(), empty);
    panel.undo();
    assert_eq!(panel.view().markers.len(), 1);
    panel.finish();
}

#[test]
fn a_scrub_previews_without_writing_until_stopped_or_left() {
    let mut panel = Panel::new();
    panel.add_first_clip();
    let before = panel.bytes();
    assert_eq!(panel.preview_time(), None);
    assert!(!panel.visible("timeline-preview-stop"));

    // Letting go of the ruler leaves the preview up.
    panel.scrub(0.5);
    let time = panel.preview_time().unwrap();
    assert!(near(f64::from(time), 0.5), "{time}");
    assert_eq!(
        panel.text("timeline-preview-status"),
        "Previewing: the source is unchanged"
    );
    assert!(panel.visible("timeline-preview-stop"));
    assert_eq!(panel.bytes(), before);

    // An edit does not move it.
    panel.press("timeline-add-key");
    assert_ne!(panel.bytes(), before);
    assert_eq!(panel.preview_time(), Some(time));

    panel.press("timeline-preview-stop");
    assert_eq!(panel.preview_time(), None);
    assert_eq!(panel.text("timeline-preview-status"), "");
    assert!(!panel.visible("timeline-preview-stop"));

    // A drag along the ruler follows the pointer, clamped to the timeline.
    let edited = panel.bytes();
    let start = panel.ruler_point(1.0);
    let middle = panel.ruler_point(2.0);
    let past_the_end = panel.ruler_point(40.0);
    pointer_frame(&mut panel.app, start, true);
    pointer_frame(&mut panel.app, middle, true);
    run_until_idle(&mut panel.app);
    assert!(near(f64::from(panel.preview_time().unwrap()), 2.0));
    pointer_frame(&mut panel.app, past_the_end, true);
    run_until_idle(&mut panel.app);
    assert_eq!(panel.preview_time(), Some(8.0));
    panel.release(past_the_end);
    assert_eq!(panel.preview_time(), Some(8.0));
    assert_eq!(panel.bytes(), edited);

    // Leaving the panel ends it, and coming back does not open another.
    asset_preview::show(&mut panel.app, "timeline", "assets");
    assert_eq!(panel.preview_time(), None);
    asset_preview::show(&mut panel.app, "assets", "timeline");
    assert_eq!(panel.preview_time(), None);
    assert_eq!(panel.bytes(), edited);
    panel.finish();
}
