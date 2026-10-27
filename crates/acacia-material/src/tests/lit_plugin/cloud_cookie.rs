use super::*;

#[test]
fn prepare_lights_uploads_cloud_cookie_only_for_the_exact_selected_directional_entity() {
    use acacia_light3d::{CloudShadowSun, CLOUD_SHADOW_COOKIE_SLOT};
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let mut primary = Vec::new();
    for intensity in [2.0, 3.0] {
        let entity = world.spawn();
        world.insert(
            entity,
            DirectionalLight3D {
                atmosphere_light: AtmosphereLight::Primary,
                intensity,
                casts_shadows: true,
                contact_shadows: true,
                ..Default::default()
            },
        );
        world.insert(entity, GlobalTransform3D::identity());
        primary.push(entity);
    }
    let point = world.spawn();
    world.insert(point, PointLight3D::default());
    world.insert(point, GlobalTransform3D::identity());
    let check = |world: &mut World, selected_intensity: Option<f32>, count| {
        let lights = read_uploaded_lights(world);
        assert_eq!(lights.len(), count);
        let mut owners = 0;
        for light in lights {
            let selected = light.direction_type[3] == 0.0
                && selected_intensity == Some(light.color_intensity[3]);
            assert_eq!(
                light.params[3],
                if selected {
                    CLOUD_SHADOW_COOKIE_SLOT
                } else {
                    LIGHT_PARAM_NONE
                },
                "same authored atmosphere role does not confer ownership"
            );
            owners += usize::from(selected);
            if light.direction_type[3] == 0.0 {
                assert_eq!(light.params[2], 1);
                assert_eq!(
                    light.params[0],
                    LIGHT_FLAG_CASTS_SHADOWS | LIGHT_FLAG_CONTACT_SHADOWS
                );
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
