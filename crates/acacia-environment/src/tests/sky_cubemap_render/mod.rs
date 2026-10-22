use acacia_app::App;
use acacia_core::AssetId;

use super::*;
use crate::EnvironmentPlugin;

fn face(sky: &str, name: &str) -> AssetId {
    AssetId::from_stable_name(&format!("test://{sky}/{name}"))
}

fn sky(name: &str, luminance: f32) -> SkyCubemap {
    SkyCubemap {
        positive_x: face(name, "px"),
        negative_x: face(name, "nx"),
        positive_y: face(name, "py"),
        negative_y: face(name, "ny"),
        positive_z: face(name, "pz"),
        negative_z: face(name, "nz"),
        luminance,
        rotation: 45.0,
    }
}

fn rendered(sky: &SkyCubemap) -> Option<SkyCubemapSource> {
    Some(SkyCubemapSource {
        faces: sky.cubemap()?,
        luminance: sky.luminance,
        rotation: sky.rotation,
    })
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(EnvironmentPlugin);
    app
}

fn spawn_sky(app: &mut App, sky: SkyCubemap) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(entity, sky);
    entity
}

fn authored(app: &App) -> Option<SkyCubemapSource> {
    app.world.resource::<AuthoredSkyCubemap>().0
}

#[test]
fn a_scene_without_a_cubemap_sky_authors_none() {
    let mut app = app();
    app.update();

    assert_eq!(authored(&app), None);
}

#[test]
fn the_renderer_gets_the_scenes_cubemap_sky() {
    let mut app = app();
    let clear = sky("clear", 4.0);
    spawn_sky(&mut app, clear.clone());
    app.update();

    assert_eq!(authored(&app), rendered(&clear));
}

#[test]
fn a_sky_missing_a_face_or_disabled_draws_no_cubemap() {
    let mut app = app();
    let entity = spawn_sky(
        &mut app,
        SkyCubemap {
            negative_z: AssetId::NIL,
            ..sky("partial", 1.0)
        },
    );
    app.update();
    assert_eq!(authored(&app), None);

    app.world
        .get_component_mut::<SkyCubemap>(entity)
        .unwrap()
        .negative_z = face("partial", "nz");
    app.update();
    assert!(authored(&app).is_some());

    app.world.set_component_enabled::<SkyCubemap>(entity, false);
    app.update();
    assert_eq!(authored(&app), None);
}

#[test]
fn an_invalid_sky_draws_no_cubemap() {
    let mut app = app();
    spawn_sky(&mut app, sky("bright", f32::NAN));
    app.update();

    assert_eq!(authored(&app), None);
}

#[test]
fn of_several_skies_the_lowest_entity_is_drawn() {
    let mut app = app();
    let first = sky("first", 1.0);
    let second = sky("second", 2.0);
    let first_entity = spawn_sky(&mut app, first.clone());
    let second_entity = spawn_sky(&mut app, second.clone());
    assert!(first_entity < second_entity);
    app.update();
    assert_eq!(authored(&app), rendered(&first));

    app.world
        .set_component_enabled::<SkyCubemap>(first_entity, false);
    app.update();
    assert_eq!(authored(&app), rendered(&second));
}

#[test]
fn changing_only_rotation_updates_the_authored_renderer_source() {
    let mut app = app();
    let entity = spawn_sky(&mut app, sky("rotated", 2.0));
    app.update();
    let before = authored(&app).unwrap();
    app.world
        .get_component_mut::<SkyCubemap>(entity)
        .unwrap()
        .rotation = 90.0;
    app.update();
    let after = authored(&app).unwrap();
    assert_eq!(before.faces, after.faces);
    assert_eq!(before.luminance, after.luminance);
    assert_eq!(after.rotation, 90.0);
    assert_ne!(before, after);
}
