use super::*;
use crate::{AudioListener, ListenerState};

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(20.0, 0.0, 0.0);
const CELLAR: Vec3 = Vec3::new(40.0, 0.0, 0.0);
const OUTSIDE: Vec3 = Vec3::new(0.0, 100.0, 0.0);

fn sphere(center: Vec3) -> ReverbZoneBounds {
    ReverbZoneBounds::Sphere {
        center,
        radius: 5.0,
    }
}

fn room(name: &str, center: Vec3) -> AudioRoom {
    AudioRoom {
        name: name.into(),
        bounds: sphere(center),
        priority: 0,
        reverb_bus: None,
        reverb_level: 1.0,
        room_tone: None,
        room_tone_volume: 1.0,
        wall_material: None,
    }
}

fn portal(front: &str, back: Option<&str>, openness: f32) -> AudioPortal {
    AudioPortal {
        name: format!("{front} door"),
        bounds: sphere(Vec3::ZERO),
        front_room: Some(front.into()),
        back_room: back.map(Into::into),
        openness,
    }
}

fn graph(rooms: &[AudioRoom], portals: &[AudioPortal]) -> RoomGraph {
    let rooms: Vec<_> = rooms.iter().map(|room| (room, room.bounds)).collect();
    let portals: Vec<_> = portals
        .iter()
        .map(|portal| (portal, portal.bounds))
        .collect();
    RoomGraph::new(&rooms, &portals)
}

fn house() -> Vec<AudioRoom> {
    vec![
        room("Hall", HALL),
        room("Kitchen", KITCHEN),
        room("Cellar", CELLAR),
    ]
}

fn gain(graph: &RoomGraph, source: Vec3, listener: Vec3) -> f32 {
    graph.path(source, listener).expect("separate spaces").gain
}

#[test]
fn the_highest_priority_room_owns_a_shared_point() {
    let mut low = room("Low", HALL);
    low.priority = 1;
    let mut high = room("High", HALL);
    high.priority = 2;
    let graph = graph(&[low, high], &[]);
    assert_eq!(graph.room_at(HALL), Some("High"));
    assert_eq!(graph.room_index_at(HALL), Some(1));
    assert_eq!(graph.room_at(OUTSIDE), None);
    assert!(!graph.is_empty());
}

#[test]
fn equal_priority_rooms_order_by_name_whatever_the_scene_order() {
    let rooms = [room("Beta", HALL), room("Alpha", HALL)];
    assert_eq!(graph(&rooms, &[]).room_at(HALL), Some("Alpha"));
    let rooms = [room("Alpha", HALL), room("Beta", HALL)];
    assert_eq!(graph(&rooms, &[]).room_at(HALL), Some("Alpha"));
}

#[test]
fn volumes_sharing_a_name_are_one_room() {
    let graph = graph(&[room("Hall", HALL), room("Hall", KITCHEN)], &[]);
    assert_eq!(graph.path(HALL, KITCHEN), None);
    assert_eq!(graph.room_index_at(KITCHEN), Some(1));
}

#[test]
fn sharing_a_space_has_no_route() {
    let graph = graph(&house(), &[]);
    assert_eq!(graph.path(HALL, HALL + Vec3::X), None);
    assert_eq!(graph.path(OUTSIDE, OUTSIDE + Vec3::X), None);
}

#[test]
fn a_missing_portal_side_opens_outdoors() {
    let graph = graph(&house(), &[portal("Hall", None, 0.75)]);
    assert_eq!(gain(&graph, HALL, OUTSIDE), 0.75);
    assert_eq!(gain(&graph, OUTSIDE, HALL), 0.75);
    assert_eq!(gain(&graph, KITCHEN, OUTSIDE), 0.0);
}

#[test]
fn openness_multiplies_along_a_route_and_a_closed_portal_blocks_it() {
    let portals = [
        portal("Hall", Some("Kitchen"), 0.5),
        portal("Kitchen", Some("Cellar"), 0.5),
    ];
    let open = graph(&house(), &portals);
    assert_eq!(gain(&open, HALL, KITCHEN), 0.5);
    assert_eq!(gain(&open, HALL, CELLAR), 0.25);
    assert_eq!(gain(&open, CELLAR, HALL), 0.25);

    let closed = graph(&house(), &[portal("Hall", Some("Kitchen"), 0.0)]);
    assert_eq!(gain(&closed, HALL, KITCHEN), 0.0);
}

#[test]
fn the_loudest_of_two_routes_wins() {
    let portals = [
        portal("Hall", Some("Cellar"), 0.25),
        portal("Hall", Some("Kitchen"), 0.75),
        portal("Kitchen", Some("Cellar"), 0.5),
    ];
    assert_eq!(gain(&graph(&house(), &portals), HALL, CELLAR), 0.375);
}

#[test]
fn invalid_components_are_left_out_and_reported() {
    let mut bad = room("Bad", OUTSIDE);
    bad.reverb_level = -1.0;
    let graph = graph(
        &[room("Hall", HALL), bad],
        &[
            portal("Hall", Some("Nowhere"), 1.0),
            portal("Hall", None, 2.0),
        ],
    );
    assert_eq!(graph.room_at(OUTSIDE), None);
    assert_eq!(graph.room_at(HALL), Some("Hall"));
    assert_eq!(graph.issues().len(), 3, "{:?}", graph.issues());
    assert!(graph.issues()[1].contains("unknown room 'Nowhere'"));
}

#[test]
fn paths_cover_only_the_selected_listeners() {
    let graph = graph(&house(), &[portal("Hall", Some("Kitchen"), 0.5)]);
    let at = |position| AudioListener {
        state: ListenerState {
            position,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut listeners = ListenerSet::default();
    listeners.set(0, Some(at(KITCHEN))).unwrap();
    listeners.set(1, Some(at(KITCHEN))).unwrap();
    listeners.set(2, Some(at(HALL))).unwrap();

    let selection = ListenerSelection {
        mask: 0b101,
        ..Default::default()
    };
    let paths = graph.paths(HALL, &listeners, selection);
    assert_eq!(paths.0[0], Some(VoicePath { gain: 0.5 }));
    assert_eq!(paths.0[1], None, "listener one is masked out");
    assert_eq!(paths.0[2], None, "listener two shares the room");
}

#[test]
fn world_bounds_move_with_the_entity_and_keep_their_size() {
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let moved = world_bounds(
        ReverbZoneBounds::Sphere {
            center: Vec3::X,
            radius: 3.0,
        },
        Vec3::new(10.0, 0.0, 0.0),
        turn,
    );
    let ReverbZoneBounds::Sphere { center, radius } = moved else {
        panic!("a sphere stays a sphere");
    };
    assert!((center - Vec3::new(10.0, 1.0, 0.0)).length() < 1e-5);
    assert_eq!(radius, 3.0);

    let moved = world_bounds(
        ReverbZoneBounds::Box {
            center: Vec3::Y,
            half_extents: Vec3::ONE,
            rotation: turn,
        },
        Vec3::Z,
        turn,
    );
    let ReverbZoneBounds::Box {
        center,
        half_extents,
        rotation,
    } = moved
    else {
        panic!("a box stays a box");
    };
    assert!((center - Vec3::new(-1.0, 0.0, 1.0)).length() < 1e-5);
    assert_eq!(half_extents, Vec3::ONE);
    assert!(rotation.abs_diff_eq(turn * turn, 1e-5));
}
