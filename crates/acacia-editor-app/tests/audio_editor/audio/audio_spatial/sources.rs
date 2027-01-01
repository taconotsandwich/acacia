//! A source's handles and a listener's gizmos against their Inspector rows.

use std::f32::consts::FRAC_PI_2;

use super::*;

const SOURCE: &str = "AudioSource3D";
const LISTENER: &str = "AudioListener3D";
const CENTER: Vec3 = [2.0, 0.0, 0.0];

/// Whether the tool declared a handle at `at`.
fn has_handle(handles: &[ToolHandle], at: Vec3) -> bool {
    handles.iter().any(|handle| match handle.spec {
        ToolHandleKind::AxisSlider { position, .. } | ToolHandleKind::FreeMove3D { position, .. } => {
            distance(position, at) < 1e-3
        }
        _ => false,
    })
}

/// Two sources alike at the same place, and a listener under a parent. The
/// gizmo works on the first source and the Inspector on the second.
fn world(session: &mut EditorSession) {
    for name in ["gizmo", "typed"] {
        place(
            session,
            name,
            SOURCE,
            CENTER,
            &[
                ("MinDistance", "1"),
                ("MaxDistance", "10"),
                ("ConeEnabled", "true"),
                ("ConeInnerAngle", "1"),
                ("ConeOuterAngle", "2"),
            ],
        );
    }
    assert!(session.clear_selection().is_success());
    let (created, rig) = session.create_node_with_preset("rig", &[], NodeDimension::D3);
    assert!(created.is_success(), "{created:?}");
    assert!(
        session
            .set_node_transform_3d(&rig.unwrap(), [4.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3])
            .is_success()
    );
    let (created, _) = session.create_node_with_preset("ears", &[LISTENER], NodeDimension::D3);
    assert!(created.is_success(), "{created:?}");
}

/// A gesture on the gizmo and the same value typed in the row give equal
/// components, and each is one undo step.
#[test]
fn a_source_gizmo_and_its_rows_give_the_same_values() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let gizmo = editor.node("gizmo");
    let typed = editor.node("typed");
    editor.select(&gizmo);
    // The tool declares the distance handles along the source's X; the World
    // View guide draws the ranges themselves.
    let lines = editor.drawn();
    let handles = editor.handles();
    assert!(has_handle(&handles, [12.0, 0.0, 0.0]));
    assert!(has_handle(&handles, [3.0, 0.0, 0.0]));
    assert!(!draws_sphere(&lines, CENTER, 10.0), "the guide draws the range");

    // The cone reaches as far as the source does, once its gesture has run.
    let ring_at = |full_angle: f32| {
        let half = full_angle / 2.0;
        [2.0 + half.sin() * 15.0, 0.0, half.cos() * 15.0]
    };
    let gestures = [
        (
            "MaxDistance",
            along_z([12.0, 0.0, 0.0]),
            along_z([17.0, 0.0, 0.0]),
            15.0,
        ),
        ("MinDistance", along_z([3.0, 0.0, 0.0]), along_z([6.0, 0.0, 0.0]), 4.0),
        (
            "ConeInnerAngle",
            along_y(ring_at(1.0)),
            along_y([3.0, 0.0, 1.0]),
            FRAC_PI_2,
        ),
        (
            "ConeOuterAngle",
            along_y(ring_at(2.0)),
            along_y([3.0, 0.0, -1.0]),
            3.0 * FRAC_PI_2,
        ),
    ];
    for (field, from, to, expected) in gestures {
        let row = editor.gesture_matches_typing(SOURCE, field, [&gizmo, &typed], from, to);
        let parsed: f32 = row.value.parse().unwrap();
        assert!((parsed - expected).abs() < 1e-3, "{field}: {}", row.value);
    }

    // What the row holds, the handles sit at.
    editor.select(&typed);
    let handles = editor.handles();
    assert!(has_handle(&handles, [17.0, 0.0, 0.0]));
    assert!(has_handle(&handles, [6.0, 0.0, 0.0]));
    editor.type_value(SOURCE, "MaxDistance", "21");
    assert!(has_handle(&editor.handles(), [23.0, 0.0, 0.0]));
    editor.undo();
    assert!(has_handle(&editor.handles(), [17.0, 0.0, 0.0]));
    editor.stop();
}

#[test]
fn a_drag_past_a_bound_stops_there_and_leaves_the_other_field() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let gizmo = editor.node("gizmo");
    editor.select(&gizmo);
    editor.gesture(along_z([3.0, 0.0, 0.0]), along_z([40.0, 0.0, 0.0]));
    assert_eq!(editor.row(SOURCE, "MinDistance").value.parse::<f32>().unwrap(), 10.0);
    assert_eq!(editor.row(SOURCE, "MaxDistance").value.parse::<f32>().unwrap(), 10.0);
    editor.stop();
}

/// A listener's gizmo reads its pose, and its rows take edits that undo.
#[test]
fn a_listener_draws_its_axes_and_its_rows_undo() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let ears = editor.node("ears");
    editor.select(&ears);
    let turned = [
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
    ];
    let moved = {
        let ears = ears.clone();
        editor.session(move |session| session.set_node_transform_3d(&ears, [1.0, 0.0, 0.0], turned, [1.0; 3]))
    };
    assert!(moved.is_success(), "{moved:?}");
    let lines = editor.drawn();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(distance(lines[0].from, [5.0, 0.0, 0.0]) < 1e-3, "from: {lines:?}");
    assert!(distance(lines[0].to, [6.0, 0.0, 0.0]) < 1e-3, "forward: {lines:?}");
    assert!(distance(lines[1].to, [5.0, 1.0, 0.0]) < 1e-3, "up: {lines:?}");

    let before = editor.row(LISTENER, "Weight").value;
    editor.type_value(LISTENER, "Weight", "0.25");
    assert_eq!(editor.row(LISTENER, "Weight").value.parse::<f32>().unwrap(), 0.25);
    editor.undo();
    assert_eq!(editor.row(LISTENER, "Weight").value, before);
    editor.stop();
}
