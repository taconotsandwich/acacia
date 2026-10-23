use super::*;
use crate::EnvironmentPlugin;
use acacia_app::App;

#[test]
fn selected_enabled_fog_reaches_the_renderer_and_removal_clears_it() {
    let mut app = App::new();
    app.add_plugin(EnvironmentPlugin);
    let first = app.world.spawn();
    let second = app.world.spawn();
    app.world.insert(
        first,
        VolumetricFog {
            anisotropy: 0.5,
            ..Default::default()
        },
    );
    app.world.insert(
        second,
        VolumetricFog {
            density: 0.3,
            ..Default::default()
        },
    );
    app.update();
    assert_eq!(app.world.resource::<VolumetricMedium>().anisotropy, 0.5);
    app.world
        .set_component_enabled::<VolumetricFog>(first, false);
    app.update();
    assert_eq!(app.world.resource::<VolumetricMedium>().density, 0.3);
    app.world
        .get_component_mut::<VolumetricFog>(second)
        .unwrap()
        .anisotropy = f32::NAN;
    app.update();
    assert_eq!(
        *app.world.resource::<VolumetricMedium>(),
        VolumetricMedium::default()
    );
    app.world.despawn(first);
    app.world.despawn(second);
    app.update();
    assert_eq!(
        *app.world.resource::<VolumetricMedium>(),
        VolumetricMedium::default()
    );
}
