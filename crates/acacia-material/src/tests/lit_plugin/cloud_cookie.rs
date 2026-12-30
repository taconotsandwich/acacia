use super::*;

#[test]
fn prepare_lights_uploads_cloud_cookie_only_for_the_exact_selected_directional_entity() {
    use acacia_light3d::{CLOUD_SHADOW_COOKIE_SLOT, CloudShadowSun};
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let mut primary = Vec::new();
    for intensity in [2.0, 3.0] {
        let entity = world.spawn();
        world.insert(
            entity,
            DirectionalLight3D::default()
                .with_atmosphere_light(AtmosphereLight::Primary)
                .with_intensity(intensity)
                .unwrap()
                .with_casts_shadows(true)
                .with_contact_shadows(true),
        );
        world.insert(entity, WorldTransform3D::identity());
        primary.push(entity);
    }
    let point = world.spawn();
    world.insert(point, PointLight3D::default());
    world.insert(point, WorldTransform3D::identity());
    let check = |world: &mut World, selected_intensity: Option<f32>, count| {
        let lights = read_uploaded_lights(world);
        assert_eq!(lights.len(), count);
        let mut owners = 0;
        for light in lights {
            let selected = light.direction_type[3] == 0.0 && selected_intensity == Some(light.color_intensity[3]);
            assert_eq!(
                light.extra[1],
                if selected {
                    CLOUD_SHADOW_COOKIE_SLOT
                } else {
                    LIGHT_PARAM_NONE
                },
                "same authored atmosphere role does not confer ownership"
            );
            assert_eq!(light.params[3], 0, "params[3] is reserved");
            owners += usize::from(selected);
            if light.direction_type[3] == 0.0 {
                assert_eq!(light.params[2], 1);
                assert_eq!(light.params[0], LIGHT_FLAG_CASTS_SHADOWS | LIGHT_FLAG_CONTACT_SHADOWS);
            }
        }
        assert_eq!(owners, usize::from(selected_intensity.is_some()));
    };
    world.insert_resource(CloudShadowSun {
        entity: primary[0],
        direction: Vec3::NEG_Z,
    });
    check(&mut world, Some(2.0), 3);
    assert!(world.set_component_enabled::<DirectionalLight3D>(primary[0], false));
    check(&mut world, None, 2);
    world.insert_resource(CloudShadowSun {
        entity: primary[1],
        direction: Vec3::NEG_Z,
    });
    check(&mut world, Some(3.0), 2);
    world.insert_resource(CloudShadowSun {
        entity: point,
        direction: Vec3::NEG_Z,
    });
    check(&mut world, None, 2);
    world.remove_resource::<CloudShadowSun>();
    check(&mut world, None, 2);
    assert!(world.set_component_enabled::<DirectionalLight3D>(primary[0], true));
    check(&mut world, None, 3);
}
