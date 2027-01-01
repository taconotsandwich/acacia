use super::*;
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
use glam::Quat;

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(20.0, 0.0, 0.0);
const OUTSIDE: Vec3 = Vec3::new(0.0, 100.0, 0.0);
const PLASTER: AudioOcclusion = AudioOcclusion {
    occlusion: 0.5,
    obstruction: 0.0,
};
const BRICK: AudioOcclusion = AudioOcclusion {
    occlusion: 0.75,
    obstruction: 0.5,
};

fn sphere(center: Vec3, radius: f32) -> ZoneGeometry3D {
    ZoneGeometry3D::prepare(&ZoneShape3D::Sphere { radius }, center, Quat::IDENTITY, Vec3::ONE).unwrap()
}

fn room(name: &str, priority: i32, center: Vec3, wall: Option<&str>) -> (AudioRoom, i32, ZoneGeometry3D) {
    (
        AudioRoom::default()
            .with_name(name)
            .unwrap()
            .with_room_tone(None)
            .unwrap()
            .with_room_tone_volume(1.0)
            .unwrap()
            .with_wall_material(wall.map(str::to_string))
            .unwrap(),
        priority,
        sphere(center, 5.0),
    )
}

fn door(openness: f32) -> (AudioPortal, ZoneGeometry3D) {
    (
        AudioPortal::default()
            .with_name("Door")
            .unwrap()
            .with_front_room(Some("Hall".into()))
            .unwrap()
            .with_back_room(Some("Kitchen".into()))
            .unwrap()
            .with_openness(openness)
            .unwrap(),
        sphere(Vec3::new(10.0, 0.0, 0.0), 1.0),
    )
}

fn transmission(reference: &str) -> Option<AudioOcclusion> {
    match reference {
        "plaster" => Some(PLASTER),
        "brick" => Some(BRICK),
        _ => None,
    }
}

fn graph(rooms: &[(AudioRoom, i32, ZoneGeometry3D)], portals: &[(AudioPortal, ZoneGeometry3D)]) -> RoomGraph3D {
    let room_refs: Vec<_> = rooms
        .iter()
        .map(|(room, priority, geom)| (room, *priority, geom))
        .collect();
    let portal_refs: Vec<_> = portals.iter().map(|(portal, geom)| (portal, geom)).collect();
    let mut graph = RoomGraph3D::new(&room_refs, &portal_refs);
    graph.resolve_walls(&room_refs, transmission);
    graph
}

fn path(graph: &RoomGraph3D, source: Vec3, listener: Vec3) -> VoicePath {
    graph
        .path(source, listener, &AudioDiffractionSettings::default())
        .expect("different spaces")
}

fn walled(hall: Option<&str>, kitchen: Option<&str>) -> Vec<(AudioRoom, i32, ZoneGeometry3D)> {
    vec![room("Hall", 0, HALL, hall), room("Kitchen", 0, KITCHEN, kitchen)]
}

#[test]
fn walls_of_both_rooms_accumulate() {
    let graph = graph(&walled(Some("plaster"), Some("brick")), &[]);
    assert_eq!(
        path(&graph, HALL, KITCHEN),
        VoicePath {
            gain: 1.0,
            offset: Vec3::ZERO,
            occlusion: accumulate(PLASTER, BRICK),
        }
    );
}

#[test]
fn one_wall_counts_alone_from_either_side() {
    let graph = graph(&walled(Some("brick"), None), &[]);
    assert_eq!(path(&graph, HALL, KITCHEN).occlusion, BRICK);
    assert_eq!(path(&graph, KITCHEN, HALL).occlusion, BRICK);
    assert_eq!(path(&graph, HALL, KITCHEN).gain, 1.0);
}

#[test]
fn outdoors_has_no_wall_of_its_own() {
    let graph = graph(&walled(Some("brick"), None), &[]);
    let outward = path(&graph, HALL, OUTSIDE);
    assert_eq!(outward.occlusion, BRICK);
    assert_eq!(outward.gain, 1.0);
    let silent = path(&graph, KITCHEN, OUTSIDE);
    assert_eq!(silent, VoicePath::default());
}

