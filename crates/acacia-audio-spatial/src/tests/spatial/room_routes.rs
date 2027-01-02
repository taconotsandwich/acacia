use super::*;
use crate::DiffractionInternal as _;
use crate::spatial::paths::{VoicePath, VoicePaths, VoicePathsInternal};
use crate::spatial::rooms::{AudioDiffractionSettings, RoomGraph3D};
use crate::{AudioListener, AudioListenerSelection, AudioOcclusion, AudioPortal, AudioRoom, ListenerSet};
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::CurveShapeInternal as _;
use acacia_core::engine::ToScript;
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
use glam::{Quat, Vec3};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

const HALL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const KITCHEN: Vec3 = Vec3::new(10.0, 0.0, 0.0);
const CELLAR: Vec3 = Vec3::new(0.0, 10.0, 0.0);

fn sphere(center: Vec3, radius: f32) -> ZoneGeometry3D {
    ZoneGeometry3D::prepare(&ZoneShape3D::sphere(radius), center, Quat::IDENTITY, Vec3::ONE).unwrap()
}

fn box_geom(center: Vec3, half_extents: Vec3) -> ZoneGeometry3D {
    ZoneGeometry3D::prepare(
        &ZoneShape3D::cuboid((half_extents * 2.0).to_script()),
        center,
        Quat::IDENTITY,
        Vec3::ONE,
    )
    .unwrap()
}

fn room(name: &str, center: Vec3) -> (AudioRoom, i32, ZoneGeometry3D) {
    (
        AudioRoom::default()
            .with_name(name)
            .unwrap()
            .with_room_tone(None)
            .unwrap()
            .with_room_tone_volume(1.0)
            .unwrap(),
        0,
        sphere(center, 4.0),
    )
}

/// A door so small the route has one way through it.
fn door(name: &str, front: &str, back: &str, at: Vec3) -> (AudioPortal, ZoneGeometry3D) {
    door_with(name, front, back, 1.0, sphere(at, 0.0001))
}

