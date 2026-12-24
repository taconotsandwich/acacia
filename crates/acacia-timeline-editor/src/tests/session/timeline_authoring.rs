//! Timeline documents authored through the commands the panel sends. Each test
//! reads the source file back, which is what the runtime loader will read.

use super::*;
use acacia_editor::state::{TimelineClipView, TimelinePanelView};

/// An eight second timeline, open in its panel.
struct Shot {
    _temp: tempfile::TempDir,
    session: EditorSession,
    source: std::path::PathBuf,
}

impl Shot {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("shot");
        let (mut session, _) = EditorSession::create_project(&project, None).unwrap();
        let (created, path) = session.create_timeline("Shot", 8.0);
        assert!(created.is_success(), "{created:?}");
        let path = path.unwrap();
        let id = session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .cloned()
            .unwrap()
            .id;
        assert!(session.select_asset(&id).is_success());
        Self {
            _temp: temp,
            session,
            source: project.join(path),
        }
    }

    fn view(&self) -> TimelinePanelView {
        self.session.snapshot().timeline_panel.unwrap()
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.source).unwrap()
    }

    fn document(&self) -> toml_edit::DocumentMut {
        String::from_utf8(self.bytes()).unwrap().parse().unwrap()
    }

    /// The slots the document declares, as `(id, kind)`.
    fn slots(&self) -> Vec<(String, String)> {
        let document = self.document();
        let Some(slots) = document.get("bindings").and_then(|item| item.as_array_of_tables()) else {
            return Vec::new();
        };
        slots
            .iter()
            .map(|slot| {
                (
                    slot["id"].as_str().unwrap().to_owned(),
                    slot["kind"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    fn slot_ids(&self) -> Vec<String> {
        self.slots().into_iter().map(|(id, _)| id).collect()
    }

    /// A new track of `type_name`, selected, with a one second clip at its
    /// start, selected.
    fn add_clip(&mut self, type_name: &str) -> TimelineClipView {
        let added = self.session.timeline_add_track_of_type(type_name);
        assert!(added.is_success(), "{added:?}");
        let track = self.view().tracks.last().unwrap().id.clone();
        self.session.select_timeline_track(&track);
        let appended = self.session.timeline_append_clip();
        assert!(appended.is_success(), "{appended:?}");
        let view = self.view();
        let clip = view.clips.iter().rfind(|clip| clip.track_id == track).unwrap();
        self.session.select_timeline_clip(&track, &clip.id);
        clip.clone()
    }

    fn clip(&self) -> TimelineClipView {
        let snapshot = self.session.snapshot();
        let selection = &snapshot.timeline_selection;
        let view = snapshot.timeline_panel.as_ref().unwrap();
        view.clips
            .iter()
            .find(|clip| clip.track_id == selection.track && clip.id == selection.clip)
            .unwrap()
            .clone()
    }

    fn key_times(&self) -> Vec<f64> {
        self.clip().keys.iter().map(|key| key.time).collect()
    }

    fn set(&mut self, row: &str, value: &str) {
        let set = self.session.timeline_edit_field(row, value);
        assert!(set.is_success(), "{row} = {value}: {set:?}");
    }

    /// `edit` is refused, with a message holding `because`, and writes nothing.
    fn refused(&mut self, because: &str, edit: impl FnOnce(&mut EditorSession) -> EditorCommandResult) {
        let before = self.bytes();
        let result = edit(&mut self.session);
        assert!(!result.is_success(), "{result:?}");
        assert!(
            format!("{result:?}").contains(because),
            "{result:?} does not say '{because}'"
        );
        assert_eq!(self.bytes(), before);
    }
}

fn field_of<'a>(
    fields: &'a [acacia_editor::state::TimelineFieldView],
    key: &str,
) -> &'a acacia_editor::state::TimelineFieldView {
    fields.iter().find(|field| field.key == key).unwrap()
}

#[test]
fn keys_run_in_the_clip_own_time_and_stay_in_order() {
    let mut shot = Shot::new();
    let clip = shot.add_clip("Transform3DPosition");
    assert_eq!(clip.keys.len(), 2, "a new transform clip is a ramp");
    assert!(clip.curve);
    assert!(!clip.discrete);
    // Two seconds played at double speed hold four seconds of keys.
    shot.set("clip.duration", "2");
    shot.set("clip.speed", "2");
    assert_eq!(shot.key_times(), [0.0, 1.0]);

    // The playhead half a second in is one second of the clip's own time, which
    // lands on a key, so it goes a little further.
    shot.session.scrub_timeline(0.75);
    assert!(shot.session.timeline_add_key_at_playhead("").is_success());
    assert_eq!(shot.key_times(), [0.0, 1.0, 1.5]);
    assert_eq!(shot.session.snapshot().timeline_selection.key, Some(2));
    assert_eq!(
        shot.clip().keys[2].value,
        shot.clip().keys[1].value,
        "a blank value copies the key before"
    );

    shot.refused("4", |session| session.timeline_set_key_time(2, "4.5"));
    shot.refused("number", |session| session.timeline_set_key_time(2, "soon"));
    shot.refused("key", |session| session.timeline_set_key_time(2, "1"));

    // A key moved past another follows the selection and is rewritten in order.
    assert!(shot.session.timeline_set_key_time(0, "3").is_success());
    assert_eq!(shot.key_times(), [1.0, 1.5, 3.0]);
    assert_eq!(shot.session.snapshot().timeline_selection.key, Some(2));
    let document = shot.document();
    let keys = document["tracks"][0]["clips"][0]["keyframes"].as_value().unwrap();
    let times: Vec<f64> = keys
        .as_array()
        .unwrap()
        .iter()
        .map(|key| key.as_inline_table().unwrap()["time"].as_float().unwrap())
        .collect();
    assert_eq!(times, [1.0, 1.5, 3.0]);

    assert!(shot.session.timeline_set_key_value(1, "[1, 2, 3]").is_success());
    assert_eq!(shot.clip().keys[1].value, "[1, 2, 3]");
    shot.refused("3", |session| session.timeline_set_key_value(1, "[1, 2]"));
    shot.refused("", |session| session.timeline_set_key_value(1, "true"));
    shot.refused("no key", |session| session.timeline_set_key_value(9, "[1, 2, 3]"));

    let before = shot.bytes();
    assert!(shot.session.timeline_remove_key(1).is_success());
    assert_eq!(shot.key_times(), [1.0, 3.0]);
    assert!(shot.session.undo().is_success());
    assert_eq!(shot.bytes(), before, "one edit is one undo");
}

#[test]
fn a_clip_of_every_declared_kind_holds_keys_of_that_kind() {
    let mut shot = Shot::new();
    for (type_name, value, bad) in [
        ("Transform3DRotation", "[0, 0, 0, 1]", "[0, 0, 1]"),
        ("Transform2DPosition", "[4, 5]", "[4, 5, 6]"),
        ("Transform2DScale", "[2, 2]", "2"),
        ("Transform2DRotation", "1.5", "[1, 2]"),
        ("AnimationOverride", "0.25", "yes"),
    ] {
        shot.add_clip(type_name);
        assert!(shot.session.timeline_set_key_value(0, value).is_success());
        assert_eq!(shot.clip().keys[0].value, value);
        assert!(
            !shot.session.timeline_set_key_value(0, bad).is_success(),
            "{type_name} took {bad}"
        );
    }
}

#[test]
fn a_clip_without_a_curve_refuses_keys() {
    let mut shot = Shot::new();
    for type_name in ["Activation", "Audio", "MethodCall", "Control", "Playable"] {
        let clip = shot.add_clip(type_name);
        assert!(!clip.curve, "{type_name}");
        shot.refused("holds no keys", |session| session.timeline_add_key_at_playhead("1"));
    }
}

#[test]
fn a_property_track_takes_its_kind_from_its_first_key() {
    let mut shot = Shot::new();
    let clip = shot.add_clip("Game.Scene.LampEnabledTrack");
    assert!(clip.curve && clip.keys.is_empty());
    let document = shot.document();
    assert!(
        document["tracks"][0]["clips"][0]["keyframes"]
            .as_array()
            .is_some_and(|keys| keys.is_empty()),
        "the strict loader needs the key to exist"
    );

    shot.refused("first key", |session| session.timeline_add_key_at_playhead(""));
    assert!(shot.session.timeline_add_key_at_playhead("true").is_success());
    let clip = shot.clip();
    assert!(clip.discrete, "a flag can only step");
    assert_eq!(clip.keys[0].value, "true");
    let interpolation = field_of(&clip.fields, "interpolation");
    assert_eq!(interpolation.value, "Step");
    assert_eq!(interpolation.choices, ["Step"]);
    let document = shot.document();
    assert!(
        document["tracks"][0]["clips"][0].get("interpolation").is_none(),
        "the runtime refuses any other mode, and a discrete clip may leave it out"
    );
    shot.refused("step", |session| {
        session.timeline_edit_field("clip.interpolation", "Linear")
    });
    shot.refused("true or false", |session| session.timeline_set_key_value(0, "2.5"));

    // Emptied, it can become something else.
    assert!(shot.session.timeline_remove_key(0).is_success());
    assert!(shot.session.timeline_add_key_at_playhead("0.5").is_success());
    let clip = shot.clip();
    assert!(!clip.discrete);
    let interpolation = field_of(&clip.fields, "interpolation");
    assert_eq!(interpolation.choices, ["Step", "Linear", "CubicSpline"]);
    shot.set("clip.interpolation", "CubicSpline");
    assert_eq!(
        shot.document()["tracks"][0]["clips"][0]["interpolation"].as_str(),
        Some("CubicSpline")
    );

    // Text and whole numbers are discrete too, and keep what the first key is.
    let clip = shot.add_clip("Game.Scene.LampModeTrack");
    assert!(clip.keys.is_empty());
    assert!(shot.session.timeline_add_key_at_playhead("3").is_success());
    assert!(shot.clip().discrete);
    shot.refused("whole number", |session| session.timeline_set_key_value(0, "off"));
    let clip = shot.add_clip("Game.Scene.LampLabelTrack");
    assert!(clip.keys.is_empty());
    assert!(shot.session.timeline_add_key_at_playhead("off").is_success());
    assert!(shot.clip().discrete);
}

#[test]
fn a_binding_names_a_slot_and_a_slot_goes_with_the_last_thing_naming_it() {
    let mut shot = Shot::new();
    shot.add_clip("Transform3DPosition");
    let track = shot.session.snapshot().timeline_selection.track;
    let first = field_of(&shot.view().tracks[0].fields, "binding").value.clone();
    assert_eq!(shot.slot_ids(), vec![first.clone()]);

    shot.set("track.binding", "Hero");
    assert_eq!(shot.slots(), [("Hero".to_owned(), "Entity".to_owned())]);
    shot.refused("must not be empty", |session| {
        session.timeline_edit_field("track.binding", "")
    });

    shot.add_clip("Transform3DScale");
    shot.set("track.binding", "Hero");
    assert_eq!(shot.slot_ids(), ["Hero"]);
    shot.set("track.binding", "Friend");
    assert_eq!(shot.slot_ids(), ["Hero", "Friend"], "the first track still names Hero");
    shot.session.select_timeline_track(&track);
    shot.set("track.binding", "Friend");
    assert_eq!(shot.slot_ids(), ["Friend"]);

    // A slot holds one kind.
    shot.add_clip("CameraCut");
    shot.refused("not a CameraRig slot", |session| {
        session.timeline_edit_field("clip.camera", "Friend")
    });
    shot.set("clip.camera", "Close");
    assert!(shot.slots().contains(&("Close".to_owned(), "CameraRig".to_owned())));
}

#[test]
fn a_field_takes_only_what_the_runtime_reads() {
    let mut shot = Shot::new();
    shot.add_clip("Transform3DPosition");
    shot.refused("nope", |session| session.timeline_edit_field("clip.nope", "1"));
    shot.refused("Sideways", |session| {
        session.timeline_edit_field("clip.post_extrapolation", "Sideways")
    });
    // A clip maps its time only, so the curve modes that change values are not
    // offered; no extrapolation is the key left out, not a name.
    for refused in ["LoopWithOffset", "Linear", "None", "Hold"] {
        shot.refused(refused, |session| {
            session.timeline_edit_field("clip.pre_extrapolation", refused)
        });
    }
    shot.refused("above 0", |session| session.timeline_edit_field("clip.duration", "0"));
    shot.refused("number", |session| session.timeline_edit_field("clip.start", "soon"));
    shot.refused("true or false", |session| {
        session.timeline_edit_field("track.muted", "maybe")
    });

    shot.set("clip.post_extrapolation", "Loop");
    assert_eq!(field_of(&shot.clip().fields, "post_extrapolation").value, "Loop");
    shot.set("clip.post_extrapolation", "");
    assert!(
        shot.document()["tracks"][0]["clips"][0]
            .get("post_extrapolation")
            .is_none()
    );
    assert_eq!(field_of(&shot.clip().fields, "post_extrapolation").value, "");
    assert_eq!(
        field_of(&shot.clip().fields, "post_extrapolation").choices,
        ["", "Clamp", "Loop", "PingPong"]
    );

    // Cycling walks the choices, and a method call has only a start.
    assert!(shot.session.timeline_cycle_field("track.muted").is_success());
    assert_eq!(shot.document()["tracks"][0]["muted"].as_bool(), Some(true));
    let call = shot.add_clip("MethodCall");
    let keys: Vec<&str> = call.fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(keys, ["start"]);
    let view = shot.view();
    let track_fields = &view.tracks.last().unwrap().fields;
    assert!(track_fields.iter().any(|field| field.key == "component"));
    assert!(track_fields.iter().any(|field| field.key == "method"));

    // A locked track takes nothing but its lock.
    shot.set("track.locked", "true");
    shot.refused("Unlock", |session| session.timeline_edit_field("track.name", "Other"));
    shot.set("track.locked", "false");
    shot.set("track.name", "Other");
}

#[test]
fn nested_and_control_clips_bind_the_slot_kind_the_runtime_validates() {
    let mut shot = Shot::new();
    shot.add_clip("NestedTimeline");
    assert_eq!(
        shot.slots().last().unwrap(),
        &("time-control".to_owned(), "TimeControl".to_owned())
    );

    shot.add_clip("Control");
    let binding = field_of(&shot.clip().fields, "binding").value.clone();
    assert_eq!(field_of(&shot.clip().fields, "mode").value, "EnableEntity");
    let kind_of = |shot: &Shot, id: &str| {
        let slots = shot.slots();
        slots.into_iter().find(|slot| slot.0 == id).map(|slot| slot.1)
    };
    assert_eq!(kind_of(&shot, &binding).as_deref(), Some("Entity"));

    // Each mode drives another kind of slot, so the clip moves to one. A slot
    // only this clip named goes with it, and the track still names its own.
    let mut held = binding.clone();
    for (mode, kind) in [
        ("DriveNestedTimeline", "TimeControl"),
        ("DriveTimeControl", "TimeControl"),
        ("SpawnPrefab", "Asset"),
        ("EnableEntity", "Entity"),
    ] {
        shot.set("clip.mode", mode);
        let clip_view = shot.clip();
        let binding_field = field_of(&clip_view.fields, "binding");
        let now = binding_field.value.clone();
        assert!(
            binding_field.choices.contains(&now),
            "{mode}: expected `{now}` in binding choices {:?}",
            binding_field.choices
        );
        assert_eq!(kind_of(&shot, &now).as_deref(), Some(kind), "{mode}");
        if now != held && held != binding {
            assert_eq!(kind_of(&shot, &held), None, "{held} is named by nothing now");
        }
        held = now;
    }
    assert_eq!(held, binding, "going round the modes comes back");
    assert_eq!(kind_of(&shot, &binding).as_deref(), Some("Entity"));
    let moved = shot.slot_ids();
    assert!(
        moved.iter().all(|id| !id.starts_with(&format!("{binding}-"))),
        "{moved:?}"
    );
    shot.refused("Nope", |session| session.timeline_edit_field("clip.mode", "Nope"));
}

#[test]
fn markers_carry_a_time_a_type_a_binding_and_a_payload() {
    let mut shot = Shot::new();
    shot.session.scrub_timeline(2.0);
    assert!(shot.session.timeline_add_marker_at_playhead().is_success());
    let marker = shot.view().markers[0].clone();
    assert_eq!(marker.time, 2.0);
    assert_eq!(marker.type_name, "Signal");
    shot.session.select_timeline_marker(&marker.id);

    shot.set("marker.time", "3.5");
    shot.set("marker.payload", "cue=door; take=2");
    shot.set("marker.binding", "Hero");
    let document = shot.document();
    let written = &document["markers"][0];
    assert_eq!(written["time"].as_float(), Some(3.5));
    assert_eq!(written["binding"].as_str(), Some("Hero"));
    let payload = written["payload"].as_inline_table().unwrap();
    assert_eq!(payload.get("cue").unwrap().as_str(), Some("door"));
    assert_eq!(payload.get("take").unwrap().as_str(), Some("2"));
    assert_eq!(shot.slot_ids(), ["Hero"]);
    let fields = shot.view().markers[0].fields.clone();
    assert_eq!(field_of(&fields, "payload").value, "cue=door; take=2");

    shot.refused("not key=value", |session| {
        session.timeline_edit_field("marker.payload", "cue")
    });
    shot.refused("must not be empty", |session| {
        session.timeline_edit_field("marker.type", "")
    });

    // An optional binding goes when it is cleared, and takes its slot with it.
    shot.set("marker.binding", "");
    assert!(shot.document()["markers"][0].get("binding").is_none());
    assert!(shot.slot_ids().is_empty());

    let before = shot.bytes();
    assert!(shot.session.timeline_remove_selected_marker().is_success());
    assert!(shot.view().markers.is_empty());
    assert!(shot.session.undo().is_success());
    assert_eq!(shot.bytes(), before);
}

#[test]
fn a_track_can_be_removed_and_takes_the_slots_only_it_named() {
    let mut shot = Shot::new();
    shot.add_clip("CameraCut");
    assert!(shot.slots().iter().any(|slot| slot.1 == "CameraRig"));
    assert!(shot.session.timeline_remove_selected_track().is_success());
    assert!(shot.view().tracks.is_empty());
    assert!(shot.slots().is_empty());
}

#[test]
fn field_target_requires_selected_marker_and_add_key_uses_clip_local_time() {
    let mut shot = Shot::new();
    shot.refused("Select what that field belongs to.", |session| {
        session.timeline_edit_field("marker.time", "1.0")
    });

    let clip = shot.add_clip("Transform3DPosition");
    assert!(shot.session.timeline_edit_field("clip.start", "2.0").is_success());
    assert!(shot.session.timeline_edit_field("clip.duration", "4.0").is_success());
    let track = clip.track_id;
    let id = clip.id;
    shot.session.select_timeline_clip(&track, &id);
    shot.session.scrub_timeline(3.5);
    assert!(shot.session.timeline_add_key_at_playhead("").is_success());
    assert!(
        shot.key_times().iter().any(|time| (*time - 1.5).abs() < 1e-4),
        "expected playhead 3.5 on clip starting at 2.0 to key local time 1.5, got {:?}",
        shot.key_times()
    );
}

#[test]
fn timeline_add_track_of_type_selects_only_registered_tracks() {
    let mut shot = Shot::new();
    let clip = shot.add_clip("Transform3DPosition");
    let before = shot.session.snapshot().timeline_selection;
    assert_eq!(before.track, clip.track_id);
    assert_eq!(before.clip, clip.id);

    let added = shot.session.timeline_add_track_of_type("Transform3DPosition");
    assert!(added.is_success(), "{added:?}");
    assert_eq!(shot.view().tracks.len(), 2);

    let after = shot.session.snapshot().timeline_selection;
    assert_eq!(after.track, before.track);
    assert_eq!(after.clip, before.clip);
}

#[test]
fn published_timeline_panel_rebuilds_snapshot_without_reading_disk() {
    let shot = Shot::new();
    let published = shot.session.publish_snapshot();
    assert!(published.timeline_panel.is_some());

    std::fs::remove_file(&shot.source).unwrap();
    let rebuilt = shot.session.snapshot_from_published_files();
    assert_eq!(rebuilt.timeline_panel, published.timeline_panel);
}
