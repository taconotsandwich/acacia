use super::*;
use crate::plugin::spatial::surfaces::SurfaceMaterials;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_spatial::schema::AudioRoom;
use acacia_audio_spatial::{schema::AudioReflectSettings, schema::AudioSurfaceMaterialDefinition};
use acacia_benchmark_support::reflection_fixture::mirrored;
use acacia_ecs::WorldTransform3D;
use acacia_zone::{ZoneShape2D, ZoneShape3D};
use glam::Quat;

#[path = "reflect_document.rs"]
mod document;

const HALF: Vec3 = Vec3::new(5.0, 3.0, 4.0);
const SOURCE: Vec3 = Vec3::new(1.3, 0.7, -0.4);
const LISTENER: Vec3 = Vec3::new(-1.1, -0.5, 0.9);

fn spawn_walled(app: &mut App, hall: AudioRoom, center: Vec3) -> Entity {
    spawn_room_at(
        app,
        hall,
        center,
        ZoneShape3D::Box {
            size: (HALF * 2.0).to_script(),
        },
        0,
        None,
    )
}

fn reflecting_app() -> App {
    let mut app = offline_app();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_reflection_settings(AudioReflectSettings {
            enabled: true,
            max_order: 1,
            max_reflections: 32,
            max_distance: 200.0,
            level_db: 0.0,
        })
        .unwrap();
    set_listener(&app, LISTENER);
    app
}

fn tap_gains(app: &App, voice: AudioVoiceId) -> Vec<f32> {
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let taps = audio.voice_reflections(voice);
    taps.iter().map(|tap| tap.path.gain).collect()
}

#[test]
fn a_box_room_gives_a_voice_one_tap_per_wall() {
    let mut app = reflecting_app();
    spawn_walled(&mut app, room("Hall"), HALL);
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert!(audio.room_issues().is_empty(), "{:?}", audio.room_issues());
    let taps = audio.voice_reflections(voice);
    assert_eq!(taps.len(), 6);
    for (image, _) in mirrored(HALL, HALF, Quat::IDENTITY, SOURCE, 1) {
        assert!(taps.iter().any(|tap| (SOURCE + tap.path.offset).distance(image) < 1e-3));
    }
    assert_eq!(tap_gains(&app, voice), [1.0; 6]);
}

#[test]
fn a_moved_room_reflects_off_where_its_walls_are() {
    let mut app = reflecting_app();
    let entity = spawn_walled(&mut app, room("Hall"), Vec3::ZERO);
    let moved = Vec3::new(1.0, -0.5, 0.5);
    let mut wt = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(moved, wt.rotation().to_glam(), wt.scale().to_glam());
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let taps = audio.voice_reflections(voice);
    assert_eq!(taps.len(), 6);
    for (image, _) in mirrored(moved, HALF, Quat::IDENTITY, SOURCE, 1) {
        assert!(taps.iter().any(|tap| (SOURCE + tap.path.offset).distance(image) < 1e-3));
    }
}

#[test]
fn a_wall_material_takes_its_mean_absorption_off_every_bounce() {
    let mut app = reflecting_app();
    let handle = loaded(acacia_audio_spatial::schema::AudioSurfaceMaterial::from(
        AudioSurfaceMaterialDefinition {
            name: "Felt".into(),
            transmission: Default::default(),
            absorption: [0.1, 0.2, 0.6],
        },
    ));
    app.world
        .resource_mut::<SurfaceMaterials>()
        .resolved
        .insert("felt".to_owned(), Ok(handle));
    spawn_walled(
        &mut app,
        AudioRoom {
            wall_material: Some("felt".into()),
            ..room("Hall")
        },
        HALL,
    );
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    let gains = tap_gains(&app, voice);
    assert_eq!(gains.len(), 6);
    // 0.7 of the energy survives one bounce.
    for gain in gains {
        assert!((gain - 0.7f32.sqrt()).abs() < 1e-5, "{gain}");
    }
}

