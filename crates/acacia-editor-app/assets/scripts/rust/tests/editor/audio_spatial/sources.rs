//! A source's and a listener's gizmos against their Inspector rows.

use acacia_editor::state::NodeDimension;

use super::*;

const SOURCE: &str = "AudioSource3D";
const LISTENER: &str = "AudioListener3D";
const CENTER: Vec3 = [2.0, 0.0, 0.0];

/// Two sources alike at the same place, and a listener under a parent. The
/// gizmo works on the first source and the Inspector on the second.
fn world(session: &mut EditorSession) {
    for name in ["gizmo", "typed"] {
        // A new node goes under the selected one, as the last one now is.
        assert!(session.clear_selection().is_success());
        let (created, node) = session.create_node_with_preset(name, &[SOURCE], NodeDimension::D3);
        assert!(created.is_success(), "{created:?}");
        let node = node.unwrap();
        assert!(
            session
                .set_node_transform_3d(&node, CENTER, [0.0, 0.0, 0.0, 1.0], [1.0; 3])
                .is_success()
        );
        for (field, value) in [
            ("MinDistance", "1"),
            ("MaxDistance", "10"),
            ("ConeEnabled", "true"),
            ("ConeInnerAngle", "60"),
            ("ConeOuterAngle", "120"),
        ] {
            let set = session.set_node_component_field(&node, SOURCE, field, value);
            assert!(set.is_success(), "{field}: {set:?}");
        }
    }
    assert!(session.clear_selection().is_success());
    let (created, rig) = session.create_node_with_preset("rig", &[], NodeDimension::D3);
    assert!(created.is_success(), "{created:?}");
    assert!(
        session
            .set_node_transform_3d(
                &rig.unwrap(),
                [4.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [1.0; 3]
            )
            .is_success()
    );
    let (created, _) = session.create_node_with_preset("ears", &[LISTENER], NodeDimension::D3);
    assert!(created.is_success(), "{created:?}");
}

fn node_id(editor: &Spatial, name: &str) -> String {
    editor
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.name == name)
        .unwrap()
        .id
        .clone()
}

/// A gesture on the gizmo and the same value typed in the row give equal
/// components, and each is one undo step.
#[test]
fn a_source_gizmo_and_its_rows_give_the_same_values() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let gizmo = node_id(&editor, "gizmo");
    let typed = node_id(&editor, "typed");
    editor.select(&gizmo);
    assert!(draws_sphere(&editor.drawn(), CENTER, 10.0));
    assert!(draws_sphere(&editor.drawn(), CENTER, 1.0));

    // The cone reaches as far as the source does, once its gesture has run.
    let ring_at = |full_angle: f32| {
        let half = (full_angle / 2.0).to_radians();
        [2.0 + half.sin() * 15.0, 0.0, half.cos() * 15.0]
    };
    let gestures = [
        (
            "MaxDistance",
            along_z([12.0, 0.0, 0.0]),
            along_z([17.0, 0.0, 0.0]),
            15.0,
        ),
        (
            "MinDistance",
            along_z([3.0, 0.0, 0.0]),
            along_z([6.0, 0.0, 0.0]),
            4.0,
        ),
        (
            "ConeInnerAngle",
            along_y(ring_at(60.0)),
            along_y([3.0, 0.0, 1.0]),
            90.0,
        ),
        (
            "ConeOuterAngle",
            along_y(ring_at(120.0)),
            along_y([3.0, 0.0, -1.0]),
            270.0,
        ),
    ];
    for (field, from, to, expected) in gestures {
        editor.select(&gizmo);
        let before = editor.row(SOURCE, field).value;
        let stored_before = editor.stored(&gizmo, SOURCE);
        editor.pointer(WorldPointerPhase::Down, from);
        editor.pointer(WorldPointerPhase::Move, to);
        assert_eq!(
            editor.row(SOURCE, field).value,
            before,
            "{field}: a drag only previews until its release"
        );
        editor.pointer(WorldPointerPhase::Up, to);
        let value = editor.row(SOURCE, field).value;
        let parsed: f32 = value.parse().unwrap();
        assert!((parsed - expected).abs() < 1e-3, "{field}: {value}");

        editor.undo();
        assert_eq!(
            editor.stored(&gizmo, SOURCE),
            stored_before,
            "{field}: one undo restores the gesture"
        );
        editor.redo();
        assert_eq!(editor.row(SOURCE, field).value, value, "{field}: redo");

        editor.select(&typed);
        editor.type_value(SOURCE, field, &value);
        assert_eq!(editor.row(SOURCE, field).value, value, "{field}: typed row");
        assert_eq!(
            editor.stored(&typed, SOURCE),
            editor.stored(&gizmo, SOURCE),
            "{field}: the gizmo and the row store one value"
        );
    }

    // What the row holds, the gizmo draws.
    editor.select(&typed);
    let lines = editor.drawn();
    assert!(draws_sphere(&lines, CENTER, 15.0));
    assert!(draws_sphere(&lines, CENTER, 4.0));
    editor.type_value(SOURCE, "MaxDistance", "21");
    assert!(draws_sphere(&editor.drawn(), CENTER, 21.0));
    editor.undo();
    assert!(draws_sphere(&editor.drawn(), CENTER, 15.0));
    editor.stop();
}

#[test]
fn a_drag_past_a_bound_stops_there_and_leaves_the_other_field() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let gizmo = node_id(&editor, "gizmo");
    editor.select(&gizmo);
    editor.gesture(along_z([3.0, 0.0, 0.0]), along_z([40.0, 0.0, 0.0]));
    assert_eq!(
        editor
            .row(SOURCE, "MinDistance")
            .value
            .parse::<f32>()
            .unwrap(),
        10.0
    );
    assert_eq!(
        editor
            .row(SOURCE, "MaxDistance")
            .value
            .parse::<f32>()
            .unwrap(),
        10.0
    );
    editor.stop();
}

/// A listener's gizmo reads its pose, and its rows take edits that undo.
#[test]
fn a_listener_draws_its_axes_and_its_rows_undo() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let ears = node_id(&editor, "ears");
    editor.select(&ears);
    let turned = [
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
    ];
    let moved = {
        let ears = ears.clone();
        editor.session(move |session| {
            session.set_node_transform_3d(&ears, [1.0, 0.0, 0.0], turned, [1.0; 3])
        })
    };
    assert!(moved.is_success(), "{moved:?}");
    let lines = editor.drawn();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        distance(lines[0].from, [5.0, 0.0, 0.0]) < 1e-3,
        "from: {lines:?}"
    );
    assert!(
        distance(lines[0].to, [6.0, 0.0, 0.0]) < 1e-3,
        "forward: {lines:?}"
    );
    assert!(
        distance(lines[1].to, [5.0, 1.0, 0.0]) < 1e-3,
        "up: {lines:?}"
    );

    let before = editor.row(LISTENER, "Weight").value;
    editor.type_value(LISTENER, "Weight", "0.25");
    assert_eq!(
        editor.row(LISTENER, "Weight").value.parse::<f32>().unwrap(),
        0.25
    );
    editor.undo();
    assert_eq!(editor.row(LISTENER, "Weight").value, before);
    editor.stop();
}
