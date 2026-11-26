use super::*;
use crate::plugin::spatial::surfaces::SurfaceMaterials;
use acacia_audio_device::AudioState;
use acacia_audio_spatial::reverb_zone::ReverbZoneBounds;
use acacia_audio_spatial::schema::AudioRoom;
use acacia_audio_spatial::{schema::AudioReflectSettings, schema::AudioSurfaceMaterial};
use acacia_benchmark_support::reflection_fixture::mirrored;
use glam::Quat;

#[path = "reflect_document.rs"]
mod document;

const HALF: Vec3 = Vec3::new(5.0, 3.0, 4.0);
const SOURCE: Vec3 = Vec3::new(1.3, 0.7, -0.4);
const LISTENER: Vec3 = Vec3::new(-1.1, -0.5, 0.9);

fn walled(center: Vec3) -> AudioRoom {
    AudioRoom {
        bounds: ReverbZoneBounds::Box {
            center,
            half_extents: HALF,
            rotation: Quat::IDENTITY,
        },
        ..room("Hall", center)
    }
}

fn reflecting_app() -> App {
    let mut app = offline_app();
    app.world
        .resource_mut::<AudioState>()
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

fn tap_gains(app: &App, voice: VoiceId) -> Vec<f32> {
    let audio = app.world.resource::<AudioState>();
    let taps = audio.voice_reflections(voice);
    taps.iter().map(|tap| tap.path.gain).collect()
}

#[test]
fn a_box_room_gives_a_voice_one_tap_per_wall() {
    let mut app = reflecting_app();
    spawn(&mut app, walled(HALL));
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    let audio = app.world.resource::<AudioState>();
    assert!(audio.room_issues().is_empty(), "{:?}", audio.room_issues());
    let taps = audio.voice_reflections(voice);
    assert_eq!(taps.len(), 6);
    for (image, _) in mirrored(HALL, HALF, Quat::IDENTITY, SOURCE, 1) {
        assert!(
            taps.iter()
                .any(|tap| (SOURCE + tap.path.offset).distance(image) < 1e-3)
        );
    }
    assert_eq!(tap_gains(&app, voice), [1.0; 6]);
}

#[test]
fn a_moved_room_reflects_off_where_its_walls_are() {
    let mut app = reflecting_app();
    let entity = spawn(&mut app, walled(Vec3::ZERO));
    let moved = Vec3::new(1.0, -0.5, 0.5);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: moved,
            ..Default::default()
        },
    );
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    let audio = app.world.resource::<AudioState>();
    let taps = audio.voice_reflections(voice);
    assert_eq!(taps.len(), 6);
    for (image, _) in mirrored(moved, HALF, Quat::IDENTITY, SOURCE, 1) {
        assert!(
            taps.iter()
                .any(|tap| (SOURCE + tap.path.offset).distance(image) < 1e-3)
        );
    }
}

#[test]
fn a_wall_material_takes_its_mean_absorption_off_every_bounce() {
    let mut app = reflecting_app();
    let handle = loaded(AudioSurfaceMaterial {
        name: "Felt".into(),
        transmission: Default::default(),
        absorption: [0.1, 0.2, 0.6],
    });
    app.world
        .resource_mut::<SurfaceMaterials>()
        .resolved
        .insert("felt".to_owned(), Ok(handle));
    spawn(
        &mut app,
        AudioRoom {
            wall_material: Some("felt".into()),
            ..walled(HALL)
        },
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
    spawn(
        &mut app,
        AudioRoom {
            wall_material: Some("missing".into()),
            ..walled(HALL)
        },
    );
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    assert_eq!(tap_gains(&app, voice), [1.0; 6]);
    let audio = app.world.resource::<AudioState>();
    let issues = audio.room_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(
        issues[0].starts_with("surface material 'missing':"),
        "{issues:?}"
    );
}

#[test]
fn reflections_reach_the_mix_and_turning_them_off_takes_them_away() {
    let plain = {
        let mut app = offline_app();
        set_listener(&app, LISTENER);
        spawn(&mut app, walled(HALL));
        play_at(&mut app, SOURCE);
        level(&mut app)
    };
    let mut app = reflecting_app();
    spawn(&mut app, walled(HALL));
    let voice = play_at(&mut app, SOURCE);
    assert!(level(&mut app) > plain * 1.05);

    let mut off = *app.world.resource::<AudioState>().reflection_settings();
    off.enabled = false;
    app.world
        .resource_mut::<AudioState>()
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
    spawn(&mut app, walled(HALL));
    let voice = play_at(&mut app, SOURCE);
    app.run_once();
    assert_eq!(tap_gains(&app, voice).len(), 6);
    set_listener(&app, OUTSIDE);
    app.run_once();
    assert!(tap_gains(&app, voice).is_empty());
}
