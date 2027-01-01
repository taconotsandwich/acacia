use super::*;

#[test]
fn prepare_lights_uploads_cloud_shadow_flag_only_for_selected_directional_and_preserves_cookie_slot() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_gpu::{RuntimeTextureRegistry, TextureFormat};
    use acacia_light3d::CloudShadowSun;
    use acacia_rhi::GraphicsLimits;

    let Some(mut world) = light_upload_world() else {
        return;
    };
    let mut runtime_reg = RuntimeTextureRegistry::new();
    let cookie_handle = runtime_reg
        .create(2, 2, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let cookie_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(cookie_handle.value()));
    world.insert_resource(runtime_reg);
    world.insert_resource(crate::light_cookies::LightCookies3D::new());

    let mut primary = Vec::new();
    for (idx, intensity) in [2.0, 3.0].into_iter().enumerate() {
        let entity = world.spawn();
        let mut light = DirectionalLight3D::default()
            .with_atmosphere_light(AtmosphereLight::Primary)
            .with_intensity(intensity)
            .unwrap()
            .with_casts_shadows(true)
            .with_contact_shadows(true);
        if idx == 0 {
            light.set_cookie(cookie_ref);
        }
        world.insert(entity, light);
        world.insert(entity, WorldTransform3D::identity());
        primary.push(entity);
    }
    let point = world.spawn();
    world.insert(point, PointLight3D::default());
    world.insert(point, WorldTransform3D::identity());

    let check = |world: &mut World, selected_intensity: Option<f32>, count| {
        crate::light_cookies::prepare_light_cookies(world);
        let lights = read_uploaded_lights(world);
        assert_eq!(lights.len(), count);
        let mut owners = 0;
        for light in lights {
            let selected = light.direction_type[3] == 0.0 && selected_intensity == Some(light.color_intensity[3]);
            let expected_flags = LIGHT_FLAG_CASTS_SHADOWS
                | LIGHT_FLAG_CONTACT_SHADOWS
                | if selected { LIGHT_FLAG_CLOUD_SHADOW } else { 0 };
            assert_eq!(light.params[3], 0, "params[3] is reserved");
            owners += usize::from(selected);
            if light.direction_type[3] == 0.0 {
                assert_eq!(light.params[2], 1);
                assert_eq!(
                    light.params[0], expected_flags,
                    "cloud shadow selection lives in LIGHT_FLAG_CLOUD_SHADOW"
                );
                if light.color_intensity[3] == 2.0 {
                    assert_ne!(
                        light.extra[1], LIGHT_PARAM_NONE,
                        "sun keeps its own cookie slot alongside cloud shadows"
                    );
                } else {
                    assert_eq!(light.extra[1], LIGHT_PARAM_NONE);
                }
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