fn door_with(
    name: &str,
    front: &str,
    back: &str,
    openness: f32,
    geom: ZoneGeometry3D,
) -> (AudioPortal, ZoneGeometry3D) {
    (
        AudioPortal::default()
            .with_name(name)
            .unwrap()
            .with_front_room(Some(front.into()))
            .unwrap()
            .with_back_room(Some(back.into()))
            .unwrap()
            .with_openness(openness)
            .unwrap(),
        geom,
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

fn two_rooms() -> [(AudioRoom, i32, ZoneGeometry3D); 2] {
    [room("Hall", HALL), room("Kitchen", KITCHEN)]
}

fn route(graph: &RoomGraph3D, source: Vec3, listener: Vec3) -> RoomRoute3D {
    graph
        .route(source, listener, &AudioDiffractionSettings::default())
        .expect("a route")
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
}

fn near_point(actual: Vec3, expected: Vec3) {
    assert!(actual.distance(expected) < 0.01, "{actual} != {expected}");
}

#[test]
fn a_straight_line_through_a_door_does_not_turn() {
    let graph = graph(
        &two_rooms(),
        &[door("Door", "Hall", "Kitchen", Vec3::new(5.0, 0.0, 0.0))],
    );
    let route = route(&graph, HALL, KITCHEN);
    near(route.length, 10.0);
    near(route.angle, 0.0);
    near_point(route.virtual_position, HALL);

    let settings = AudioDiffractionSettings::default();
    let path = graph.path(HALL, KITCHEN, &settings).unwrap();
    near_point(path.offset, Vec3::ZERO);
    near(path.occlusion.obstruction, 0.0);
    assert_eq!(path.gain, 1.0);
}

/// Five metres to the door and five more around a right angle: 90 degrees is
/// half the default curve, and half obstruction leaves 1 - 0.4 * 0.5 of the gain.
#[test]
fn a_right_angle_gives_ninety_degrees_and_half_obstruction() {
    let kitchen = Vec3::new(5.0, 7.0, 0.0);
    let listener = Vec3::new(5.0, 5.0, 0.0);
    let graph = graph(
        &[room("Hall", HALL), room("Kitchen", kitchen)],
        &[door("Door", "Hall", "Kitchen", Vec3::new(5.0, 0.0, 0.0))],
    );
    let route = route(&graph, HALL, listener);
    near(route.angle, FRAC_PI_2);
    near(route.length, 10.0);
    near_point(route.crossings[0], Vec3::new(5.0, 0.0, 0.0));
    near_point(route.virtual_position, Vec3::new(5.0, -5.0, 0.0));

    let settings = AudioDiffractionSettings::default();
    let path = graph.path(HALL, listener, &settings).unwrap();
    near(path.occlusion.obstruction, 0.5);
    near(1.0 - 0.4 * path.occlusion.obstruction, 0.8);
    assert_eq!(path.occlusion.occlusion, 0.0);
    near_point(path.offset, Vec3::new(5.0, -5.0, 0.0));
}

#[test]
fn a_wide_opening_on_the_line_of_sight_does_not_bend_the_route() {
    let opening = door_with("Door", "Hall", "Kitchen", 1.0, sphere(Vec3::new(5.0, 0.0, 0.0), 2.0));
    let graph = graph(&two_rooms(), &[opening]);
    let (source, listener) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(10.0, -1.0, 0.0));
    let route = route(&graph, source, listener);
    near(route.angle, 0.0);
    near(route.length, source.distance(listener));
    near_point(route.virtual_position, source);
}

#[test]
fn an_opening_off_the_line_is_crossed_at_its_near_edge() {
    let expected_length = 2.0 * Vec3::new(5.0, 2.0, 0.0).length();
    let expected_turn = 2.0 * 2.0_f32.atan2(5.0);

    let sphere_door = door_with("Door", "Hall", "Kitchen", 1.0, sphere(Vec3::new(5.0, 3.0, 0.0), 1.0));
    let graph_sphere = graph(&two_rooms(), &[sphere_door]);
    let route_sphere = route(&graph_sphere, HALL, KITCHEN);
    near_point(route_sphere.crossings[0], Vec3::new(5.0, 2.0, 0.0));
    near(route_sphere.length, expected_length);
    near(route_sphere.angle, expected_turn);

    let box_door = door_with(
        "Door",
        "Hall",
        "Kitchen",
        1.0,
        box_geom(Vec3::new(5.0, 3.0, 0.0), Vec3::new(0.25, 1.0, 1.0)),
    );
    let graph_box = graph(&two_rooms(), &[box_door]);
    let route_box = route(&graph_box, HALL, KITCHEN);
    near_point(route_box.crossings[0], Vec3::new(5.0, 2.0, 0.0));
    near(route_box.length, expected_length);
}

#[test]
fn the_shorter_of_two_doors_decides_the_route_and_the_gain() {
    let near_door = door_with("A", "Hall", "Kitchen", 0.5, sphere(Vec3::new(5.0, 1.0, 0.0), 0.0001));
    let far_door = door("B", "Hall", "Kitchen", Vec3::new(5.0, 4.0, 0.0));
    let graph = graph(&two_rooms(), &[far_door, near_door]);
    let route = route(&graph, HALL, KITCHEN);
    near_point(route.crossings[0], Vec3::new(5.0, 1.0, 0.0));
    assert_eq!(route.openness, 0.5);
}

/// The first door is nearer the source, but the route through it is longer.
#[test]
fn the_leg_to_the_listener_counts_in_choosing_a_door() {
    let listener = Vec3::new(0.0, 10.0, 0.0);
    let graph = graph(
        &[room("Hall", HALL), room("Cellar", CELLAR)],
        &[
            door("Near the source", "Hall", "Cellar", Vec3::new(1.0, 0.0, 0.0)),
            door("Between them", "Hall", "Cellar", Vec3::new(0.0, 5.0, 0.0)),
        ],
    );
    let route = route(&graph, HALL, listener);
    near_point(route.crossings[0], Vec3::new(0.0, 5.0, 0.0));
    near(route.length, 10.0);
}

/// Two doors of a house in a U: the turns add up and the gains multiply.
#[test]
fn a_chain_of_portals_adds_its_lengths_and_turns() {
    let first = door_with(
        "First",
        "Hall",
        "Kitchen",
        0.5,
        sphere(Vec3::new(5.0, 0.0, 0.0), 0.0001),
    );
    let second = door_with(
        "Second",
        "Kitchen",
        "Cellar",
        0.5,
        sphere(Vec3::new(5.0, 5.0, 0.0), 0.0001),
    );
    let graph = graph(
        &[room("Hall", HALL), room("Kitchen", KITCHEN), room("Cellar", CELLAR)],
        &[first, second],
    );
    let route = route(&graph, HALL, CELLAR);
    assert_eq!(route.crossings.len(), 2);
    near(route.angle, FRAC_PI_2 + FRAC_PI_4);
    near(route.length, 5.0 + 5.0 + Vec3::new(5.0, 5.0, 0.0).length());
    assert_eq!(route.openness, 0.25);
    let away = Vec3::new(5.0, -5.0, 0.0).normalize();
    near_point(route.virtual_position, CELLAR + away * route.length);
}

#[test]
fn turns_beyond_half_a_circle_hold_at_pi() {
    let graph = graph(
        &[room("Hall", HALL), room("Kitchen", KITCHEN), room("Cellar", CELLAR)],
        &[
            door("First", "Hall", "Kitchen", Vec3::new(5.0, -1.0, 0.0)),
            door("Second", "Kitchen", "Cellar", Vec3::new(-1.0, 1.0, 0.0)),
        ],
    );
    let route = route(&graph, HALL, CELLAR);
    assert_eq!(route.angle, PI);
    let settings = AudioDiffractionSettings::default();
    let path = graph.path(HALL, CELLAR, &settings).unwrap();
    assert_eq!(path.occlusion.obstruction, 1.0);
}

fn chain() -> RoomGraph3D {
    graph(
        &[room("Hall", HALL), room("Kitchen", KITCHEN), room("Cellar", CELLAR)],
        &[
            door("First", "Hall", "Kitchen", Vec3::new(5.0, 0.0, 0.0)),
            door("Second", "Kitchen", "Cellar", Vec3::new(5.0, 5.0, 0.0)),
        ],
    )
}

fn limited(max_portals: u8) -> AudioDiffractionSettings {
    AudioDiffractionSettings {
        max_portals,
        ..Default::default()
    }
}

#[test]
fn max_portals_limits_the_chain() {
    let graph = chain();
    assert_eq!(
        graph.path(HALL, CELLAR, &limited(1)),
        Some(VoicePath::default()),
        "one portal cannot reach the cellar"
    );
    assert!(graph.route(HALL, CELLAR, &limited(1)).is_none());
    assert_eq!(graph.path(HALL, CELLAR, &limited(2)).unwrap().gain, 1.0);
}

#[test]
fn a_shorter_chain_past_the_limit_gives_way_to_a_longer_route_within_it() {
    let far_door = door("Far", "Hall", "Cellar", Vec3::new(-20.0, 5.0, 0.0));
    let graph = graph(
        &[room("Hall", HALL), room("Kitchen", KITCHEN), room("Cellar", CELLAR)],
        &[
            door("First", "Hall", "Kitchen", Vec3::new(5.0, 0.0, 0.0)),
            door("Second", "Kitchen", "Cellar", Vec3::new(5.0, 5.0, 0.0)),
            far_door,
        ],
    );
    let short = graph.route(HALL, CELLAR, &limited(2)).unwrap();
    assert_eq!(short.crossings.len(), 2);
    let long = graph.route(HALL, CELLAR, &limited(1)).unwrap();
    assert_eq!(long.crossings.len(), 1);
    near_point(long.crossings[0], Vec3::new(-20.0, 5.0, 0.0));
}

#[test]
fn zero_max_portals_keeps_the_level_and_drops_the_bend() {
    let path = chain().path(HALL, CELLAR, &limited(0)).unwrap();
    assert_eq!(
        path,
        VoicePath {
            gain: 1.0,
            ..Default::default()
        }
    );
}

#[test]
fn the_curve_joins_its_points_and_holds_its_ends() {
    let settings = AudioDiffractionSettings {
        points: vec![(0.5, 0.1), (1.5, 0.4), (2.5, 1.0)],
        ..Default::default()
    };
    assert_eq!(settings.obstruction(0.0), 0.1);
    assert_eq!(settings.obstruction(0.5), 0.1);
    near(settings.obstruction(1.0), 0.25);
    assert_eq!(settings.obstruction(1.5), 0.4);
    near(settings.obstruction(2.0), 0.7);
    assert_eq!(settings.obstruction(PI), 1.0);
}

#[test]
fn the_curve_shape_bends_between_points_and_keeps_them() {
    let settings = |shape| AudioDiffractionSettings {
        points: vec![(0.0, 0.2), (2.0, 0.8)],
        shape,
        ..Default::default()
    };
    for shape in [
        CurveShape::Linear,
        CurveShape::Log,
        CurveShape::Exponential,
        CurveShape::SCurve,
        CurveShape::Constant,
    ] {
        let settings = settings(shape);
        assert_eq!(settings.obstruction(0.0), 0.2);
        assert_eq!(settings.obstruction(2.0), 0.8);
        near(settings.obstruction(0.5), 0.2 + 0.6 * shape.sample(0.25) as f32);
    }
    near(settings(CurveShape::Constant).obstruction(1.98), 0.2);
    assert!(settings(CurveShape::Log).obstruction(1.0) > settings(CurveShape::Exponential).obstruction(1.0));
}

fn at(position: Vec3) -> AudioListener {
    AudioListener {
        position: position.to_script(),
        ..Default::default()
    }
}

#[test]
fn a_routed_listener_moves_opposite_the_offset_and_a_direct_one_stays() {
    let mut listeners = ListenerSet::default();
    listeners.set(0, Some(at(KITCHEN))).unwrap();
    listeners.set(1, Some(at(HALL))).unwrap();
    let mut paths = VoicePaths::default();
    assert!(paths.listeners(&listeners).is_none());
    paths.0[0] = Some(VoicePath {
        gain: 0.5,
        offset: Vec3::new(1.0, 2.0, 3.0),
        ..Default::default()
    });
    let routed = paths.listeners(&listeners).unwrap();
    let moved = routed.get(0).unwrap();
    assert_eq!(moved.position, (KITCHEN - Vec3::new(1.0, 2.0, 3.0)).to_script());
    assert_eq!(moved.volume, 0.5);
    assert_eq!(routed.get(1), listeners.get(1));
}

/// The nearest listener in a straight line is behind a long route, so the other
/// one wins, by path length, even though it is farther away as the crow flies.
#[test]
fn nearest_selection_measures_along_the_route() {
    let source = HALL;
    let other_side = Vec3::new(10.0, 0.0, 0.0);
    let same_room = Vec3::new(3.0, 0.0, 0.0);
    let graph = graph(
        &two_rooms(),
        &[door("Door", "Hall", "Kitchen", Vec3::new(5.0, 40.0, 0.0))],
    );
    let mut listeners = ListenerSet::default();
    listeners.set(0, Some(at(other_side))).unwrap();
    listeners.set(1, Some(at(same_room))).unwrap();
    let selection = AudioListenerSelection::default();
    let paths = graph.paths(source, &listeners, selection, &AudioDiffractionSettings::default());
    let chosen: Vec<_> = paths
        .listeners(&listeners)
        .unwrap()
        .select(selection, source)
        .iter()
        .map(|(index, _, _)| index)
        .collect();
    assert_eq!(chosen, [1]);

    let far_room = Vec3::new(20.0, 0.0, 0.0);
    listeners.set(1, Some(at(far_room))).unwrap();
    assert_eq!(
        listeners
            .select(selection, source)
            .iter()
            .map(|(index, _, _)| index)
            .collect::<Vec<_>>(),
        [0],
        "without routes the straight line decides"
    );
}

#[test]
fn route_occlusion_combines_with_the_listener_filter() {
    let added = AudioOcclusion {
        occlusion: 0.5,
        obstruction: 0.25,
    };
    let held = AudioOcclusion {
        occlusion: 0.5,
        obstruction: 0.5,
    };
    let mut paths = VoicePaths::default();
    paths.0[0] = Some(VoicePath {
        occlusion: added,
        ..Default::default()
    });
    paths.0[1] = Some(VoicePath {
        occlusion: added,
        ..Default::default()
    });
    paths.0[2] = Some(VoicePath::default());
    let mut base = [None; crate::MAX_LISTENERS];
    base[1] = Some(held);
    base[3] = Some(held);
    let combined = paths.occlusion(&base);
    assert_eq!(combined[0], Some(added));
    assert_eq!(
        combined[1],
        Some(AudioOcclusion {
            occlusion: 0.75,
            obstruction: 0.625,
        })
    );
    assert_eq!(combined[2], None, "a route adding nothing leaves the slot");
    assert_eq!(combined[3], Some(held));
    assert_eq!(VoicePaths::default().occlusion(&base), base);
}
