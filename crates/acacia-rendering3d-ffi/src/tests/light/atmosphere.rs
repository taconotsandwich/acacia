use super::*;
use crate::ffi_types::FfiAtmosphereLight;

#[test]
fn directional_atmosphere_roles_round_trip_and_validate() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.add_component(entity, DirectionalLight3D::default());
    enter_world(&mut world, |_| {
        let mut data = directional(entity.into());
        assert_eq!(data.atmosphere_light, FfiAtmosphereLight::NONE);
        for role in [
            FfiAtmosphereLight::PRIMARY,
            FfiAtmosphereLight::SECONDARY,
            FfiAtmosphereLight::NONE,
        ] {
            data.atmosphere_light = role;
            assert_eq!(
                acacia_directional_light3d_set(entity.into(), Some(&data)),
                StatusCode::Ok
            );
            data = directional(entity.into());
            assert_eq!(data.atmosphere_light, role);
            assert_eq!(data.angular_diameter, 0.00925);
        }
        data.atmosphere_light = FfiAtmosphereLight(255);
        assert_eq!(
            acacia_directional_light3d_set(entity.into(), Some(&data)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "invalid atmosphere light role");
    })
    .expect("no world is bound");
}
