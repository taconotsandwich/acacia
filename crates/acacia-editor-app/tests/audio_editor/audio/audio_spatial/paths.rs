//! The way from a selected source to a listener in a fixture scene: around a
//! portal while one is open, through a material's walls, and nowhere when
//! neither lets sound by.

use super::*;

const HALL: Vec3 = [0.0, 0.0, 0.0];
const YARD: Vec3 = [40.0, 0.0, 0.0];
/// Off the line between the rooms, so the way through it bends.
const DOOR: Vec3 = [20.0, 8.0, 0.0];
/// The door's point nearest the line between the rooms.
const CROSSING: Vec3 = [20.0, 7.0, 0.0];

const WALL_PATH: &str = "assets/audio/wall.acaciadata";
const WALL: &str = "type = \"acacia.audio.audiosurfacematerial\"\nname = \"wall\"\n\n[transmission]\nocclusion = 0.5\n";
const WALL_REFERENCE: &str = "project://assets/audio/wall.acaciadata";
const GONE_REFERENCE: &str = "project://assets/audio/gone.acaciadata";

/// A hall and a yard joined by an open door, a source in the hall and a
/// listener in the yard.
fn scene(session: &mut EditorSession) {
    for (name, at) in [("Hall", HALL), ("Yard", YARD)] {
        place_with(
            session,
            name,
            at,
            &[
                ("AudioRoom", &[("Name", name)]),
                ("Zone3D", &[("Shape", "Sphere"), ("Radius", "10")]),
            ],
        );
    }
    let door = &[
        ("Name", "door"),
        ("FrontRoom", "Hall"),
        ("BackRoom", "Yard"),
        ("Openness", "1"),
    ];
    place_with(
        session,
        "door",
        DOOR,
        &[
            ("AudioPortal", door),
            ("Zone3D", &[("Shape", "Sphere"), ("Radius", "1")]),
        ],
    );
    place(session, "voice", "AudioSource3D", HALL, &[]);
    place(session, "ear", "AudioListener3D", YARD, &[]);
}

/// The scene in a project that holds a wall material.
fn in_project() -> Spatial {
    Spatial::on_project(|root| std::fs::write(root.join(WALL_PATH), WALL).unwrap(), scene)
}

/// The line from `from` to `to`, if one is drawn.
fn line(lines: &[Line], from: Vec3, to: Vec3) -> Option<Line> {
    lines
        .iter()
        .find(|line| distance(line.from, from) < 1e-3 && distance(line.to, to) < 1e-3)
        .copied()
}

impl Spatial {
    fn set(&self, node: &str, component: &'static str, field: &'static str, value: &str) {
        let node = self.node(node);
        let value = value.to_owned();
        let set = self.session(move |session| session.set_node_component_field(&node, component, field, &value));
        assert!(set.is_success(), "{field}: {set:?}");
    }

    /// Put a node at `at`, which also selects it.
    fn move_to(&self, node: &str, at: Vec3) {
        let node = self.node(node);
        let done =
            self.session(move |session| session.set_node_transform_3d(&node, at, [0.0, 0.0, 0.0, 1.0], [1.0; 3]));
        assert!(done.is_success(), "{done:?}");
    }

    /// The straight line from the source to the listener and its color.
    fn straight_color(&self) -> [f32; 4] {
        line(&self.drawn(), HALL, YARD)
            .expect("a straight line from the source to the listener")
            .color
    }
}

#[test]
fn a_selected_source_shows_its_way_around_the_open_portal() {
    let _turn = managed_session_turn();
    let spatial = Spatial::open(scene);

    spatial.select(&spatial.node("voice"));
    let lines = spatial.drawn();
    let to_door = line(&lines, HALL, CROSSING).expect("source to crossing");
    let from_door = line(&lines, CROSSING, YARD).expect("crossing to listener");
    assert_eq!(to_door.color, from_door.color);
    assert!(
        line(&lines, HALL, YARD).is_none(),
        "the way bends, so no straight line: {lines:?}"
    );

    spatial.select(&spatial.node("door"));
    assert!(
        line(&spatial.drawn(), HALL, CROSSING).is_none(),
        "only a source has a way to show"
    );
    spatial.stop();
}

#[test]
fn the_way_follows_the_source_and_the_portal() {
    let _turn = managed_session_turn();
    let spatial = Spatial::open(scene);
    let voice = spatial.node("voice");
    spatial.select(&voice);
    let bent = spatial.drawn();
    let around = line(&bent, HALL, CROSSING).unwrap().color;

    // Moved next to the listener, the two share a room.
    spatial.move_to("voice", [39.0, 0.0, 0.0]);
    spatial.select(&voice);
    let lines = spatial.drawn();
    let beside = line(&lines, [39.0, 0.0, 0.0], YARD).expect("a line across the shared room");
    assert_ne!(beside.color, around);
    spatial.move_to("voice", HALL);

    // A door that moves moves the crossing.
    spatial.move_to("door", [20.0, 12.0, 0.0]);
    spatial.select(&voice);
    let lines = spatial.drawn();
    assert!(line(&lines, HALL, [20.0, 11.0, 0.0]).is_some(), "{lines:?}");

    spatial.move_to("door", DOOR);
    spatial.select(&voice);
    let lines = spatial.drawn();
    assert_eq!(line(&lines, HALL, CROSSING).unwrap().color, around);
    spatial.stop();
}

#[test]
fn a_closed_portal_leaves_the_walls_or_nothing() {
    let _turn = managed_session_turn();
    let spatial = in_project();
    spatial.select(&spatial.node("voice"));
    let around = line(&spatial.drawn(), HALL, CROSSING).unwrap().color;

    spatial.set("door", "AudioPortal", "Openness", "0");
    let blocked = spatial.straight_color();
    assert_ne!(blocked, around);

    spatial.set("Hall", "AudioRoom", "WallMaterial", WALL_REFERENCE);
    let through = spatial.straight_color();
    assert_ne!(through, blocked, "the material lets sound through");
    assert_ne!(through, around);

    spatial.set("Hall", "AudioRoom", "WallMaterial", GONE_REFERENCE);
    assert_eq!(
        spatial.straight_color(),
        blocked,
        "a material no asset answers is no wall"
    );

    spatial.set("door", "AudioPortal", "Openness", "1");
    assert_eq!(line(&spatial.drawn(), HALL, CROSSING).unwrap().color, around);
    spatial.stop();
}
