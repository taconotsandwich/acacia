use super::*;
use crate::AudioListener;
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
use glam::Quat;

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(20.0, 0.0, 0.0);
const CELLAR: Vec3 = Vec3::new(40.0, 0.0, 0.0);
const OUTSIDE: Vec3 = Vec3::new(0.0, 100.0, 0.0);

fn sphere(center: Vec3) -> ZoneGeometry3D {
    ZoneGeometry3D::prepare(&ZoneShape3D::Sphere { radius: 5.0 }, center, Quat::IDENTITY, Vec3::ONE).unwrap()
}

fn room(name: &str, priority: i32, center: Vec3) -> (AudioRoom, i32, ZoneGeometry3D) {
    (
        AudioRoom::default()
            .with_name(name)
            .unwrap()
            .with_room_tone(None)
            .unwrap()
            .with_room_tone_volume(1.0)
            .unwrap(),
        priority,
        sphere(center),
    )
}

fn portal(front: &str, back: Option<&str>, openness: f32) -> (AudioPortal, ZoneGeometry3D) {
    (
        AudioPortal::default()
            .with_name(format!("{front} door"))
            .unwrap()
            .with_front_room(Some(front.into()))
            .unwrap()
            .with_back_room(back.map(Into::into))
            .unwrap()
            .with_openness(openness)
            .unwrap(),
        sphere(Vec3::ZERO),
    )
}

fn graph(rooms: &[(AudioRoom, i32, ZoneGeometry3D)], portals: &[(AudioPortal, ZoneGeometry3D)]) -> RoomGraph3D {
    let room_refs: Vec<_> = rooms
        .iter()
        .map(|(room, priority, geom)| (room, *priority, geom))
        .collect();
    let portal_refs: Vec<_> = portals.iter().map(|(portal, geom)| (portal, geom)).collect();
    RoomGraph3D::new(&room_refs, &portal_refs)
}

fn house() -> Vec<(AudioRoom, i32, ZoneGeometry3D)> {
    vec![
        room("Hall", 0, HALL),
        room("Kitchen", 0, KITCHEN),
        room("Cellar", 0, CELLAR),
    ]
}

fn path(graph: &RoomGraph3D, source: Vec3, listener: Vec3) -> Option<VoicePath> {
    graph.path(source, listener, &AudioDiffractionSettings::default())
}

fn gain(graph: &RoomGraph3D, source: Vec3, listener: Vec3) -> f32 {
    path(graph, source, listener).expect("separate spaces").gain
}

#[test]
fn the_highest_priority_room_owns_a_shared_point() {
    let rooms = [room("Low", 1, HALL), room("High", 2, HALL)];
    let graph = graph(&rooms, &[]);
    assert_eq!(graph.room_at(HALL), Some("High"));
    assert_eq!(graph.room_index_at(HALL), Some(1));
    assert_eq!(graph.room_priority_at(HALL), Some(("High", 2)));
    assert_eq!(graph.room_at(OUTSIDE), None);
    assert_eq!(graph.room_priority_at(OUTSIDE), None);
    assert!(!graph.is_empty());
}

#[test]
fn equal_priority_rooms_order_by_name_whatever_the_scene_order() {
    let rooms = [room("Beta", 0, HALL), room("Alpha", 0, HALL)];
    assert_eq!(graph(&rooms, &[]).room_at(HALL), Some("Alpha"));
    let rooms = [room("Alpha", 0, HALL), room("Beta", 0, HALL)];
    assert_eq!(graph(&rooms, &[]).room_at(HALL), Some("Alpha"));
}

#[test]
fn volumes_sharing_a_name_are_one_room() {
    let graph = graph(&[room("Hall", 0, HALL), room("Hall", 0, KITCHEN)], &[]);
    assert_eq!(path(&graph, HALL, KITCHEN), None);
    assert_eq!(graph.room_index_at(KITCHEN), Some(1));
}

