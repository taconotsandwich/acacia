//! A room's and a portal's gizmos against their co-located Zone3D Inspector rows.

use super::*;

const ROOM: &str = "AudioRoom";
const PORTAL: &str = "AudioPortal";
const ZONE: &str = "Zone3D";
const TURNED: [f32; 4] = [
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
];

/// A sphere room, a box room and a portal, twice each: the gizmo works on the
/// first of a pair and the Inspector on the second.
fn world(session: &mut EditorSession) {
    for name in ["sphere", "typed sphere"] {
        place_with(
            session,
            name,
            [2.0, 1.0, 0.0],
            &[(ROOM, &[]), (ZONE, &[("Shape", "Sphere"), ("Radius", "4")])],
        );
    }
    for name in ["box", "typed box"] {
        place_with(
            session,
            name,
            [1.0, 0.0, 10.0],
            &[(ROOM, &[]), (ZONE, &[("Shape", "Box"), ("Size", "4 6 8")])],
        );
    }
    for name in ["portal", "typed portal"] {
        place_with(
            session,
            name,
            [-6.0, 0.0, 0.0],
            &[
                (PORTAL, &[("FrontRoom", "Hall"), ("Openness", "1")]),
                (ZONE, &[("Shape", "Sphere"), ("Radius", "1.5")]),
            ],
        );
    }
}

fn channels(row: &InspectorRow) -> Vec3 {
    [&row.value_x, &row.value_y, &row.value_z].map(|channel| channel.parse().unwrap())
}

fn close(a: Vec3, b: Vec3) -> bool {
    distance(a, b) < 1e-3
}

#[test]
fn a_sphere_rooms_gizmo_and_rows_give_the_same_bounds() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let twins = [editor.node("sphere"), editor.node("typed sphere")];
    let twins = [twins[0].as_str(), twins[1].as_str()];
    editor.select(twins[0]);
    assert!(draws_sphere(&editor.drawn(), [2.0, 1.0, 0.0], 4.0));

    let radius = editor.gesture_matches_typing(
        ZONE,
        "Radius",
        twins,
        along_z([6.0, 1.0, 0.0]),
        along_z([9.0, 1.0, 0.0]),
    );
    assert_eq!(radius.value.parse::<f32>().unwrap(), 7.0);

    // What the row holds, the gizmo draws.
    let lines = editor.drawn();
    assert!(draws_sphere(&lines, [2.0, 1.0, 0.0], 7.0));
    editor.type_value(ZONE, "Radius", "2");
    assert!(draws_sphere(&editor.drawn(), [2.0, 1.0, 0.0], 2.0));
    editor.undo();
    assert!(draws_sphere(&editor.drawn(), [2.0, 1.0, 0.0], 7.0));
    editor.stop();
}

#[test]
fn a_box_rooms_gizmo_and_rows_give_the_same_extents() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let twins = [editor.node("box"), editor.node("typed box")];
    let twins = [twins[0].as_str(), twins[1].as_str()];
    editor.select(twins[0]);
    let center = [1.0, 0.0, 10.0];
    assert!(draws_box(&editor.drawn(), center, [2.0, 3.0, 4.0]));

    let gestures = [
        (along_z([3.0, 0.0, 10.0]), along_z([7.0, 0.0, 10.0]), [12.0, 6.0, 8.0]),
        (along_z([1.0, 3.0, 10.0]), along_z([1.0, 5.0, 10.0]), [12.0, 10.0, 8.0]),
        (along_y([1.0, 0.0, 14.0]), along_y([1.0, 0.0, 11.0]), [12.0, 10.0, 2.0]),
    ];
    for (from, to, expected) in gestures {
        let row = editor.gesture_matches_typing(ZONE, "Size", twins, from, to);
        assert!(close(channels(&row), expected), "{row:?}");
    }
    assert!(draws_box(&editor.drawn(), center, [6.0, 5.0, 1.0]));

    // A drag stops at the least size the runtime takes.
    editor.gesture(along_y([1.0, 0.0, 11.0]), along_y([1.0, 0.0, 2.0]));
    let row = editor.row(ZONE, "Size");
    assert!(close(channels(&row), [12.0, 10.0, 0.01]), "{row:?}");
    editor.stop();
}

/// The node's pose is the Inspector's pose: a turned node turns its box and the
/// axes its handles drag along.
#[test]
fn a_turned_box_draws_and_drags_along_its_own_axes() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let room = editor.node("box");
    editor.select(&room);
    let center = [0.0, 0.0, 9.0];
    let turned = {
        let room = room.clone();
        editor.session(move |session| session.set_node_transform_3d(&room, center, TURNED, [1.0; 3]))
    };
    assert!(turned.is_success(), "{turned:?}");
    // The node's X turns to world -Z.
    assert!(draws_box(&editor.drawn(), center, [4.0, 3.0, 2.0]));

    editor.gesture(along_y([0.0, 0.0, 7.0]), along_y([0.0, 0.0, 4.0]));
    let row = editor.row(ZONE, "Size");
    assert!(close(channels(&row), [10.0, 6.0, 8.0]), "{row:?}");
    assert!(draws_box(&editor.drawn(), center, [4.0, 3.0, 5.0]));
    editor.stop();
}

