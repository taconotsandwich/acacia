use super::*;
use acacia_scripting_core::FfiAtmosphereLight;

#[test]
fn directional_atmosphere_roles_round_trip_and_validate() {
    crate::register();
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, acacia_light3d::DirectionalLight3D::default());
    enter_world(&mut world, |_| {
        let mut data = get_light(entity.into());
        assert_eq!(data.atmosphere_light, FfiAtmosphereLight::NONE);
        for role in [
            FfiAtmosphereLight::PRIMARY,
            FfiAtmosphereLight::SECONDARY,
            FfiAtmosphereLight::NONE,
        ] {
            data.atmosphere_light = role;
            assert_eq!(acacia_light_set(entity.into(), Some(&data)), StatusCode::Ok);
            data = get_light(entity.into());
            assert_eq!(data.atmosphere_light, role);
            assert_eq!(data.angular_diameter, 0.53);
        }
        data.atmosphere_light = FfiAtmosphereLight(255);
        assert_eq!(
            acacia_light_set(entity.into(), Some(&data)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}
