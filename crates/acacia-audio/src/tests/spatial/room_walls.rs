use super::*;

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(20.0, 0.0, 0.0);
const OUTSIDE: Vec3 = Vec3::new(0.0, 100.0, 0.0);
const PLASTER: OcclusionParams = OcclusionParams {
    occlusion: 0.5,
    obstruction: 0.0,
};
const BRICK: OcclusionParams = OcclusionParams {
    occlusion: 0.75,
    obstruction: 0.5,
};

fn room(name: &str, center: Vec3, wall: Option<&str>) -> AudioRoom {
    AudioRoom {
        name: name.into(),
        bounds: ReverbZoneBounds::Sphere {
            center,
            radius: 5.0,
        },
        priority: 0,
        reverb_bus: None,
        reverb_level: 1.0,
        room_tone: None,
        room_tone_volume: 1.0,
        wall_material: wall.map(str::to_string),
    }
}

fn door(openness: f32) -> AudioPortal {
    AudioPortal {
        name: "Door".into(),
        bounds: ReverbZoneBounds::Sphere {
            center: Vec3::new(10.0, 0.0, 0.0),
            radius: 1.0,
        },
        front_room: Some("Hall".into()),
        back_room: Some("Kitchen".into()),
        openness,
    }
}

fn transmission(reference: &str) -> Option<OcclusionParams> {
    match reference {
        "plaster" => Some(PLASTER),
        "brick" => Some(BRICK),
        _ => None,
    }
}

fn graph(rooms: &[AudioRoom], portals: &[AudioPortal]) -> RoomGraph {
    let rooms: Vec<_> = rooms.iter().map(|room| (room, room.bounds)).collect();
    let portals: Vec<_> = portals
        .iter()
        .map(|portal| (portal, portal.bounds))
        .collect();
    let mut graph = RoomGraph::new(&rooms, &portals);
    graph.resolve_walls(&rooms, transmission);
    graph
}

fn path(graph: &RoomGraph, source: Vec3, listener: Vec3) -> VoicePath {
    graph
        .path(source, listener, &AudioDiffractionSettings::default())
        .expect("different spaces")
}

fn walled(hall: Option<&str>, kitchen: Option<&str>) -> Vec<AudioRoom> {
    vec![room("Hall", HALL, hall), room("Kitchen", KITCHEN, kitchen)]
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
    let mut low = room("Hall", HALL, Some("plaster"));
    low.priority = -1;
    let high = room("Hall", HALL + Vec3::Y, Some("brick"));
    let kitchen = room("Kitchen", KITCHEN, None);
    let graph = graph(&[low, high, kitchen], &[]);
    assert_eq!(path(&graph, HALL, KITCHEN).occlusion, BRICK);
}
