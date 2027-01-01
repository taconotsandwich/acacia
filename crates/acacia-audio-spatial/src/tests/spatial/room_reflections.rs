use super::*;
use crate::AudioRoom;
use crate::spatial::rooms::{RoomGraph3D, Space3D};
use acacia_benchmark_support::reflection_fixture::mirrored;
use acacia_core::engine::ToScript;
use acacia_core::{Vector2, Vector3};
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};

const CENTER: Vec3 = Vec3::new(1.0, 2.0, 3.0);
const HALF: Vec3 = Vec3::new(5.0, 3.0, 4.0);
const SOURCE: Vec3 = Vec3::new(2.3, 2.7, 2.6);
const LISTENER: Vec3 = Vec3::new(-0.1, 1.5, 3.9);

fn lattice(rotation: Quat, max_order: u8) -> Vec<(Vec3, u32)> {
    let mut found = Vec::new();
    images_3d((CENTER, HALF, rotation), SOURCE, max_order, |_, image, bounces| {
        found.push((image, bounces));
    });
    found
}

fn room(rotation: Quat, absorption: f32) -> (RoomGraph3D, Vec<ReflectiveRoom3D>) {
    let geometry = ZoneGeometry3D::prepare(
        &ZoneShape3D::Box {
            size: (HALF * 2.0).to_script(),
        },
        CENTER,
        rotation,
        Vec3::ONE,
    )
    .unwrap();
    let room = AudioRoom {
        name: "Hall".into(),
        room_tone: None,
        room_tone_volume: 1.0,
        wall_material: None,
    };
    (
        RoomGraph3D::new(&[(&room, 0, &geometry)], &[]),
        vec![ReflectiveRoom3D { geometry, absorption }],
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

fn taps(graph: &RoomGraph3D, rooms: &[ReflectiveRoom3D], settings: AudioReflectSettings) -> Vec<VoiceTap> {
    let scene = ReflectionScene::<Space3D> {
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
                    lattice
                        .iter()
                        .any(|(found, order)| { found.distance(*image) < 1e-3 && order == bounces }),
                    "{image} after {bounces} bounces"
                );
            }
        }
    }
}