#[test]
fn rooms_with_no_resolved_material_stay_opaque() {
    for rooms in [walled(None, None), walled(Some("unknown"), None)] {
        let graph = graph(&rooms, &[]);
        assert_eq!(path(&graph, HALL, KITCHEN), VoicePath::default());
    }
}

#[test]
fn the_same_room_has_no_path_whatever_its_walls() {
    let graph = graph(&walled(Some("brick"), Some("brick")), &[]);
    let inside = HALL + Vec3::X;
    let settings = AudioDiffractionSettings::default();
    assert_eq!(graph.path(HALL, inside, &settings), None);
}

#[test]
fn an_open_door_beats_a_wall() {
    let rooms = walled(Some("brick"), None);
    let graph = graph(&rooms, &[door(1.0)]);
    let through_door = path(&graph, HALL, KITCHEN);
    assert_eq!(through_door.gain, 1.0);
    assert_ne!(through_door.occlusion, BRICK);
    assert!(level(&through_door) > level(&path_without_door()));
}

fn path_without_door() -> VoicePath {
    path(&graph(&walled(Some("brick"), None), &[]), HALL, KITCHEN)
}

#[test]
fn a_closing_door_falls_back_to_the_wall() {
    let rooms = walled(Some("brick"), None);
    let wall = path_without_door();
    let nearly_shut = path(&graph(&rooms, &[door(0.01)]), HALL, KITCHEN);
    assert_eq!(nearly_shut, wall);
    let shut = path(&graph(&rooms, &[door(0.0)]), HALL, KITCHEN);
    assert_eq!(shut, wall);
}

#[test]
fn opening_a_door_never_lowers_the_level() {
    let rooms = walled(Some("brick"), None);
    let mut last = 0.0;
    for step in 0..=20 {
        let openness = step as f32 / 20.0;
        let current = level(&path(&graph(&rooms, &[door(openness)]), HALL, KITCHEN));
        assert!(current >= last, "{current} fell below {last} at {openness}");
        last = current;
    }
}

#[test]
fn walls_stay_out_of_the_route() {
    let rooms = walled(Some("brick"), None);
    let graph = graph(&rooms, &[]);
    let settings = AudioDiffractionSettings::default();
    assert!(graph.route(HALL, KITCHEN, &settings).is_none());
}

#[test]
fn a_higher_priority_volume_of_a_room_decides_its_wall() {
    let low = room("Hall", -1, HALL, Some("plaster"));
    let high = room("Hall", 0, HALL + Vec3::Y, Some("brick"));
    let kitchen = room("Kitchen", 0, KITCHEN, None);
    let graph = graph(&[low, high, kitchen], &[]);
    assert_eq!(path(&graph, HALL, KITCHEN).occlusion, BRICK);
}

#[test]
fn door_and_wall_compare_by_gain_times_filter_gain() {
    // A fully obstructing bend keeps 1 - 0.4 = 0.6 of the door's level;
    // brick keeps (1 - 0.65 * 0.75) * (1 - 0.4 * 0.5) = 0.41.
    let settings = AudioDiffractionSettings {
        points: vec![(0.0, 1.0), (std::f32::consts::PI, 1.0)],
        ..Default::default()
    };
    let rooms = walled(Some("brick"), None);
    let door_path = |openness| graph(&rooms, &[door(openness)]).path(HALL, KITCHEN, &settings).unwrap();
    // 0.75 * 0.6 = 0.45 beats the wall's 0.41.
    let through_door = door_path(0.75);
    assert_eq!(through_door.gain, 0.75);
    assert_eq!(
        through_door.occlusion,
        AudioOcclusion {
            occlusion: 0.0,
            obstruction: 1.0,
        }
    );
    // 0.6 * 0.6 = 0.36 loses to it.
    assert_eq!(door_path(0.6), path_without_door());
}