#[test]
fn a_material_nothing_resolves_is_an_issue_and_its_walls_reflect_fully() {
    let mut app = reflecting_app();
    spawn_walled(
        &mut app,
        AudioRoom {
            wall_material: Some("missing".into()),
            ..room("Hall")
        },
        HALL,
    );
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    assert_eq!(tap_gains(&app, voice), [1.0; 6]);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let issues = audio.room_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].starts_with("surface material 'missing':"), "{issues:?}");
}

#[test]
fn reflections_reach_the_mix_and_turning_them_off_takes_them_away() {
    let plain = {
        let mut app = offline_app();
        set_listener(&app, LISTENER);
        spawn_walled(&mut app, room("Hall"), HALL);
        play_at(&mut app, SOURCE);
        level(&mut app)
    };
    let mut app = reflecting_app();
    spawn_walled(&mut app, room("Hall"), HALL);
    let voice = play_at(&mut app, SOURCE);
    assert!(level(&mut app) > plain * 1.05);

    let mut off = *AudioState::of(&app.world.resource::<Audio>()).reflection_settings();
    off.enabled = false;
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_reflection_settings(off)
        .unwrap();
    app.run_once();
    assert!(tap_gains(&app, voice).is_empty());
    render(&app, 4_800);
    close(level(&mut app), plain);
}

#[test]
fn a_voice_that_leaves_the_room_loses_its_taps() {
    let mut app = reflecting_app();
    spawn_walled(&mut app, room("Hall"), HALL);
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    assert_eq!(tap_gains(&app, voice).len(), 6);
    set_listener(&app, OUTSIDE);
    app.run_once();
    assert!(tap_gains(&app, voice).is_empty());
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_rect_and_polygon_room_reflect_in_xy_while_circle_does_not() {
    let mut app = offline_app();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_reflection_settings(AudioReflectSettings {
            enabled: true,
            max_order: 1,
            max_reflections: 32,
            max_distance: 200.0,
            level_db: 0.0,
        })
        .unwrap();
    set_listener_2d(&app, Vec2::new(-1.0, -0.5));
    let voice = play_at(&mut app, Vec3::new(1.0, 0.5, 0.0));
    let rect = spawn_room_2d(
        &mut app,
        room("Hall2D"),
        Vec2::ZERO,
        ZoneShape2D::Rect {
            size: Vector2::new(10.0, 6.0),
        },
        0,
        None,
    );
    app.run_once();
    let rect_audio_audio = app.world.resource::<Audio>();
    let rect_audio = AudioState::of(&rect_audio_audio);
    let rect_taps = rect_audio.voice_reflections(voice);
    assert_eq!(rect_taps.len(), 4);
    assert!(rect_taps.iter().all(|tap| tap.path.offset.z == 0.0));
    drop(rect_audio_audio);

    app.world.despawn(rect);
    let poly = spawn_room_2d(
        &mut app,
        room("Poly2D"),
        Vec2::ZERO,
        ZoneShape2D::Polygon {
            points: vec![
                Vector2::new(-4.0, -4.0),
                Vector2::new(4.0, -4.0),
                Vector2::new(4.0, 4.0),
                Vector2::new(-4.0, 4.0),
            ],
        },
        0,
        None,
    );
    app.run_once();
    let poly_audio_audio = app.world.resource::<Audio>();
    let poly_audio = AudioState::of(&poly_audio_audio);
    let poly_taps = poly_audio.voice_reflections(voice);
    assert_eq!(poly_taps.len(), 4);
    drop(poly_audio_audio);

    app.world.despawn(poly);
    spawn_room_2d(
        &mut app,
        room("Circle2D"),
        Vec2::ZERO,
        ZoneShape2D::Circle { radius: 8.0 },
        0,
        None,
    );
    app.run_once();
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .voice_reflections(voice)
            .is_empty()
    );
}
