use super::*;
use crate::AudioRoom;

const CENTER: Vec3 = Vec3::new(1.0, 2.0, 3.0);
const HALF: Vec3 = Vec3::new(5.0, 3.0, 4.0);
const SOURCE: Vec3 = Vec3::new(2.3, 2.7, 2.6);
const LISTENER: Vec3 = Vec3::new(-0.1, 1.5, 3.9);

/// Every source the walls of a box mirror and the fewest bounces to reach it,
/// found by mirroring across the wall planes one bounce at a time.
pub(crate) fn mirrored(
    center: Vec3,
    half_extents: Vec3,
    rotation: Quat,
    source: Vec3,
    max_order: u8,
) -> Vec<(Vec3, u32)> {
    let mut walls = Vec::new();
    for (axis, half) in [
        (Vec3::X, half_extents.x),
        (Vec3::Y, half_extents.y),
        (Vec3::Z, half_extents.z),
    ] {
        let normal = rotation * axis;
        walls.push((center + normal * half, normal));
        walls.push((center - normal * half, normal));
    }
    let mut found = vec![(source, 0)];
    let mut frontier = vec![source];
    for order in 1..=u32::from(max_order) {
        let mut next = Vec::new();
        for image in &frontier {
            for (point, normal) in &walls {
                let mirror = *image - 2.0 * (*image - *point).dot(*normal) * *normal;
                if !found.iter().any(|(known, _)| known.distance(mirror) < 1e-3) {
                    found.push((mirror, order));
                    next.push(mirror);
                }
            }
        }
        frontier = next;
    }
    found.remove(0);
    found
}

fn lattice(rotation: Quat, max_order: u8) -> Vec<(Vec3, u32)> {
    let mut found = Vec::new();
    images(
        (CENTER, HALF, rotation),
        SOURCE,
        max_order,
        |_, image, bounces| {
            found.push((image, bounces));
        },
    );
    found
}

fn room(rotation: Quat, absorption: f32) -> (RoomGraph, Vec<ReflectiveRoom>) {
    let bounds = ReverbZoneBounds::Box {
        center: CENTER,
        half_extents: HALF,
        rotation,
    };
    let room = AudioRoom {
        name: "Hall".into(),
        bounds,
        priority: 0,
        reverb_bus: None,
        reverb_level: 1.0,
        room_tone: None,
        room_tone_volume: 1.0,
        wall_material: None,
    };
    (
        RoomGraph::new(&[(&room, bounds)], &[]),
        vec![ReflectiveRoom { bounds, absorption }],
    )
}

fn settings(max_order: u8) -> AudioReflectSettings {
    AudioReflectSettings {
        enabled: true,
        max_order,
        max_reflections: u16::MAX,
        max_distance: 1_000.0,
        level_db: 0.0,
    }
}

fn taps(
    graph: &RoomGraph,
    rooms: &[ReflectiveRoom],
    settings: AudioReflectSettings,
) -> Vec<VoiceTap> {
    let scene = ReflectionScene {
        graph,
        rooms,
        settings,
        speed_of_sound: 343.0,
        sample_rate: 48_000,
    };
    let mut reflections = Vec::new();
    scene.collect(SOURCE, SOURCE, 0, LISTENER, &mut reflections);
    scene.taps(reflections)
}

#[test]
fn the_lattice_holds_the_sources_the_walls_mirror() {
    let turned = Quat::from_rotation_y(0.6) * Quat::from_rotation_x(-0.3);
    for rotation in [Quat::IDENTITY, turned] {
        for (order, count) in [(1, 6), (2, 24), (3, 62), (4, 128)] {
            let lattice = lattice(rotation, order);
            let mirrored = mirrored(CENTER, HALF, rotation, SOURCE, order);
            assert_eq!(lattice.len(), count);
            assert_eq!(mirrored.len(), count);
            for (image, bounces) in &mirrored {
                assert!(
                    lattice.iter().any(|(found, order)| {
                        found.distance(*image) < 1e-3 && order == bounces
                    }),
                    "{image} after {bounces} bounces"
                );
            }
        }
    }
}

#[test]
fn a_flat_room_has_no_walls_along_its_flat_axis() {
    let mut found = Vec::new();
    images(
        (Vec3::ZERO, Vec3::new(5.0, 3.0, 0.0), Quat::IDENTITY),
        Vec3::new(1.0, 1.0, 0.0),
        1,
        |_, image, _| found.push(image),
    );
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|image| image.z == 0.0));
}