#[test]
fn a_flat_room_has_no_walls_along_its_flat_axis() {
    let mut found = Vec::new();
    images_3d(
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
    let scene = ReflectionScene::<Space3D> {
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
fn only_a_box_reflects_in_3d_round_shapes_and_convex_hulls_emit_none() {
    let (graph, rooms) = room(Quat::IDENTITY, 0.0);
    let scene = ReflectionScene::<Space3D> {
        graph: &graph,
        rooms: &rooms,
        settings: settings(1),
        speed_of_sound: 343.0,
        sample_rate: 48_000,
    };
    let mut reflections = Vec::new();
    scene.collect(SOURCE, SOURCE, 0, Vec3::splat(100.0), &mut reflections);
    scene.collect(Vec3::splat(100.0), Vec3::splat(100.0), 0, LISTENER, &mut reflections);
    assert!(reflections.is_empty());

    let non_box_shapes = [
        ZoneShape3D::Sphere { radius: 8.0 },
        ZoneShape3D::Capsule {
            radius: 6.0,
            half_height: 4.0,
        },
        ZoneShape3D::Cylinder {
            radius: 6.0,
            half_height: 4.0,
        },
        ZoneShape3D::ConvexHull {
            points: vec![
                Vector3::new(-8.0, -8.0, -8.0),
                Vector3::new(8.0, -8.0, -8.0),
                Vector3::new(0.0, 8.0, -8.0),
                Vector3::new(0.0, 0.0, 8.0),
            ],
        },
    ];
    for shape in non_box_shapes {
        let geometry = ZoneGeometry3D::prepare(&shape, CENTER, Quat::IDENTITY, Vec3::ONE).unwrap();
        let room = AudioRoom {
            name: "NonBox".into(),
            ..Default::default()
        };
        let graph = RoomGraph3D::new(&[(&room, 0, &geometry)], &[]);
        let rooms = [ReflectiveRoom3D {
            geometry,
            absorption: 0.0,
        }];
        assert!(taps(&graph, &rooms, settings(1)).is_empty());
    }
}

#[cfg(feature = "dimension-2d")]
#[test]
fn rect_and_polygon_emit_reflections_in_2d_while_round_shapes_emit_none() {
    use crate::spatial::rooms::{RoomGraph2D, Space2D};
    use acacia_zone::{ZoneGeometry2D, ZoneShape2D};
    use glam::Vec2;

    let collect_2d = |shape: ZoneShape2D| -> Vec<VoiceTap> {
        let geometry = ZoneGeometry2D::prepare(&shape, Vec2::ZERO, 0.0, Vec2::ONE).unwrap();
        let room = AudioRoom {
            name: "Room2D".into(),
            ..Default::default()
        };
        let graph = RoomGraph2D::new(&[(&room, 0, &geometry)], &[]);
        let rooms = [ReflectiveRoom2D {
            geometry,
            absorption: 0.0,
        }];
        let scene = ReflectionScene::<Space2D> {
            graph: &graph,
            rooms: &rooms,
            settings: settings(1),
            speed_of_sound: 343.0,
            sample_rate: 48_000,
        };
        let mut reflections = Vec::new();
        scene.collect(
            Vec2::new(-1.0, 0.0),
            Vec2::new(-1.0, 0.0),
            0,
            Vec2::new(1.0, 0.0),
            &mut reflections,
        );
        scene.taps(reflections)
    };

    let rect_taps = collect_2d(ZoneShape2D::Rect {
        size: Vector2::new(10.0, 6.0),
    });
    assert_eq!(rect_taps.len(), 4);
    assert!(rect_taps.iter().all(|tap| tap.path.offset.z == 0.0));

    let poly_taps = collect_2d(ZoneShape2D::Polygon {
        points: vec![
            Vector2::new(-5.0, -5.0),
            Vector2::new(5.0, -5.0),
            Vector2::new(5.0, 5.0),
            Vector2::new(-5.0, 5.0),
        ],
    });
    assert!(!poly_taps.is_empty());
    assert!(poly_taps.iter().all(|tap| tap.path.offset.z == 0.0));

    for round in [
        ZoneShape2D::Circle { radius: 8.0 },
        ZoneShape2D::Capsule {
            radius: 5.0,
            half_height: 3.0,
        },
    ] {
        assert!(collect_2d(round).is_empty());
    }
}

#[cfg(feature = "dimension-2d")]
#[test]
fn rect_image_ids_are_unique_across_orders_and_listeners() {
    use crate::spatial::rooms::{RoomGraph2D, Space2D};
    use acacia_zone::{ZoneGeometry2D, ZoneShape2D};
    use glam::Vec2;

    let geometry = ZoneGeometry2D::prepare(
        &ZoneShape2D::Rect {
            size: Vector2::new(10.0, 6.0),
        },
        Vec2::ZERO,
        0.0,
        Vec2::ONE,
    )
    .unwrap();
    let room = AudioRoom {
        name: "Room2D".into(),
        ..Default::default()
    };
    let graph = RoomGraph2D::new(&[(&room, 0, &geometry)], &[]);
    let rooms = [ReflectiveRoom2D {
        geometry,
        absorption: 0.0,
    }];
    let scene = ReflectionScene::<Space2D> {
        graph: &graph,
        rooms: &rooms,
        settings: settings(4),
        speed_of_sound: 343.0,
        sample_rate: 48_000,
    };
    let source = Vec2::new(-1.0, 0.5);
    let mut reflections = Vec::new();
    scene.collect(source, source, 0, Vec2::new(1.5, -0.5), &mut reflections);
    scene.collect(source, source, 7, Vec2::new(1.5, -0.5), &mut reflections);
    let taps = scene.taps(reflections);
    // Up to four bounces off four walls make 40 images for each listener.
    assert_eq!(taps.len(), 80);
    let mut ids: Vec<_> = taps.iter().map(|tap| tap.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 80);
    assert!(taps.iter().all(|tap| tap.validate().is_ok()));
}
