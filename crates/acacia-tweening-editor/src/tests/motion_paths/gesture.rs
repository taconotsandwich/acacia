use super::*;
use crate::motion_paths::{MotionKey, TweenMotionView};
use acacia_editor::session::AssetCreation;
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_tween::{TweenClip, TweenTarget};

struct Fixture {
    session: EditorSession,
    file: std::path::PathBuf,
    asset_id: String,
    _project: tempfile::TempDir,
}

/// A project whose tween moves a bound node's position to (1, 2, 3).
fn fixture() -> Fixture {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(project.path(), None).unwrap();
    assert!(session.new_world(None).is_success());
    let (_, node) = session.create_node_with_options(Some("Hero"), NewNodeParent::TopLevel, None, NodeDimension::D3);
    let node = node.unwrap();
    assert!(session.create_and_select_asset(AssetCreation::Tween).is_success());
    let snapshot = session.snapshot();
    let asset_id = snapshot.selected_asset_id.clone();
    let file = project
        .path()
        .join(&snapshot.assets.iter().find(|asset| asset.id == asset_id).unwrap().path);
    let clip = TweenClip::to(
        TweenTarget::<glam::Vec3>::named("position").unwrap(),
        glam::Vec3::new(1.0, 2.0, 3.0),
        1.0,
        Default::default(),
    )
    .unwrap();
    assert!(session.tween_insert_clip(&asset_id, 0, 0.0, &clip).is_success());
    let key = session
        .snapshot()
        .inspector_fields
        .iter()
        .find(|field| field.name == "Preview position: Node")
        .unwrap()
        .field_key
        .clone();
    let result = session.set_asset_field(&asset_id, &key, &node);
    assert!(result.is_success(), "{}", result.message);
    Fixture {
        session,
        file,
        asset_id,
        _project: project,
    }
}

fn motion(session: &EditorSession) -> TweenMotionView {
    session
        .snapshot()
        .extensions
        .get::<TweenMotionView>()
        .expect("an open tween publishes its motion view")
        .clone()
}

#[test]
fn the_open_tween_publishes_its_keys_and_bindings_and_a_rebuilt_snapshot_keeps_them() {
    let fixture = fixture();
    let view = motion(&fixture.session);
    assert_eq!(view.asset_id, fixture.asset_id);
    assert_eq!(
        view.revision,
        fixture.session.snapshot().timeline_panel.unwrap().revision
    );
    assert_eq!(view.bindings.len(), 1);
    assert_eq!(view.bindings[0].name, "position");
    assert_eq!(view.bindings[0].target.label(), "Local position 3D");
    let panel = fixture.session.snapshot().timeline_panel.unwrap();
    assert_eq!(
        view.keys,
        [MotionKey {
            binding: "position".into(),
            track: panel.tracks[0].id.clone(),
            clip: panel.clips[0].id.clone(),
            node: 1,
            value: vec![1.0, 2.0, 3.0],
        }]
    );
    let published = fixture.session.publish_snapshot();
    std::fs::remove_file(&fixture.file).unwrap();
    let rebuilt = fixture.session.snapshot_from_published_files();
    assert_eq!(rebuilt.extensions, published.extensions);
}

#[test]
fn selecting_a_key_selects_its_clip_in_the_timeline() {
    let mut fixture = fixture();
    let view = motion(&fixture.session);
    let key = view.keys[0].clone();
    assert_eq!(fixture.session.snapshot().timeline_selection.clip, "");
    apply(
        &mut fixture.session,
        &MotionGesture::SelectKey {
            revision: view.revision,
            track: key.track.clone(),
            clip: key.clip.clone(),
        }
        .to_json(),
    );
    let selection = fixture.session.snapshot().timeline_selection;
    assert_eq!((selection.track, selection.clip), (key.track, key.clip));
}

#[test]
fn a_gesture_made_on_a_changed_tween_fails_and_leaves_the_timeline_selection() {
    let mut fixture = fixture();
    let key = motion(&fixture.session).keys[0].clone();
    let before = fixture.session.snapshot().timeline_selection;
    let result = apply(
        &mut fixture.session,
        &MotionGesture::SelectKey {
            revision: "stale".into(),
            track: key.track,
            clip: key.clip,
        }
        .to_json(),
    );
    assert!(!result.is_success());
    assert_eq!(fixture.session.snapshot().timeline_selection, before);
    assert!(!apply(&mut fixture.session, &serde_json::json!({"gesture": "unknown"})).is_success());
}

#[test]
fn moving_a_key_edits_the_clip_through_the_tween_edit_path_and_undoes() {
    let mut fixture = fixture();
    let before = std::fs::read(&fixture.file).unwrap();
    let view = motion(&fixture.session);
    let result = apply(
        &mut fixture.session,
        &MotionGesture::MoveKey {
            revision: view.revision.clone(),
            asset_id: fixture.asset_id.clone(),
            node: view.keys[0].node,
            value: vec![4.0, 5.0, 6.0],
        }
        .to_json(),
    );
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(motion(&fixture.session).keys[0].value, [4.0, 5.0, 6.0]);
    assert_ne!(std::fs::read(&fixture.file).unwrap(), before);
    let undone = fixture.session.undo();
    assert!(undone.is_success(), "{}", undone.message);
    assert_eq!(motion(&fixture.session).keys[0].value, [1.0, 2.0, 3.0]);
    assert_eq!(std::fs::read(&fixture.file).unwrap(), before);
}

#[test]
fn a_key_holds_two_or_three_components() {
    let mut fixture = fixture();
    let view = motion(&fixture.session);
    let result = apply(
        &mut fixture.session,
        &MotionGesture::MoveKey {
            revision: view.revision,
            asset_id: fixture.asset_id.clone(),
            node: view.keys[0].node,
            value: vec![1.0],
        }
        .to_json(),
    );
    assert!(!result.is_success());
}

#[test]
fn gestures_round_trip_through_their_payload_and_reject_a_malformed_one() {
    let select = MotionGesture::SelectKey {
        revision: "r".into(),
        track: "Sequence#0".into(),
        clip: "Vector3#1".into(),
    };
    let moved = MotionGesture::MoveKey {
        revision: "r".into(),
        asset_id: "asset".into(),
        node: 7,
        value: vec![0.5, -2.0],
    };
    assert_eq!(MotionGesture::from_json(&select.to_json()), Some(select));
    assert_eq!(MotionGesture::from_json(&moved.to_json()), Some(moved));
    for payload in [
        serde_json::json!(null),
        serde_json::json!({"gesture": "select_key", "revision": "r", "track": "t"}),
        serde_json::json!({"gesture": "move_key", "revision": "r", "asset_id": "a", "node": -1, "value": [1.0]}),
        serde_json::json!({"gesture": "move_key", "revision": "r", "asset_id": "a", "node": 1, "value": ["x"]}),
        serde_json::json!({"gesture": "other"}),
    ] {
        assert_eq!(MotionGesture::from_json(&payload), None, "{payload}");
    }
}