#[test]
fn image_ids_are_unique_across_orders_and_listeners() {
    let (graph, rooms) = room(Quat::IDENTITY, 0.0);
    let scene = ReflectionScene {
        graph: &graph,
        rooms: &rooms,
        settings: settings(4),
        speed_of_sound: 343.0,
        sample_rate: 48_000,
    };
    let mut reflections = Vec::new();
    scene.collect(SOURCE, SOURCE, 0, LISTENER, &mut reflections);
    scene.collect(SOURCE, SOURCE, 7, LISTENER, &mut reflections);
    let taps = scene.taps(reflections);
    assert_eq!(taps.len(), 256);
    let mut ids: Vec<_> = taps.iter().map(|tap| tap.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 256);
    assert!(taps.iter().all(|tap| tap.validate().is_ok()));
}

#[test]
fn a_tap_reports_what_its_image_predicts() {
    let (graph, rooms) = room(Quat::IDENTITY, 0.19);
    let direct = SOURCE.distance(LISTENER);
    let found = taps(&graph, &rooms, settings(2));
    assert_eq!(found.len(), 24);
    for (image, bounces) in mirrored(CENTER, HALF, Quat::IDENTITY, SOURCE, 2) {
        let tap = found
            .iter()
            .find(|tap| (SOURCE + tap.path.offset).distance(image) < 1e-3)
            .unwrap_or_else(|| panic!("no tap for {image}"));
        let frames = (image.distance(LISTENER) - direct) / 343.0 * 48_000.0;
        assert_eq!(tap.delay_frames, frames.round() as u32);
        // 0.81 of the energy survives a bounce, so 0.9 of the amplitude.
        let expected = if bounces == 1 { 0.9 } else { 0.81 };
        assert!((tap.path.gain - expected).abs() < 1e-5);
    }
}

#[test]
fn distance_and_count_cut_the_longest_paths() {
    let (graph, rooms) = room(Quat::IDENTITY, 0.0);
    let everything = taps(&graph, &rooms, settings(2));
    let mut lengths: Vec<_> = everything
        .iter()
        .map(|tap| (SOURCE + tap.path.offset).distance(LISTENER))
        .collect();
    lengths.sort_by(f32::total_cmp);

    let near = taps(
        &graph,
        &rooms,
        AudioReflectSettings {
            max_distance: (lengths[9] + lengths[10]) * 0.5,
            ..settings(2)
        },
    );
    assert_eq!(near.len(), 10);

    let few = taps(
        &graph,
        &rooms,
        AudioReflectSettings {
            max_reflections: 3,
            ..settings(2)
        },
    );
    assert_eq!(few.len(), 3);
    for (tap, length) in few.iter().zip(&lengths) {
        let found = (SOURCE + tap.path.offset).distance(LISTENER);
        assert!((found - length).abs() < 1e-4);
    }
}

#[test]
fn level_scales_every_tap_and_a_dead_room_reflects_nothing() {
    let (graph, rooms) = room(Quat::IDENTITY, 0.0);
    let quieter = taps(
        &graph,
        &rooms,
        AudioReflectSettings {
            level_db: -20.0,
            ..settings(1)
        },
    );
    assert!(quieter.iter().all(|tap| (tap.path.gain - 0.1).abs() < 1e-6));
    let (graph, rooms) = room(Quat::IDENTITY, 1.0);
    assert!(taps(&graph, &rooms, settings(1)).is_empty());
}

#[test]
fn only_a_box_holding_both_ends_reflects() {
    let (graph, rooms) = room(Quat::IDENTITY, 0.0);
    let scene = ReflectionScene {
        graph: &graph,
        rooms: &rooms,
        settings: settings(1),
        speed_of_sound: 343.0,
        sample_rate: 48_000,
    };
    let mut reflections = Vec::new();
    scene.collect(SOURCE, SOURCE, 0, Vec3::splat(100.0), &mut reflections);
    scene.collect(
        Vec3::splat(100.0),
        Vec3::splat(100.0),
        0,
        LISTENER,
        &mut reflections,
    );
    assert!(reflections.is_empty());

    let sphere = ReverbZoneBounds::Sphere {
        center: CENTER,
        radius: 8.0,
    };
    let room = AudioRoom {
        name: "Round".into(),
        bounds: sphere,
        priority: 0,
        reverb_bus: None,
        reverb_level: 1.0,
        room_tone: None,
        room_tone_volume: 1.0,
        wall_material: None,
    };
    let graph = RoomGraph::new(&[(&room, sphere)], &[]);
    let rooms = [ReflectiveRoom {
        bounds: sphere,
        absorption: 0.0,
    }];
    assert!(taps(&graph, &rooms, settings(1)).is_empty());
}