#[test]
fn sharing_a_space_has_no_route() {
    let graph = graph(&house(), &[]);
    assert_eq!(path(&graph, HALL, HALL + Vec3::X), None);
    assert_eq!(path(&graph, OUTSIDE, OUTSIDE + Vec3::X), None);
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
fn invalid_components_are_left_out_and_reported() {
    let mut bad = room("Bad", 0, OUTSIDE);
    bad.0 = serde_json::from_str(r#"{"name":"Bad","room_tone_volume":-1.0}"#).unwrap();
    let mut too_open = portal("Hall", None, 1.0);
    too_open.0 = serde_json::from_str(r#"{"name":"Wide","front_room":"Hall","openness":2.0}"#).unwrap();
    let global = (
        AudioRoom::default()
            .with_name("Everywhere")
            .unwrap()
            .with_room_tone(None)
            .unwrap()
            .with_room_tone_volume(1.0)
            .unwrap(),
        0,
        ZoneGeometry3D::prepare(&ZoneShape3D::Global, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE).unwrap(),
    );
    let non_portal = (
        AudioPortal::default()
            .with_name("CapsuleDoor")
            .unwrap()
            .with_front_room(Some("Hall".into()))
            .unwrap()
            .with_back_room(None)
            .unwrap()
            .with_openness(1.0)
            .unwrap(),
        ZoneGeometry3D::prepare(
            &ZoneShape3D::Capsule {
                radius: 1.0,
                half_height: 1.0,
            },
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ONE,
        )
        .unwrap(),
    );
    let graph = graph(
        &[room("Hall", 0, HALL), bad, global],
        &[portal("Hall", Some("Nowhere"), 1.0), too_open, non_portal],
    );
    assert_eq!(graph.room_at(OUTSIDE), None);
    assert_eq!(graph.room_at(HALL), Some("Hall"));
    assert_eq!(graph.issues().len(), 5, "{:?}", graph.issues());
    assert!(
        graph
            .issues()
            .iter()
            .any(|issue| issue.contains("unknown room 'Nowhere'"))
    );
}

#[test]
fn paths_cover_only_the_selected_listeners() {
    let graph = graph(&house(), &[portal("Hall", Some("Kitchen"), 0.5)]);
    let at = |position| AudioListener {
        position,
        ..Default::default()
    };
    let mut listeners = ListenerSet::default();
    listeners.set(0, Some(at(KITCHEN))).unwrap();
    listeners.set(1, Some(at(KITCHEN))).unwrap();
    listeners.set(2, Some(at(HALL))).unwrap();

    let selection = AudioListenerSelection {
        mask: 0b101,
        ..Default::default()
    };
    let paths = graph.paths(HALL, &listeners, selection, &AudioDiffractionSettings::default());
    assert_eq!(paths.0[0].map(|path| path.gain), Some(0.5));
    assert_eq!(paths.0[1], None, "listener one is masked out");
    assert_eq!(paths.0[2], None, "listener two shares the room");
}

#[cfg(feature = "dimension-2d")]
#[test]
fn rooms_2d_graph_routes_using_2d_geometry_without_z_extrusion() {
    use acacia_zone::{ZoneGeometry2D, ZoneShape2D};
    let circle = |at: Vec2| ZoneGeometry2D::prepare(&ZoneShape2D::Circle { radius: 4.0 }, at, 0.0, Vec2::ONE).unwrap();
    let hall = (AudioRoom::default().with_name("Hall").unwrap(), 0, circle(Vec2::ZERO));
    let yard = (
        AudioRoom::default().with_name("Yard").unwrap(),
        0,
        circle(Vec2::new(20.0, 0.0)),
    );
    let door = (
        AudioPortal::default()
            .with_name("Door")
            .unwrap()
            .with_front_room(Some("Hall".into()))
            .unwrap()
            .with_back_room(Some("Yard".into()))
            .unwrap()
            .with_openness(0.5)
            .unwrap(),
        ZoneGeometry2D::prepare(
            &ZoneShape2D::Circle { radius: 1.0 },
            Vec2::new(10.0, 0.0),
            0.0,
            Vec2::ONE,
        )
        .unwrap(),
    );
    let graph = RoomGraph2D::new(
        &[(&hall.0, hall.1, &hall.2), (&yard.0, yard.1, &yard.2)],
        &[(&door.0, &door.1)],
    );
    assert_eq!(graph.room_at(Vec2::ZERO), Some("Hall"));
    let path = graph
        .path(Vec2::ZERO, Vec2::new(20.0, 0.0), &AudioDiffractionSettings::default())
        .unwrap();
    assert_eq!(path.gain, 0.5);
    assert_eq!(path.offset.z, 0.0);
}