#[test]
fn bounds_with_no_size_draw_what_the_runtime_reads() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(|session| {
        place_with(session, "blank", [0.0, 0.0, 0.0], &[(ROOM, &[]), (ZONE, &[])]);
    });
    editor.select(&editor.node("blank"));
    assert!(editor.drawn().is_empty(), "Global draws no bounds");
    editor.type_value(ZONE, "Shape", "Sphere");
    assert!(draws_sphere(&editor.drawn(), [0.0, 0.0, 0.0], 0.5));
    editor.type_value(ZONE, "Shape", "Box");
    assert!(draws_box(&editor.drawn(), [0.0, 0.0, 0.0], [0.5; 3]));
    editor.undo();
    assert!(draws_sphere(&editor.drawn(), [0.0, 0.0, 0.0], 0.5));
    editor.stop();
}

#[test]
fn a_portals_gizmo_and_rows_give_the_same_bounds_and_show_its_openness() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(world);
    let twins = [editor.node("portal"), editor.node("typed portal")];
    let twins = [twins[0].as_str(), twins[1].as_str()];
    let radius = editor.gesture_matches_typing(
        ZONE,
        "Radius",
        twins,
        along_z([-4.5, 0.0, 0.0]),
        along_z([-3.0, 0.0, 0.0]),
    );
    assert_eq!(radius.value.parse::<f32>().unwrap(), 3.0);

    let center = [-6.0, 0.0, 0.0];
    let brightness = |lines: &[Line]| lines[0].color[0];
    assert!(draws_sphere(&editor.drawn(), center, 3.0));
    let open = brightness(&editor.drawn());
    editor.type_value(PORTAL, "Openness", "0");
    let closed = brightness(&editor.drawn());
    assert!(closed < open, "{closed} against {open}");
    editor.undo();
    assert_eq!(brightness(&editor.drawn()), open);
    editor.stop();
}

#[test]
fn audio_bus_scope_provider_drives_zone_profile_reverb_send_picker_and_missing_target_diagnostic() {
    let dir = tempfile::tempdir().unwrap();
    let mixer_path = dir
        .path()
        .join(acacia_audio_session_editor::document::MIXER_SETTINGS_PATH);
    std::fs::create_dir_all(mixer_path.parent().unwrap()).unwrap();
    std::fs::write(
        &mixer_path,
        "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"ReverbHall\"\n",
    )
    .unwrap();

    crate::initialize_editor_registry();

    let (has_provider, choices) = acacia_zone_editor::name_scope::registered_choices(Some(dir.path()), "audio.bus");
    assert!(has_provider);
    assert!(choices.iter().any(|choice| choice.value == "ReverbHall"));
    assert!(choices.iter().any(|choice| choice.value == "Master"));

    let profile_path = dir.path().join("hall_send.acaciadata");
    std::fs::write(
        &profile_path,
        r#"type = "acacia.zone.zoneprofile"

[[overrides]]
type_name = "acacia.audio.ReverbSend"
fields = [{ name = "bus", overrides = true, value = "MissingHall" }]
"#,
    )
    .unwrap();

    let rows = acacia_zone_editor::profile::inspector::inspector_fields_with_providers(
        dir.path(),
        &profile_path,
        acacia_zone_editor::name_scope::registered_providers(),
    );
    let bus_row = rows
        .iter()
        .find(|row| row.field_key == "zone.value:acacia.audio.ReverbSend:bus")
        .unwrap_or_else(|| panic!("expected ReverbSend bus field row, got: {rows:?}"));
    assert_eq!(bus_row.editor_kind, "enum");
    assert!(bus_row.option_values.contains(&"ReverbHall".to_string()));
    assert!(
        rows.iter()
            .any(|row| { row.name.contains("[Diagnostic]") && row.value.contains("MissingHall") })
    );
}

#[test]
fn disabled_zone_on_room_stops_drawing_gizmo_and_scaled_room_preserves_node_scale() {
    let _turn = managed_session_turn();
    let editor = Spatial::open(|session| {
        let node = place_with(
            session,
            "scaled_room",
            [2.0, 0.0, 0.0],
            &[(ROOM, &[]), (ZONE, &[("Shape", "Box"), ("Size", "2 2 2")])],
        );
        assert!(
            session
                .set_node_transform_3d(&node, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [3.0, 2.0, 1.0])
                .is_success()
        );
    });
    let room_node = editor.node("scaled_room");
    editor.select(&room_node);
    // Authored Size [2,2,2] * scale [3,2,1] draws box of size [6,4,2] (half-extents [3,2,1]).
    assert!(draws_box(&editor.drawn(), [2.0, 0.0, 0.0], [3.0, 2.0, 1.0]));

    // Disabling Zone3D stops drawing bounds cleanly.
    let node_disable = room_node.clone();
    let disabled = editor.session(move |session| session.set_section_enabled_on_node(&node_disable, ZONE, false));
    assert!(disabled.is_success(), "{disabled:?}");
    assert!(editor.drawn().is_empty());
    let node_enable = room_node.clone();
    let enabled = editor.session(move |session| session.set_section_enabled_on_node(&node_enable, ZONE, true));
    assert!(enabled.is_success(), "{enabled:?}");
    assert!(draws_box(&editor.drawn(), [2.0, 0.0, 0.0], [3.0, 2.0, 1.0]));
    editor.stop();
}
