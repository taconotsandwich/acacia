use acacia_audio::OcclusionParams;
use acacia_editor_rs::PropertyValue;
use glam::Vec3;

use super::{at, double, fields};
use crate::spatial::{
    fields::Fields,
    geometry::{Pose, Segment},
    paths::Placed,
    room::{PORTAL, ROOM, ZONE_3D},
    scene::Attached,
    source::{LISTENER, SOURCE},
};

const HALL: Vec3 = Vec3::ZERO;
const YARD: Vec3 = Vec3::new(40.0, 0.0, 0.0);
/// Off the line between the rooms, so a way through it bends.
const DOOR: Vec3 = Vec3::new(20.0, 8.0, 0.0);
const DOOR_RADIUS: f64 = 1.0;
const CROSSING: Vec3 = Vec3::new(20.0, 7.0, 0.0);

fn text(value: &str) -> PropertyValue {
    PropertyValue::string(value)
}

fn shape(name: &str) -> PropertyValue {
    PropertyValue::enum_value(name, None)
}

fn attached(component: &str, fields: Fields) -> Attached {
    Attached {
        component: component.to_owned(),
        fields,
    }
}

fn add_room(placed: &mut Placed, name: &str, wall_material: &str, pose: Pose) {
    placed.add_node(
        &[
            attached(
                ROOM,
                fields([("Name", text(name)), ("WallMaterial", text(wall_material))]),
            ),
            attached(ZONE_3D, fields([("Shape", shape("Sphere")), ("Radius", double(10.0))])),
        ],
        pose,
    );
}

fn add_door(placed: &mut Placed, openness: f64, pose: Pose) {
    placed.add_node(
        &[
            attached(
                PORTAL,
                fields([
                    ("Name", text("door")),
                    ("FrontRoom", text("Hall")),
                    ("BackRoom", text("Yard")),
                    ("Openness", double(openness)),
                ]),
            ),
            attached(
                ZONE_3D,
                fields([("Shape", shape("Sphere")), ("Radius", double(DOOR_RADIUS))]),
            ),
        ],
        pose,
    );
}

/// A hall and a yard with a door between them that is `openness` open, and a
/// listener in the yard.
fn scene(hall_walls: &str, openness: f64) -> Placed {
    let mut placed = Placed::default();
    add_room(&mut placed, "Hall", hall_walls, at(HALL));
    add_room(&mut placed, "Yard", "", at(YARD));
    add_door(&mut placed, openness, at(DOOR));
    placed.add_node(&[attached(LISTENER, Fields::default())], at(YARD));
    placed
}

fn ends(segments: &[Segment]) -> Vec<(Vec3, Vec3)> {
    segments.iter().map(|line| (line.from, line.to)).collect()
}

fn no_material(_: &str) -> Option<OcclusionParams> {
    None
}

/// Walls that let half through.
fn thin(_: &str) -> Option<OcclusionParams> {
    Some(OcclusionParams {
        occlusion: 0.5,
        obstruction: 0.0,
    })
}

#[test]
fn an_open_portal_bends_the_way_at_its_crossing() {
    let ways = scene("", 1.0).ways(HALL, no_material);
    let [to_door, from_door] = ends(&ways)[..] else {
        panic!("two legs: {ways:?}");
    };
    assert_eq!(to_door.0, HALL);
    assert!(to_door.1.distance(CROSSING) < 1e-3, "{to_door:?}");
    assert_eq!(from_door.0, to_door.1, "the legs meet");
    assert_eq!(from_door.1, YARD);
    assert_eq!(ways[0].color, ways[1].color);
}

#[test]
fn a_closed_portal_is_a_blocked_line_until_a_wall_lets_sound_through() {
    let blocked = scene("project://assets/audio/wall.acaciadata", 0.0).ways(HALL, no_material);
    assert_eq!(ends(&blocked), [(HALL, YARD)]);

    let through = scene("project://assets/audio/wall.acaciadata", 0.0).ways(HALL, thin);
    assert_eq!(ends(&through), [(HALL, YARD)]);
    assert_ne!(through[0].color, blocked[0].color);
}

#[test]
fn a_wall_louder_than_a_nearly_closed_portal_takes_the_way() {
    let walls = "project://assets/audio/wall.acaciadata";
    let way = scene(walls, 0.01).ways(HALL, thin);
    assert_eq!(ends(&way), [(HALL, YARD)], "straight, through the wall");

    let closed = scene(walls, 0.0).ways(HALL, thin);
    assert_eq!(way[0].color, closed[0].color);
}

#[test]
fn a_straight_route_through_a_portal_is_still_the_portals_way() {
    let mut placed = Placed::default();
    add_room(&mut placed, "Hall", "", at(HALL));
    add_room(&mut placed, "Yard", "", at(YARD));
    add_door(&mut placed, 1.0, at(Vec3::new(20.0, 0.0, 0.0)));
    placed.add_node(&[attached(LISTENER, Fields::default())], at(YARD));
    let way = placed.ways(HALL, no_material);
    assert_eq!(way.len(), 2, "one leg each side of the crossing: {way:?}");

    let bent = scene("", 1.0).ways(HALL, no_material);
    assert_eq!(way[0].color, bent[0].color);
}

#[test]
fn a_shared_space_goes_straight() {
    let mut placed = scene("", 1.0);
    placed.add_node(&[attached(LISTENER, Fields::default())], at(HALL));
    let ways = placed.ways(HALL + Vec3::X, no_material);
    let beside = ways.last().unwrap();
    assert_eq!((beside.from, beside.to), (HALL + Vec3::X, HALL));
    assert_eq!(ways.len(), 3, "the yard's listener keeps its two legs");
}

#[test]
fn every_listener_gets_its_way_and_with_none_nothing_is_drawn() {
    assert!(Placed::default().ways(HALL, no_material).is_empty());

    let mut placed = scene("", 1.0);
    placed.add_node(&[attached(LISTENER, Fields::default())], at(YARD + Vec3::Y));
    assert_eq!(placed.ways(HALL, no_material).len(), 4);
}

#[test]
fn a_room_with_default_sphere_zone_uses_the_zone_default_radius() {
    let mut placed = Placed::default();
    placed.add_node(
        &[
            attached(ROOM, fields([("Name", text("Hall"))])),
            attached(ZONE_3D, fields([("Shape", shape("Sphere"))])),
        ],
        at(HALL),
    );
    placed.add_node(&[attached(LISTENER, Fields::default())], at(Vec3::X * 0.4));
    placed.add_node(&[attached(LISTENER, Fields::default())], at(Vec3::X * 0.6));
    let ways = placed.ways(HALL, no_material);
    assert_eq!(ends(&ways), [(HALL, Vec3::X * 0.4), (HALL, Vec3::X * 0.6)]);
    assert_ne!(
        ways[0].color, ways[1].color,
        "inside the 0.5 default sphere radius, and outside it"
    );
}

#[test]
fn a_component_the_graph_does_not_read_adds_nothing() {
    let mut placed = Placed::default();
    placed.add_node(&[attached(SOURCE, Fields::default())], at(YARD));
    assert!(placed.ways(HALL, no_material).is_empty());
}
