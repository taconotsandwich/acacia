//! One document both languages check. This writes it through the commands the
//! panel sends and compares it with the fixture, and `TimelineEditorDocumentTests`
//! on the managed side loads and validates that same fixture. A change to what
//! the editor writes fails here, and regenerating the fixture puts it in front
//! of the runtime's strict loader.

use super::*;
use crate::project::BUILTIN_TRACK_TYPES;

const FIXTURE: &str =
    include_str!("../../../../../dotnet/Acacia/Engine/Tests/Fixtures/timeline_every_track_type.acaciadata");

/// Generated ids replaced by their order, so the text is the same on every run.
fn numbered_ids(text: &str) -> String {
    let mut text = text.to_owned();
    for prefix in ["track-", "clip-", "marker-"] {
        let opening = format!("id = \"{prefix}");
        let mut number = 0;
        let mut from = 0;
        while let Some(found) = text[from..].find(&opening) {
            number += 1;
            let start = from + found + opening.len();
            let length = text[start..].find('"').unwrap();
            text.replace_range(start..start + length, &number.to_string());
            from = start;
        }
    }
    text
}

fn authored() -> String {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("shot");
    let (mut session, _) = EditorSession::create_project(&project, None).unwrap();
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success(), "{created:?}");
    let path = path.unwrap();
    let assets = session.snapshot().assets;
    let asset = assets.iter().find(|asset| asset.path == path).unwrap();
    assert!(session.select_asset(&asset.id).is_success());

    fn add_clip(session: &mut EditorSession, type_name: &str) {
        let added = session.timeline_add_track_of_type(type_name);
        assert!(added.is_success(), "{type_name}: {added:?}");
        let view = session.snapshot().timeline_panel.unwrap();
        let track = view.tracks.last().unwrap().id.clone();
        session.select_timeline_track(&track);
        let appended = session.timeline_append_clip();
        assert!(appended.is_success(), "{type_name}: {appended:?}");
        let view = session.snapshot().timeline_panel.unwrap();
        let clip = view.clips.iter().rfind(|clip| clip.track_id == track).unwrap();
        session.select_timeline_clip(&track, &clip.id);
    }
    fn set(session: &mut EditorSession, row: &str, value: &str) {
        let set = session.timeline_edit_field(row, value);
        assert!(set.is_success(), "{row} = {value}: {set:?}");
    }

    for type_name in BUILTIN_TRACK_TYPES {
        add_clip(&mut session, type_name);
        match *type_name {
            "AnimationOverride" => set(&mut session, "track.parameter", "Speed"),
            "MethodCall" => {
                set(&mut session, "track.component", "Door");
                set(&mut session, "track.method", "Open");
            }
            "Transform3DPosition" => {
                set(&mut session, "clip.speed", "2");
                set(&mut session, "clip.blend_in", "0.25");
                set(&mut session, "clip.blend_in_curve", "InOutSine");
                set(&mut session, "clip.post_extrapolation", "Clamp");
                session.scrub_timeline(0.25);
                let added = session.timeline_add_key_at_playhead("");
                assert!(added.is_success(), "{added:?}");
            }
            "Control" => set(&mut session, "clip.mode", "SpawnPrefab"),
            _ => {}
        }
    }

    // A property track, keyed, and another not keyed yet.
    add_clip(&mut session, "Acacia.Engine.Tests.LampIntensityTrack");
    let keyed = session.timeline_add_key_at_playhead("0.5");
    assert!(keyed.is_success(), "{keyed:?}");
    add_clip(&mut session, "Acacia.Engine.Tests.LampOffsetTrack");

    session.scrub_timeline(3.0);
    let marked = session.timeline_add_marker_at_playhead();
    assert!(marked.is_success(), "{marked:?}");
    let view = session.snapshot().timeline_panel.unwrap();
    session.select_timeline_marker(&view.markers[0].id);
    set(&mut session, "marker.payload", "cue=door");
    set(&mut session, "marker.binding", "Marked");

    numbered_ids(&std::fs::read_to_string(project.join(&path)).unwrap())
}

#[test]
fn every_track_type_writes_the_document_the_managed_tests_load() {
    let document = authored();
    if std::env::var("ACACIA_UPDATE_SERIALIZATION_FIXTURES").as_deref() == Ok("1") {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../dotnet/Acacia/Engine/Tests/Fixtures/timeline_every_track_type.acaciadata");
        std::fs::write(path, &document).unwrap();
        return;
    }
    assert_eq!(document, FIXTURE);
}
